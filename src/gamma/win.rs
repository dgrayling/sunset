//! GDI gamma ramps. Untested; only covers the primary display.

use super::{GammaControl, ramp};
use crate::color::{NEUTRAL_TEMP, whitepoint};
use anyhow::{Result, bail};
use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
use windows::Win32::UI::ColorSystem::SetDeviceGammaRamp;

pub struct Gdi;

impl GammaControl for Gdi {
    fn apply(&mut self, kelvin: u32) -> Result<()> {
        // SetDeviceGammaRamp takes three consecutive 256-entry u16 channels.
        let mut table = [[0u16; 256]; 3];
        for (channel, mult) in table.iter_mut().zip(whitepoint(kelvin)) {
            for (out, v) in channel.iter_mut().zip(ramp(mult)) {
                *out = (v * 65535.0).round() as u16;
            }
        }
        let ok = unsafe {
            let hdc = GetDC(None);
            let ok = SetDeviceGammaRamp(hdc, table.as_ptr().cast());
            ReleaseDC(None, hdc);
            ok
        };
        if !ok.as_bool() {
            bail!("SetDeviceGammaRamp failed");
        }
        Ok(())
    }

    fn reset(&mut self) {
        let _ = self.apply(NEUTRAL_TEMP);
    }
}
