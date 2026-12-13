//! Keep the invitation near the pet's feet and its face clear as the
//! decorations rise or fall. All positions derive from elapsed time.

use familiar_render::Framebuffer;

use super::{CELEBRATE_MS, DAY_TICKS, Occasion, Session};
use crate::{
    animation::wave,
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, heart, number, pill, sparkle, text},
};

use Occasion::*;

pub(crate) fn prompt(fb: &mut Framebuffer<'_>, session: &Session) -> bool {
    let Some(invite) = session.calendar.current.filter(|i| !i.celebrating) else {
        return false;
    };
    let (label, ink) = match invite.event {
        Birthday => ("MAKE A WISH", GOLD),
        Sunrise => ("SAY GOOD MORNING", GOLD),
        Petals => ("TOSS PETALS", COLORS[3]),
        Bubbles => ("POP BUBBLES", COLORS[2]),
        Leaves => ("TOSS LEAVES", COLORS[0]),
        Snow => ("MAKE IT SNOW", LABEL),
        Lanterns => ("LIGHT LANTERNS", COLORS[0]),
        Bedtime => ("ROCK TO SLEEP", COLORS[1]),
    };
    pill(fb, 80, 153, label.len() * 6 + 22, 7, ink);
    text(fb, label, 80, 150, 1, NIGHT);
    true
}

pub(crate) fn draw(fb: &mut Framebuffer<'_>, session: &Session) {
    let Some(invite) = session.calendar.current else {
        return;
    };
    let ms = session.now_ms - invite.since;
    if invite.celebrating {
        shower(fb, invite.event, ms);
    }
    if invite.event == Birthday {
        cake(fb, ms, !invite.celebrating);
        let days = (session.pet.age_ticks / DAY_TICKS).min(9999) as u16;
        pill(fb, 80, 14, 58, 7, TRACK);
        text(fb, "DAY", 65, 11, 1, LABEL);
        number(fb, days, 91, 11, 1, GOLD);
    } else if !invite.celebrating {
        let y = (116. + 3. * wave(ms, 1700)) as usize;
        sparkle(fb, 12, y + 8);
        sparkle(fb, 36, y - 10);
        ornament(fb, invite.event, 24, y);
    }
}

fn cake(fb: &mut Framebuffer<'_>, ms: u64, lit: bool) {
    pill(fb, 30, 136, 32, 2, COLORS[1]);
    pill(fb, 30, 134, 32, 1, LABEL);
    pill(fb, 30, 127, 26, 6, COLORS[3]);
    pill(fb, 30, 128, 26, 1, LABEL);
    pill(fb, 30, 122, 28, 3, LABEL);
    for x in [20, 26, 33, 39] {
        pill(fb, x, 124, 4, 2, LABEL);
    }
    for x in [22, 38] {
        pill(fb, x, 118, 6, 3, COLORS[3]);
        fb.set(x - 1, 117, LABEL);
    }
    pill(fb, 30, 115, 4, 2, COLORS[2]);
    pill(fb, 30, 111, 4, 2, LABEL);
    if lit {
        let x = (30. + 1.4 * wave(ms, 420)) as usize;
        pill(fb, x, 104, 6, 3, COLORS[0]);
        sparkle(fb, x, 102);
    } else {
        heart(fb, 26, 98, COLORS[3]);
    }
}

