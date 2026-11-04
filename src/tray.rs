//! Menu bar icon and menu.

use anyhow::Result;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum Action {
    TogglePause,
    EditSchedule,
    OpenConfig,
    ReloadConfig,
    ToggleAutostart,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
    error: MenuItem,
    pause: CheckMenuItem,
    edit_schedule: MenuItem,
    open_config: MenuItem,
    reload: MenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
}

impl Tray {
    pub fn new(autostart_enabled: bool) -> Result<Self> {
        let status = MenuItem::new("Starting…", false, None);
        let error = MenuItem::new("", false, None);
        let pause = CheckMenuItem::new("Pause", true, false, None);
        let edit_schedule = MenuItem::new("Edit Schedule…", true, None);
        let open_config = MenuItem::new("Open Config File…", true, None);
        let reload = MenuItem::new("Reload Config", true, None);
        let autostart = CheckMenuItem::new("Start at Login", true, autostart_enabled, None);
        let quit = MenuItem::new("Quit Sunset", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &error,
            &PredefinedMenuItem::separator(),
            &pause,
            &edit_schedule,
            &open_config,
            &reload,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;

        let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Sunset");
        // A template icon is recoloured by macOS to match a light or dark menu bar.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(sun_icon());
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(sun_icon());
        let icon = builder.build()?;

        Ok(Self {
            _icon: icon,
            status,
            error,
            pause,
            edit_schedule,
            open_config,
            reload,
            autostart,
            quit,
        })
    }

    pub fn action(&self, id: &MenuId) -> Option<Action> {
        Some(match id {
            id if id == self.pause.id() => Action::TogglePause,
            id if id == self.edit_schedule.id() => Action::EditSchedule,
            id if id == self.open_config.id() => Action::OpenConfig,
            id if id == self.reload.id() => Action::ReloadConfig,
            id if id == self.autostart.id() => Action::ToggleAutostart,
            id if id == self.quit.id() => Action::Quit,
            _ => return None,
        })
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }

    pub fn set_error(&self, error: Option<&str>) {
        self.error.set_text(match error {
            Some(e) => format!("⚠ {e}"),
            None => "Config OK".into(),
        });
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause.set_checked(paused);
    }

    pub fn set_autostart(&self, enabled: bool) {
        self.autostart.set_checked(enabled);
    }
}

/// A small sun drawn in black on transparent, used as a template image.
fn sun_icon() -> Icon {
    const SIZE: u32 = 36;
    let c = (SIZE as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let r = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx);
            // Eight rays: thin wedges between radius 11 and 17.
            let on_ray = (11.0..17.0).contains(&r)
                && ((angle * 4.0 / std::f32::consts::PI).round() * std::f32::consts::PI / 4.0
                    - angle)
                    .abs()
                    * r
                    < 1.6;
            let alpha = if r <= 8.0 || on_ray { 255 } else { 0 };
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).expect("valid icon dimensions")
}
