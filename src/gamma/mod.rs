//! Platform backends that tint the display.

use anyhow::Result;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win;

pub trait GammaControl {
    /// Tint every display to `kelvin`. Safe to call repeatedly with the same value.
    fn apply(&mut self, kelvin: u32) -> Result<()>;
    /// Restore the system's normal colour settings.
    fn reset(&mut self);
}

pub fn backend() -> Box<dyn GammaControl> {
    #[cfg(target_os = "macos")]
    return Box::new(macos::CoreGraphics);
    #[cfg(windows)]
    return Box::new(win::Gdi);
    #[cfg(not(any(target_os = "macos", windows)))]
    compile_error!("sunset only supports macOS and Windows");
}

/// Builds a linear 256-entry ramp scaled by `mult`.
fn ramp(mult: f32) -> [f32; 256] {
    std::array::from_fn(|i| i as f32 / 255.0 * mult)
}
