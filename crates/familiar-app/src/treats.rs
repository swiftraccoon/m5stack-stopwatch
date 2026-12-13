//! Shared pixel art for wild fruit, the picnic tray and the home shortcuts.
//! Index zero is transparent. A dark edge keeps small prizes readable in daylight.

use crate::hud::{LABEL, NIGHT, TRACK, pill};
use familiar_render::{Framebuffer, Rgb565};

const LEAF: Rgb565 = Rgb565::from_rgb(79, 222, 118);
const LIME: Rgb565 = Rgb565::from_rgb(208, 250, 104);

const APPLE: [&[u8; 13]; 13] = [
    b"      #  ### ",
    b"     #s##ll# ",
    b"     #s#ll#  ",
    b"  ####s####  ",
    b" #rrr###rrr# ",
    b"#rhrrrrrrrrr#",
    b"#hwrrrrrrrrr#",
    b"#hrrrrrrrrrs#",
    b"#rrrrrrrrrrs#",
    b" #rrrrrrrrs# ",
    b" #srrrrrrss# ",
    b"  #ss###ss#  ",
    b"   ##   ##   ",
];
const BERRY: [&[u8; 13]; 13] = [
    b"     ##      ",
    b" ##  #l# ### ",
    b" #ll##l##gl# ",
    b"  #glglggg#  ",
    b" ##gggglgg## ",
    b"#hhlrrglrrrs#",
    b"#hwrrrrrhrss#",
    b"#rrrhrhrrrss#",
    b" #hrrrrrhsr# ",
    b"  #rrhrrrs#  ",
    b"   #rrrhs#   ",
    b"    #rss#    ",
    b"     ###     ",
];
const CITRUS: [&[u8; 13]; 13] = [
    b"  ####  ##   ",
    b"  #llg##g#   ",
    b"   ##lgg#    ",
    b"  ###sg####  ",
    b" #hhhhrrrrr# ",
    b"#hwwhrrrrrrr#",
    b"#hwhrrrrrrrr#",
    b"#hhrrrrrrrsr#",
    b"#hrrrrrrsrss#",
    b"#rrrrrrrrrss#",
    b" #rrrrsrsss# ",
    b"  #sssssss#  ",
    b"   #######   ",
];
const FROST: [&[u8; 13]; 13] = [
    b"      #  ### ",
    b"   ###g##ll# ",
    b"  #hhhgggg#  ",
    b" #hwhrr####  ",
    b" #hrrr#hhhr# ",
    b" #rrrs#hwhrr#",
    b"  ####hrrrss#",
    b"  #hhr#rrrss#",
    b" #hwhrr####s#",
    b" #hrrrrs#ss# ",
    b" #rrrrss#### ",
    b"  #ssss#     ",
    b"   ####      ",
];

pub(super) fn fruit(fb: &mut Framebuffer<'_>, id: u8, x: i32, y: i32, scale: i32) {
    let (sprite, palette) = match id {
        0 => (&APPLE, [0xe167, 0xfbe9, 0x98a8]),
        1 => (&BERRY, [0xfa29, 0xff59, 0xc08a]),
        2 => (&CITRUS, [0xfcc5, 0xff8c, 0xf302]),
        _ => (&FROST, [0x6b5e, 0x8fdf, 0x496e]),
    };
    for (dy, row) in sprite.iter().enumerate() {
        for (dx, byte) in row.iter().enumerate() {
            let c = match byte {
                b'#' => NIGHT,
                b'r' => Rgb565(palette[0]),
                b'h' => Rgb565(palette[1]),
                b's' => Rgb565(palette[2]),
                b'g' => LEAF,
                b'l' => LIME,
                b'w' => LABEL,
                _ => continue,
            };
            for i in 0..scale {
                for j in 0..scale {
                    fb.set(
                        (x + (dx as i32 - 6) * scale + i) as usize,
                        (y + (dy as i32 - 6) * scale + j) as usize,
                        c,
                    );
                }
            }
        }
    }
}

pub(super) fn shortcuts(fb: &mut Framebuffer<'_>) {
    pill(fb, 23, 116, 24, 12, TRACK);
    pill(fb, 209, 116, 24, 12, TRACK);
    // Basket below a pair of berries.
    pill(fb, 20, 114, 6, 3, Rgb565(0xf9e9));
    pill(fb, 26, 114, 6, 3, Rgb565(0xfd27));
    for x in 20..=25 {
        fb.set(x, 110, LEAF);
    }
    for y in 116..=122 {
        let inset = (y - 116) / 3;
        for x in 15 + inset..=31 - inset {
            fb.set(
                x,
                y,
                if y < 118 {
                    Rgb565(0xff0f)
                } else if x % 3 == 2 {
                    Rgb565(0xb305)
                } else {
                    Rgb565(0xe4c9)
                },
            );
        }
    }
    // Snow caps above the green foothills.
    pill(fb, 214, 111, 4, 2, Rgb565(0xff0d));
    for (cx, peak, height) in [(206usize, 109, 12), (213, 114, 7)] {
        for dy in 0..=height {
            let w = dy * 2 / 3;
            for x in cx - w..=cx + w {
                let c = if dy < height / 3 + usize::from(x == cx) {
                    LABEL
                } else if dy + 2 >= height {
                    LEAF
                } else if x >= cx {
                    Rgb565(0x661c)
                } else {
                    Rgb565(0x453a)
                };
                fb.set(x, peak + dy, c);
            }
        }
    }
}