fn shower(fb: &mut Framebuffer<'_>, event: Occasion, ms: u64) {
    // Stagger launches and vary the travel time. The cake throws confetti
    // in arcs, petals and snow drift down, and the lighter ornaments rise.
    let count = if event == Birthday { 16 } else { 10 };
    for n in 0..count {
        let delay = n * 1200 / count;
        let duration = CELEBRATE_MS - 1400 + n % 4 * 90;
        if !(delay..delay + duration).contains(&ms) {
            continue;
        }
        let t = (ms - delay) as f32 / duration as f32;
        let side = if n % 2 == 0 { 1. } else { -1. };
        let drift = wave(ms + n * 300, 1770) * 7.;
        let x = (80. - side * (52. + (n % 5) as f32 * 3.) + drift) as usize;
        let y = match event {
            Birthday => 126. - 448. * t * (1. - t),
            Petals | Leaves | Snow => 14. + 118. * t,
            _ => 132. - 118. * t,
        } as usize;
        if t > 0.88 || n % 3 == 2 {
            sparkle(fb, x, y);
        } else if event == Birthday {
            let ink = COLORS[n as usize % COLORS.len()];
            for i in 0..5 {
                pill(fb, x + i / 2, y + i, 2, 1, ink);
            }
        } else if event == Sunrise && n % 3 == 1 {
            heart(fb, x - 4, y - 3, COLORS[3]);
        } else {
            ornament(fb, event, x, y);
        }
    }
}

fn ornament(fb: &mut Framebuffer<'_>, event: Occasion, x: usize, y: usize) {
    let disc = |fb: &mut Framebuffer<'_>, x, y, r, color| pill(fb, x, y, r * 2, r, color);
    match event {
        Sunrise | Petals => {
            let rim = if event == Sunrise {
                COLORS[0]
            } else {
                COLORS[3]
            };
            for (dx, dy) in [(5, 0), (3, 4), (-3, 4), (-5, 0), (-3, -4), (3, -4)] {
                disc(
                    fb,
                    x.saturating_add_signed(dx),
                    y.saturating_add_signed(dy),
                    3,
                    rim,
                );
            }
            disc(fb, x, y, if event == Sunrise { 6 } else { 3 }, GOLD);
            if event == Sunrise {
                for eye in [x - 2, x + 2] {
                    fb.set(eye, y - 1, NIGHT);
                    fb.set(eye, y, NIGHT);
                }
                pill(fb, x, y + 2, 2, 0, NIGHT);
            }
        }
        Bubbles => {
            disc(fb, x, y, 7, COLORS[2]);
            disc(fb, x, y, 6, COLORS[1]);
            disc(fb, x, y - 1, 5, TRACK);
            disc(fb, x - 2, y - 3, 2, LABEL);
            fb.set(x + 3, y + 3, LABEL);
        }
        Leaves => {
            let maple = [
                0x0040, 0x00e0, 0x01f0, 0x01f0, 0x09f2, 0x0ffe, 0x1fff, 0x0ffe, 0x07fc, 0x03f8,
                0x07fc, 0x0040, 0x0040, 0x0020,
            ];
            for (i, row) in maple.into_iter().enumerate() {
                for j in 0..13 {
                    if row & (1 << j) != 0 {
                        let ink = if j == 6 {
                            GOLD
                        } else if i + j < 12 {
                            COLORS[0]
                        } else {
                            COLORS[3]
                        };
                        fb.set(x + j - 6, y + i - 6, ink);
                    }
                }
            }
        }
        Snow => {
            for i in 0..13 {
                fb.set(x + i - 6, y, LABEL);
                fb.set(x, y + i - 6, LABEL);
                if (2..=10).contains(&i) {
                    fb.set(x + i - 6, y + i - 6, COLORS[2]);
                    fb.set(x + i - 6, y + 6 - i, COLORS[2]);
                }
            }
            disc(fb, x, y, 2, LABEL);
        }
        Lanterns => {
            pill(fb, x, y - 7, 6, 1, GOLD);
            disc(fb, x, y, 7, COLORS[3]);
            disc(fb, x, y, 5, COLORS[0]);
            disc(fb, x, y + 1, 3, GOLD);
            pill(fb, x, y + 7, 6, 1, GOLD);
            pill(fb, x, y + 10, 2, 1, COLORS[3]);
        }
        Bedtime => {
            disc(fb, x, y, 8, LABEL);
            disc(fb, x + 3, y - 3, 7, NIGHT);
            text(fb, "Z", x + 4, y - 7, 1, COLORS[1]);
        }
        Birthday => {}
    }
}
