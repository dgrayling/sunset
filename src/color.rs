//! Colour temperature -> RGB whitepoint conversion.

pub const MIN_TEMP: u32 = 1000;
pub const MAX_TEMP: u32 = 10000;
/// Temperature that maps to an unmodified display.
pub const NEUTRAL_TEMP: u32 = 6500;

/// Per-channel multipliers in `0.0..=1.0` for a colour temperature in Kelvin.
///
/// Uses Tanner Helland's blackbody approximation, normalised so that
/// `NEUTRAL_TEMP` gives `[1.0, 1.0, 1.0]`.
pub fn whitepoint(kelvin: u32) -> [f32; 3] {
    let kelvin = kelvin.clamp(MIN_TEMP, MAX_TEMP);
    let raw = helland(kelvin as f64);
    let neutral = helland(NEUTRAL_TEMP as f64);
    [0, 1, 2].map(|i| (raw[i] / neutral[i]).clamp(0.0, 1.0) as f32)
}

/// Raw RGB (0..=255) for a blackbody at `kelvin`.
fn helland(kelvin: f64) -> [f64; 3] {
    let t = kelvin / 100.0;
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698727446 * (t - 60.0).powf(-0.1332047592)
    };
    let g = if t <= 66.0 {
        99.4708025861 * t.ln() - 161.1195681661
    } else {
        288.1221695283 * (t - 60.0).powf(-0.0755148492)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.5177312231 * (t - 10.0).ln() - 305.0447927307
    };
    [r, g, b].map(|c| c.clamp(0.0, 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_identity() {
        assert_eq!(whitepoint(NEUTRAL_TEMP), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn warm_reduces_blue_more_than_green() {
        let [r, g, b] = whitepoint(3400);
        assert_eq!(r, 1.0);
        assert!(g < 1.0 && b < g, "got {r} {g} {b}");
    }

    #[test]
    fn out_of_range_is_clamped() {
        assert_eq!(whitepoint(1), whitepoint(MIN_TEMP));
        assert_eq!(whitepoint(50_000), whitepoint(MAX_TEMP));
    }
}
