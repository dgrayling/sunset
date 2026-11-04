//! CoreGraphics display transfer tables.
//!
//! macOS reverts these tables when the owning process exits, and also after
//! sleep/wake or display changes, so callers re-apply them periodically.

use super::{GammaControl, ramp};
use crate::color::whitepoint;
use anyhow::{Result, bail};

type CGDirectDisplayID = u32;
type CGError = i32;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetOnlineDisplayList(
        max_displays: u32,
        online_displays: *mut CGDirectDisplayID,
        display_count: *mut u32,
    ) -> CGError;
    fn CGSetDisplayTransferByTable(
        display: CGDirectDisplayID,
        table_size: u32,
        red: *const f32,
        green: *const f32,
        blue: *const f32,
    ) -> CGError;
    fn CGDisplayRestoreColorSyncSettings();
}

pub struct CoreGraphics;

impl GammaControl for CoreGraphics {
    fn apply(&mut self, kelvin: u32) -> Result<()> {
        let [r, g, b] = whitepoint(kelvin).map(ramp);
        for display in online_displays()? {
            let err = unsafe {
                CGSetDisplayTransferByTable(display, 256, r.as_ptr(), g.as_ptr(), b.as_ptr())
            };
            if err != 0 {
                bail!("CGSetDisplayTransferByTable failed for display {display} (error {err})");
            }
        }
        Ok(())
    }

    fn reset(&mut self) {
        unsafe { CGDisplayRestoreColorSyncSettings() }
    }
}

fn online_displays() -> Result<Vec<CGDirectDisplayID>> {
    let mut ids = [0; 32];
    let mut count = 0;
    let err = unsafe { CGGetOnlineDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if err != 0 {
        bail!("CGGetOnlineDisplayList failed (error {err})");
    }
    Ok(ids[..count as usize].to_vec())
}
