mod color;
mod config;
mod editor;
mod gamma;
mod schedule;
mod tray;

use anyhow::{Context, Result};
use chrono::{Local, NaiveTime};
use clap::Parser;
use config::Config;
use editor::Editor;
use gamma::GammaControl;
use notify::{RecursiveMode, Watcher};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tray::{Action, Tray};
use tray_icon::menu::MenuEvent;

/// Shift the screen's colour temperature on a schedule you choose.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Config file to use instead of the default location.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Apply a fixed temperature (Kelvin) until Ctrl-C, ignoring the schedule.
    #[arg(long, value_name = "KELVIN", conflicts_with_all = ["reset", "preview"])]
    set: Option<u32>,
    /// Restore normal display colours and exit.
    #[arg(long)]
    reset: bool,
    /// Print the scheduled temperature every 15 minutes across the day and exit.
    #[arg(long)]
    preview: bool,
    /// Open the schedule editor window on its own, without the menu bar icon.
    #[arg(long, conflicts_with_all = ["set", "reset", "preview"])]
    edit: bool,
    /// Print the config file path and exit.
    #[arg(long)]
    print_config_path: bool,
}

enum UserEvent {
    Menu(MenuEvent),
    ConfigChanged,
    /// A message from the schedule editor page.
    Editor(String),
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = match cli.config {
        Some(p) => p,
        None => config::default_path()?,
    };

    if cli.print_config_path {
        return print_stdout(&format!("{}\n", config_path.display()));
    }
    config::ensure_exists(&config_path)?;
    if cli.edit {
        return run_editor(config_path);
    }
    if cli.reset {
        gamma::backend().reset();
        return Ok(());
    }
    // Make sure the screen isn't left tinted if we're killed from a terminal.
    ctrlc::set_handler(|| {
        gamma::backend().reset();
        std::process::exit(130);
    })?;
    if let Some(kelvin) = cli.set {
        // macOS reverts the tint when the process exits, so stay alive.
        let mut gamma = gamma::backend();
        gamma.apply(kelvin)?;
        print_stdout(&format!("Applied {kelvin}K. Press Ctrl-C to restore.\n"))?;
        loop {
            std::thread::park();
        }
    }

    if cli.preview {
        let config = config::load(&config_path)?;
        let mut out = String::new();
        for minute in (0..24 * 60).step_by(15) {
            let t = NaiveTime::from_hms_opt(minute / 60, minute % 60, 0).unwrap();
            out += &format!("{}  {}K\n", t.format("%H:%M"), config.schedule.temp_at(t));
        }
        return print_stdout(&out);
    }

    run_tray(config_path)
}

/// Write to stdout, treating a closed pipe (e.g. `sunset --preview | head`) as success.
/// `println!` would panic instead.
fn print_stdout(text: &str) -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    match stdout.write_all(text.as_bytes()).and_then(|()| stdout.flush()) {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => Err(e).context("could not write to stdout"),
        _ => Ok(()),
    }
}

struct App {
    config_path: PathBuf,
    config: Option<Config>,
    error: Option<String>,
    paused: bool,
    gamma: Box<dyn GammaControl>,
    autostart: Option<auto_launch::AutoLaunch>,
    tray: Option<Tray>,
    editor: Option<Editor>,
    proxy: EventLoopProxy<UserEvent>,
    next_tick: Instant,
}

impl App {
    fn reload(&mut self) {
        match config::load(&self.config_path) {
            Ok(c) => {
                self.config = Some(c);
                self.error = None;
            }
            // Keep running on the last good schedule.
            Err(e) => self.error = Some(format!("Config error: {e:#}")),
        }
        if let Some(tray) = &self.tray {
            tray.set_error(self.error.as_deref());
        }
    }

    fn tick(&mut self) {
        let now = Local::now().time();
        let status = match &self.config {
            _ if self.paused => "Paused".to_string(),
            None => "No valid config".to_string(),
            Some(config) => {
                let temp = config.schedule.temp_at(now);
                // Re-apply every tick: macOS drops the tint after sleep or display changes.
                if let Err(e) = self.gamma.apply(temp) {
                    eprintln!("sunset: {e:#}");
                }
                match config.schedule.next_point(now) {
                    Some(next) => format!(
                        "Now {temp}K · {} → {}K",
                        next.time.format("%H:%M"),
                        next.temp
                    ),
                    None => format!("Now {temp}K"),
                }
            }
        };
        if let Some(tray) = &self.tray {
            tray.set_status(&status);
        }
        let interval = self.config.as_ref().map_or(std::time::Duration::from_secs(5), |c| {
            c.update_interval
        });
        self.next_tick = Instant::now() + interval;
    }

