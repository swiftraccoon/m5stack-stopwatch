//! Keep baked shades measurable by the StopWatch's green-channel readback.
//! Use only at build time so the mask never needs to live on the watch.

use familiar_render::Rgb565;

// One bit per RGB565 code, least significant bit first. See the palette
// sweep in docs/driver-notes.md for the measurement and its limits.
const UNRELIABLE: &[u8; 65536 / 8] = include_bytes!("../../../assets/co5300.bin");

const fn measurable(rgb: u16) -> bool {
    UNRELIABLE[rgb as usize / 8] & (1 << (rgb % 8)) == 0
}

/// Keep red and blue. Prefer the darker neighbor for equally close greens.
pub const fn measured_shade(color: Rgb565) -> Rgb565 {
    let rgb = color.0;
    if measurable(rgb) {
        return color;
    }
    let green = rgb & 0x07e0;
    let mut step = 0x20;
    while step <= 0x07e0 {
        if green >= step && rgb != step && measurable(rgb - step) {
            return Rgb565(rgb - step);
        }
        if green + step <= 0x07e0 && measurable(rgb + step) {
            return Rgb565(rgb + step);
        }
        step += 0x20;
    }
    panic!("no measurable green for this color")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shade_keeps_red_blue_and_transparency_within_two_green_steps() {
        for rgb in 0..=u16::MAX {
            let adjusted = measured_shade(Rgb565(rgb)).0;
            assert_eq!(rgb == 0, adjusted == 0);
            assert_eq!(rgb & !0x07e0, adjusted & !0x07e0);
            assert!(rgb.abs_diff(adjusted) <= 0x40);
            assert!(measurable(adjusted));
            assert_eq!(rgb == adjusted, measurable(rgb));
        }
    }
}
