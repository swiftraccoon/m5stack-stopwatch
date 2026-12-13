//! A soft circle behind the home pet, cropped to the animation viewport.

use super::{Canvas, PIXELS, Run, Scatter};
use crate::hud::NIGHT;
use familiar_render::RENDER_WIDTH;

const SIDE: usize = 161;
static ART: Canvas<{ SIDE * SIDE }> = moonrise();
pub(super) static NIGHT_SKY: [Run; ART.count()] = ART.pack();

const fn moonrise() -> Canvas<{ SIDE * SIDE }> {
    let mut p = Canvas([NIGHT.0; PIXELS]);
    // Leave the HUD dark. Draw the distant glow in the valley below
    // the stars, with an unlit rim to soften the edge of the clearing.
    p.oval(80, 72, 75, 70, 0x10102a);
    p.oval(80, 76, 70, 66, 0x181839);
    p.oval(80, 85, 65, 56, 0x202152);
    p.oval(80, 95, 60, 42, 0x34346a);
    p.oval(80, 103, 54, 29, 0x594581);
    let mut stars = Scatter(118);
    let mut i = 0;
    while i < 48 {
        let x = 14 + stars.next(132);
        let y = 9 + stars.next(78);
        p.span(y, x, x, if i % 3 == 0 { 0x968dcc } else { 0x615b97 });
        i += 1;
    }
    // Crescent and trailing wisps, above the ears but below the name.
    p.oval(104, 20, 16, 16, 0x211f48);
    p.oval(104, 20, 12, 12, 0x353163);
    p.oval(104, 20, 10, 10, 0x544778);
    p.oval(104, 20, 8, 8, 0xfabc96);
    p.oval(104, 19, 7, 7, 0xffebc4);
    p.oval(107, 17, 7, 7, 0x353163);
    p.glint(109, 17, 0xfae9be);
    p.cloud(95, 31, 10, 0x484177, 0x766296);
    p.cloud(39, 47, 12, 0x302855, 0x49427d);
    p.cloud(126, 61, 9, 0x413967, 0x5b5092);
    p.ridge(
        &[(9, 87), (29, 80), (70, 105), (129, 82), (151, 91)],
        138,
        0x212049,
    );
    p.ridge(
        &[(9, 95), (28, 90), (91, 116), (145, 91), (151, 98)],
        138,
        0x131434,
    );
    pines(&mut p);
    p.oval(80, 135, 70, 26, 0x11132e);

    let mut cropped = Canvas([NIGHT.0; SIDE * SIDE]);
    let mut y = 0;
    while y < SIDE {
        let mut x = 0;
        while x < SIDE {
            let dx = x.abs_diff(80);
            let dy = y.abs_diff(72);
            if dx * dx + dy * dy <= 70 * 70 {
                cropped.0[y * SIDE + x] = p.0[y * RENDER_WIDTH + x];
            }
            x += 1;
        }
        y += 1;
    }
    cropped
}

const fn pines(p: &mut Canvas) {
    let mut rng = Scatter(9);
    let mut x = 11;
    while x < 150 {
        let base = 105 - (x - 80i32).abs() / 7;
        let height = 7 + rng.next(9);
        let mut i = 0;
        while i < height {
            let width = i / 3;
            p.span(base + i - height, x - width, x + width, 0x131434);
            i += 1;
        }
        x += 4 + rng.next(5);
    }
}
