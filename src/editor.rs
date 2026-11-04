//! The "Edit Schedule…" window: an HTML editor in a webview, backed by `config`.

use crate::color::{self, MAX_TEMP, MIN_TEMP};
use crate::config::{self, Draft};
use anyhow::Result;
use chrono::{Local, NaiveTime, Timelike};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use tao::dpi::LogicalSize;
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Window, WindowBuilder, WindowId};
use wry::{WebView, WebViewBuilder};

/// Minutes between samples of the preview curve.
const CURVE_STEP_MINS: u32 = 5;

/// Messages from the page, sent with `window.ipc.postMessage(JSON.stringify(msg))`.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Request {
    Load,
    Check { draft: Draft },
    Save { draft: Draft },
}

pub struct Editor {
    window: Window,
    webview: WebView,
}

impl Editor {
    /// `on_message` receives each message from the page; pass it back to [`Editor::handle`].
    pub fn open<T: 'static>(
        target: &EventLoopWindowTarget<T>,
        on_message: impl Fn(String) + 'static,
    ) -> Result<Self> {
        let window = WindowBuilder::new()
            .with_title("Sunset Schedule")
            .with_inner_size(LogicalSize::new(560.0, 680.0))
            .with_min_inner_size(LogicalSize::new(440.0, 480.0))
            .build(target)?;
        let webview = WebViewBuilder::new()
            .with_html(include_str!("editor.html"))
            .with_ipc_handler(move |req| on_message(req.into_body()))
            .build(&window)?;
        window.set_focus();
        Ok(Self { window, webview })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn focus(&self) {
        self.window.set_focus();
    }

    pub fn handle(&self, message: &str, config_path: &Path) {
        let reply = match serde_json::from_str::<Request>(message) {
            Ok(Request::Load) => load(config_path),
            Ok(Request::Check { draft }) => json!({ "kind": "check", "check": check(draft) }),
            Ok(Request::Save { draft }) => match config::save_draft(config_path, draft) {
                Ok(()) => json!({ "kind": "saved" }),
                Err(e) => json!({ "kind": "error", "error": format!("{e:#}") }),
            },
            Err(e) => json!({ "kind": "error", "error": format!("bad message from editor: {e}") }),
        };
        self.send(&reply);
    }

    /// Tells the page the file changed on disk; it reloads unless there are unsaved edits.
    pub fn config_changed(&self, config_path: &Path) {
        let mut reply = load(config_path);
        reply["kind"] = "external".into();
        self.send(&reply);
    }

    fn send(&self, msg: &Value) {
        if let Err(e) = self.webview.evaluate_script(&format!("window.sunset.receive({msg})")) {
            eprintln!("sunset: editor: {e}");
        }
    }
}

fn load(config_path: &Path) -> Value {
    let tints: Vec<String> = (MIN_TEMP..=MAX_TEMP).step_by(100).map(css_tint).collect();
    match config::load_draft(config_path) {
        Ok(draft) => json!({
            "kind": "load",
            "path": config_path.display().to_string(),
            "draft": draft,
            "check": check(draft.clone()),
            "tints": tints,
            "range": [MIN_TEMP, MAX_TEMP],
        }),
        Err(e) => json!({ "kind": "error", "error": format!("{e:#}") }),
    }
}

/// Validates `draft` and samples its temperature across the day.
fn check(draft: Draft) -> Value {
    let now = Local::now().time();
    let now_mins = now.hour() * 60 + now.minute();
    match config::validate(draft) {
        Ok(c) => {
            let curve: Vec<u32> = (0..=24 * 60)
                .step_by(CURVE_STEP_MINS as usize)
                .map(|m| {
                    let t = NaiveTime::from_hms_opt((m / 60) % 24, m % 60, 0).unwrap();
                    c.schedule.temp_at(t)
                })
                .collect();
            json!({ "curve": curve, "step": CURVE_STEP_MINS, "now": now_mins,
                    "nowTemp": c.schedule.temp_at(now) })
        }
        Err(e) => json!({ "error": format!("{e:#}"), "now": now_mins }),
    }
}

/// The screen tint at `kelvin`, as a CSS colour.
fn css_tint(kelvin: u32) -> String {
    let [r, g, b] = color::whitepoint(kelvin).map(|c| (c * 255.0).round() as u8);
    format!("rgb({r},{g},{b})")
}
