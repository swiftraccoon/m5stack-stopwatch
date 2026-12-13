//! A quiet watch face for the dim interval. Every visible detail is in the
//! snapshot, so an unchanged scan needs neither a render nor a transfer.

use crate::{
    Session, Species,
    hud::{COLORS, GOLD, NIGHT, block, text},
    play::{self, Wish},
};
use familiar_render::{Framebuffer, Rgb565};

// The dim scene has room to travel farther than the touch controls.
const POSITIONS: [(usize, usize); 6] = [
    (110, 98),
    (116, 94),
    (122, 98),
    (122, 106),
    (116, 110),
    (110, 106),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Snapshot {
    minute: Option<u16>,
    name: &'static str,
    species: Species,
    caption: &'static str,
    asleep: bool,
    position: usize,
    warning: bool,
}

impl Snapshot {
    pub fn new(session: &Session, warning: bool) -> Self {
        let pet = session.pet();
        let caption = if warning {
            "NOT SAVED"
        } else if pet.asleep {
            "ASLEEP"
        } else if session.nest.available() {
            "GIFT READY"
        } else {
            Wish::current(pet).prompt()
        };
        Self {
            minute: session.local_minute(),
            name: play::name(pet.seed),
            species: pet.species,
            caption,
            asleep: pet.asleep,
            position: (session.now_ms / 15_000 % POSITIONS.len() as u64) as usize,
            warning,
        }
    }

    pub fn draw(self, fb: &mut Framebuffer<'_>) {
        fb.fill(NIGHT);
        let (x, y) = POSITIONS[self.position];
        let color = match self.species {
            Species::Fox => COLORS[0],
            Species::Kitten => COLORS[1],
        };
        face(fb, x, y - 40, color, self);
        if let Some(minute) = self.minute {
            let digits = |n: u16| [b'0' + (n / 10) as u8, b'0' + (n % 10) as u8];
            let [h1, h2] = digits(minute / 60);
            let [m1, m2] = digits(minute % 60);
            let clock = [h1, h2, b' ', m1, m2];
            text(
                fb,
                core::str::from_utf8(&clock).expect("ASCII clock"),
                x,
                y,
                4,
                Rgb565(0x8cb3),
            );
            for dy in [7, 19] {
                block(fb, x - 2, y + dy, 4, color);
            }
        } else {
            text(fb, self.name, x, y, 4, Rgb565(0x8cb3));
        }
        let ink = if self.warning {
            COLORS[3]
        } else {
            Rgb565(0x6492)
        };
        text(fb, self.caption, x, y + 44, 1, ink);
    }
}

// Outline the ears and muzzle with a small number of lit pixels.
fn face(fb: &mut Framebuffer<'_>, x: usize, y: usize, ink: Rgb565, pet: Snapshot) {
    for side in [-1, 1] {
        let mut pixel = |dx: i32, dy, color| fb.set((x as i32 + side * dx) as usize, y + dy, color);
        for i in 0..12 {
            for width in 0..2 {
                pixel(14 - i / 4 - width, i as usize, ink);
                pixel(14 - i - width, (i * 2 / 3) as usize, ink);
                pixel(13 - i * i / 14 - width, 11 + i as usize, ink);
            }
        }
        for i in 0..6 {
            pixel(i, 7, ink);
            pixel(i, 8, ink);
            pixel(i, 22, ink);
            pixel(i, 23, ink);
        }
        for i in 0..4 {
            if pet.asleep {
                pixel(5 + i, 15, ink);
            } else {
                pixel(6, 12 + i as usize, ink);
                pixel(7, 12 + i as usize, ink);
            }
        }
        if pet.species == Species::Kitten {
            for dx in 0..6 {
                pixel(13 + dx, 15 - dx as usize / 3, ink);
                pixel(12 + dx, 17 + dx as usize / 3, ink);
            }
        }
        pixel(1, 17, GOLD);
        pixel(0, 17, GOLD);
        pixel(0, 18, GOLD);
    }
}