    fn handle(&mut self, action: Action, target: &EventLoopWindowTarget<UserEvent>) -> bool {
        match action {
            Action::TogglePause => {
                self.paused = !self.paused;
                if self.paused {
                    self.gamma.reset();
                }
                if let Some(tray) = &self.tray {
                    tray.set_paused(self.paused);
                }
                self.tick();
            }
            Action::EditSchedule => self.open_editor(target),
            Action::OpenConfig => open_in_editor(&self.config_path),
            Action::ReloadConfig => {
                self.reload();
                self.tick();
            }
            Action::ToggleAutostart => {
                if let Some(auto) = &self.autostart {
                    let enabled = auto.is_enabled().unwrap_or(false);
                    let result = if enabled { auto.disable() } else { auto.enable() };
                    if let Err(e) = result {
                        eprintln!("sunset: could not change login item: {e}");
                    }
                    if let Some(tray) = &self.tray {
                        tray.set_autostart(auto.is_enabled().unwrap_or(false));
                    }
                }
            }
            Action::Quit => {
                self.gamma.reset();
                return false;
            }
        }
        true
    }

    fn open_editor(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if let Some(editor) = &self.editor {
            editor.focus();
            return;
        }
        let proxy = self.proxy.clone();
        match Editor::open(target, move |msg| {
            let _ = proxy.send_event(UserEvent::Editor(msg));
        }) {
            Ok(editor) => {
                // Show in the Dock and app switcher while the window is open.
                #[cfg(target_os = "macos")]
                set_activation_policy(target, tao::platform::macos::ActivationPolicy::Regular);
                self.editor = Some(editor);
            }
            Err(e) => eprintln!("sunset: could not open schedule editor: {e:#}"),
        }
    }

    fn close_editor(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        self.editor = None;
        #[cfg(target_os = "macos")]
        set_activation_policy(target, tao::platform::macos::ActivationPolicy::Accessory);
        let _ = target;
    }
}

#[cfg(target_os = "macos")]
fn set_activation_policy(
    target: &EventLoopWindowTarget<UserEvent>,
    policy: tao::platform::macos::ActivationPolicy,
) {
    use tao::platform::macos::EventLoopWindowTargetExtMacOS;
    target.set_activation_policy_at_runtime(policy);
}

fn run_tray(config_path: PathBuf) -> Result<()> {
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }

    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(move |e| {
        let _ = proxy.send_event(UserEvent::Menu(e));
    }));

    // Watch the directory rather than the file: editors often save by replacing it.
    let proxy = event_loop.create_proxy();
    let file_name = config_path.file_name().map(|n| n.to_owned());
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res
            && !event.kind.is_access()
            && event.paths.iter().any(|p| p.file_name() == file_name.as_deref())
        {
            let _ = proxy.send_event(UserEvent::ConfigChanged);
        }
    })?;
    let config_dir = config_path.parent().context("config path has no parent")?;
    watcher.watch(config_dir, RecursiveMode::NonRecursive)?;

    let mut app = App {
        config_path,
        config: None,
        error: None,
        paused: false,
        gamma: gamma::backend(),
        autostart: login_item(),
        tray: None,
        editor: None,
        proxy: event_loop.create_proxy(),
        next_tick: Instant::now(),
    };
    app.reload();
    if let Some(e) = &app.error {
        eprintln!("sunset: {e}");
    }

    event_loop.run(move |event, target, control_flow| {
        let _ = &watcher;
        match event {
            // The tray icon must be created once the macOS app has started.
            Event::NewEvents(StartCause::Init) => {
                let autostart = app.autostart.as_ref().and_then(|a| a.is_enabled().ok());
                match Tray::new(autostart.unwrap_or(false)) {
                    Ok(tray) => {
                        tray.set_error(app.error.as_deref());
                        app.tray = Some(tray);
                    }
                    Err(e) => eprintln!("sunset: could not create tray icon: {e:#}"),
                }
                app.tick();
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.tick(),
            Event::UserEvent(UserEvent::ConfigChanged) => {
                app.reload();
                app.tick();
                if let Some(editor) = &app.editor {
                    editor.config_changed(&app.config_path);
                }
            }
            Event::UserEvent(UserEvent::Editor(msg)) => {
                if let Some(editor) = &app.editor {
                    editor.handle(&msg, &app.config_path);
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. }
                if app.editor.as_ref().is_some_and(|e| e.id() == window_id) =>
            {
                app.close_editor(target);
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let action = app.tray.as_ref().and_then(|t| t.action(e.id()));
                if let Some(action) = action
                    && !app.handle(action, target)
                {
                    *control_flow = ControlFlow::Exit;
                    return;
                }
            }
            _ => {}
        }
        *control_flow = ControlFlow::WaitUntil(app.next_tick);
    });
}

/// `--edit`: just the editor window. A running menu bar app picks up saves through its file watcher.
fn run_editor(config_path: PathBuf) -> Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let editor = Editor::open(&event_loop, move |msg| {
        let _ = proxy.send_event(UserEvent::Editor(msg));
    })?;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Editor(msg)) => editor.handle(&msg, &config_path),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn login_item() -> Option<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name("sunset")
        .set_app_path(exe.to_str()?)
        .set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent)
        .build()
        .ok()
}

fn open_in_editor(path: &Path) {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg("-t").arg(path).spawn();
    #[cfg(windows)]
    let result = std::process::Command::new("notepad").arg(path).spawn();
    if let Err(e) = result {
        eprintln!("sunset: could not open {}: {e}", path.display());
    }
}
