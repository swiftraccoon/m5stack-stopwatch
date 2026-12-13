//! Starcatch's fixed twilight gradient, stars and pine silhouettes.

use super::{Canvas, PIXELS, Run, Scatter, blend};
use crate::hud::{COLORS, LABEL, NIGHT};
use familiar_render::{RENDER_WIDTH, Rgb565};

static ART: Canvas = sky();
pub(super) static TWILIGHT: [Run; ART.count()] = ART.pack();

const fn sky() -> Canvas {
    let mut canvas = Canvas([NIGHT.0; PIXELS]);
    let mut y = 0usize;
    while y < 164 {
        let t = y.saturating_sub(12) as u32;
        let t = if t > 150 { 150 } else { t };
        let shade = Rgb565::from_rgb(
            (15 + t * t / 165) as u8,
            (13 + t / 3) as u8,
            (42 + t * 3 / 4) as u8,
        );
        let shade = crate::palette::measured_shade(shade);
        let mut x = 0;
        while x < RENDER_WIDTH {
            canvas.0[y * RENDER_WIDTH + x] = shade.0;
            x += 1;
        }
        y += 1;
    }

    let mut stars = Scatter(31);
    let mut i = 0;
    while i < 70 {
        let bits = stars.bits() as usize;
        let x = (bits >> 16) % 229 + 2;
        let y = (bits & 127) + 16;
        let center = y * RENDER_WIDTH + x;
        let color = if i % 4 == 0 { COLORS[1].0 } else { 0x73b4 };
        canvas.0[center] = color;
        if i % 11 == 0 {
            canvas.0[center - 1] = color;
            canvas.0[center + 1] = color;
            canvas.0[center - RENDER_WIDTH] = color;
            canvas.0[center + RENDER_WIDTH] = color;
            canvas.0[center] = LABEL.0;
        }
        i += 1;
    }

    // Frame the lanes with a moon and wisps. Keep all falling silhouettes
    // clear of the brighter parts of the sky, including the outer lanes.
    moon(&mut canvas);
    canvas.cloud(23, 88, 15, 0x645188, 0xa787bb);
    canvas.cloud(210, 106, 16, 0x795597, 0xa476b5);
    canvas.cloud(200, 99, 9, 0x614288, 0x905ca1);

    let mut x = 0usize;
    while x < RENDER_WIDTH {
        let ridge = x.abs_diff(116);
        let top = 152 - ridge / 4 + (x % 54).abs_diff(27) / 2;
        let middle = 166 - ridge / 4 + (x % 36).abs_diff(18) / 2;
        let crown = 165 - ridge / 5 + (x % 18).abs_diff(9) * 2;
        let mut y = top;
        while y < 176 {
            canvas.0[y * RENDER_WIDTH + x] = if y < middle { 0x4950 } else { 0x2890 };
            y += 1;
        }
        let mut y = crown;
        while y < 182 {
            canvas.0[y * RENDER_WIDTH + x] = 0x18cb;
            y += 1;
        }
        x += 1;
    }
    canvas
}

const fn moon(canvas: &mut Canvas) {
    let mut dy = -17;
    while dy <= 17 {
        let mut dx = -17;
        while dx <= 17 {
            let radius_sq = dx * dx + dy * dy;
            let shadow = (dx - 5) * (dx - 5) + (dy + 4) * (dy + 4);
            if radius_sq <= 17 * 17 {
                let i = ((77 + dy) as usize) * RENDER_WIDTH + (29 + dx) as usize;
                let (r, g, b) = Rgb565(canvas.0[i]).to_rgb();
                let sky = u32::from_be_bytes([0, r, g, b]);
                let color = if radius_sq <= 12 * 12 && shadow > 11 * 11 {
                    if dy > 6 { 0xec9e94 } else { 0xffdbb1 }
                } else {
                    blend(sky, 0xff999d, (17 * 17 - radius_sq) / 5)
                };
                canvas.0[i] = super::ink(color);
            }
            dx += 1;
        }
        dy += 1;
    }
    canvas.glint(35, 74, 0xebcbff);
}
