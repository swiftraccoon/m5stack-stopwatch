//! Trail map, running fox, finish ceremony and picnic.

use crate::{
    Session,
    animation::{Pose, wave},
    arcade::Spans,
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, heart, number, pill, sparkle, text},
    landscape::{self, NAMES},
    outing::{Basket, Page, SERVINGS, Summary, TRAY, available, favorite},
    play::name,
    scene::miniature,
    trail::{Kind, Trail},
    treats::fruit,
};
use familiar_render::{Framebuffer, Rgb565};

const MINT: Rgb565 = Rgb565::from_rgb(123, 255, 204);
const FOODS: [&str; 4] = ["APPLE", "BERRY", "ORANGE", "FROSTBERRY"];
const RANK: [&str; 4] = ["TRY AGAIN", "BRONZE", "SILVER", "GOLD"];

/// Return the landscape region and the bounds of everything drawn over it.
pub(super) fn draw(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    page: &Page,
    warning: bool,
) -> (u8, Spans) {
    let region = match page {
        Page::Map(region) => *region,
        Page::Run(run) => run.region,
        Page::Finish(result) => result.region,
        Page::Picnic(_) => 0,
    };
    landscape::draw(fb, region);
    let ms = session.now_ms - session.play.since;
    let mut spans = Spans::FULL;
    match page {
        Page::Map(region) => map(fb, scratch, session, *region, ms),
        Page::Run(run) => {
            spans = running(fb, scratch, session, run, ms);
        }
        Page::Finish(result) => finish(fb, result, ms),
        Page::Picnic(basket) => picnic(fb, scratch, session, basket),
    }
    pill(fb, 59, 33, 22, 11, NIGHT);
    text(fb, "X", 59, 30, 1, LABEL);
    if warning {
        pill(fb, 116, 217, 65, 6, NIGHT);
        text(fb, "NOT SAVED", 116, 214, 1, COLORS[3]);
    }
    (region, spans)
}

fn title(fb: &mut Framebuffer<'_>, label: &str) {
    pill(fb, 116, 25, 87, 13, NIGHT);
    text(fb, label, 116, 18, 2, LABEL);
}

fn medal(fb: &mut Framebuffer<'_>, rank: u8, x: usize, y: usize) {
    let color = [TRACK, Rgb565(0xd3c5), Rgb565(0xaf1f), GOLD][usize::from(rank)];
    for dy in 0..10 {
        let dx = dy / 2;
        for i in 0..5 {
            fb.set(x - 9 + i + dx, y - 13 + dy, COLORS[3]);
            fb.set(x + 5 + i - dx, y - 13 + dy, COLORS[1]);
        }
    }
    pill(fb, x, y + 2, 19, 9, NIGHT);
    pill(fb, x, y + 2, 15, 7, color);
    if rank > 0 {
        text(
            fb,
            ["", "B", "S", "G"][usize::from(rank)],
            x,
            y - 1,
            1,
            NIGHT,
        );
    } else {
        text(fb, "0", x, y - 1, 1, LABEL);
    }
}

fn map(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, region: u8, ms: u64) {
    let progress = session.pet.progress;
    let open = available(&progress, region);
    title(fb, NAMES[usize::from(region)]);
    for (i, rank) in progress.medals.into_iter().enumerate() {
        let x = 87 + 29 * i;
        if usize::from(region) == i {
            pill(fb, x, 55, 26, 13, NIGHT);
        }
        if rank > 0 {
            medal(fb, rank, x, 55);
        } else {
            fruit(fb, (i + 1) as u8, x as i32, 55, 1);
        }
    }
    for (x, left) in [(26, true), (206, false)] {
        pill(fb, x, 114, 26, 13, NIGHT);
        for i in 0..7 {
            let dx = if left { x - 4 + i } else { x + 2 - i };
            for d in 0..3 {
                fb.set(dx + d, 114 - i, LABEL);
                fb.set(dx + d, 114 + i, LABEL);
            }
        }
    }
    let pose = Pose::sample(session);
    pill(fb, 116, 163, 72, 3, TRACK);
    miniature::<102, false>(fb, scratch, session, pose, (116, 129), 148.);
    if open {
        let y = (181. + wave(ms, 1520)) as usize;
        pill(fb, 116, y, 92, 10, NIGHT);
        text(fb, "TAP TO RUN", 116, y - 3, 1, MINT);
        text(
            fb,
            ["EASY", "BRISK", "FAST"][usize::from(region)],
            116,
            199,
            1,
            GOLD,
        );
        text(fb, "HOLD TO JUMP HIGH", 116, 211, 1, LABEL);
    } else {
        pill(fb, 116, 181, 100, 10, NIGHT);
        text(fb, "WIN A MEDAL IN", 116, 178, 1, LABEL);
        text(fb, NAMES[usize::from(region - 1)], 116, 197, 2, GOLD);
    }
}

fn running(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    run: &Trail,
    ms: u64,
) -> Spans {
    let mut spans = Spans::EMPTY;
    spans.include(70, 7, 102, 40);
    spans.include(46, 189, 140, 35);
    // The upper landscape is fixed. Flow the turf and nearby dust at
    // ground speed to make the footfalls and jumps readable.
    let distance = run.distance();
    for x in 0..233 {
        let t = (x + distance as usize) % 47;
        if t < 8 || (17..21).contains(&t) {
            let y = if t < 8 { 165 } else { 167 };
            fb.set(
                x,
                y,
                if run.region == 0 {
                    Rgb565(0x7da4)
                } else {
                    LABEL
                },
            );
        }
    }
    spans.include(0, 160, 233, 8);
    let lift = run.lift();
    let y = 143 - lift;
    pill(fb, 77, 163, (36 - lift / 4) as usize, 2, TRACK);
    let mut pose = Pose::sample(session);
    let mut flinch = 0.;
    if let Some((kind, age)) = run.hit() {
        match kind {
            Kind::Log => {
                flinch = (1. - age as f32 / 320.).max(0.);
                pill(fb, 77, 107, 43, 7, NIGHT);
                text(fb, "OOPS", 77, 104, 1, COLORS[3]);
                spans.include(54, 98, 47, 18);
            }
            Kind::Fruit => {
                let rise = age as usize / 20;
                for dx in [51, 98] {
                    sparkle(fb, dx, y as usize - 11 - rise);
                }
            }
        }
    }
    pose.run(distance, lift, flinch);
    miniature::<64, true>(fb, scratch, session, pose, (77, y as usize), 91.);
    spans.include(44, y - 33, 66, 66);
    for item in run.items() {
        let x = item.x;
        match item.kind {
            Kind::Log => log(fb, x, item.y),
            Kind::Fruit => fruit(fb, run.region + 1, x, item.y, 1),
        }
        let lo = (x - 13).max(0);
        let hi = (x + 14).min(233);
        if hi > lo {
            spans.include(lo, item.y - 12, hi - lo, 24);
        }
    }
    pill(fb, 116, 25, 86, 14, NIGHT);
    fruit(fb, run.region + 1, 92, 23, 1);
    number(fb, run.caught.into(), 121, 16, 2, LABEL);
    number(fb, run.goal().into(), 147, 20, 1, GOLD);
    pill(fb, 116, 36, 65, 1, TRACK);
    let pixels = usize::from(run.progress()) * 65 / 100;
    fb.row_mut(36)[84..84 + pixels].fill(MINT.0);
    if ms < 2140 {
        text(fb, "TAP TO JUMP", 116, 194, 1, LABEL);
    } else if ms < 6700 {
        text(fb, "HOLD FOR HEIGHT", 116, 194, 1, LABEL);
    } else if run.combo > 1 {
        text(fb, "COMBO", 106, 194, 1, LABEL);
        number(fb, run.combo.into(), 135, 194, 1, GOLD);
    } else {
        text(fb, "CLEAR THE LOGS", 116, 194, 1, LABEL);
    }
    if run.bumps == 0 && ms > 6700 {
        text(fb, "CLEAN RUN", 116, 206, 1, MINT);
    }
    spans
}

fn log(fb: &mut Framebuffer<'_>, x: i32, y: i32) {
    for dy in -8i32..=8 {
        let edge = if dy.abs() > 6 { 2 } else { 0 };
        for dx in -11 + edge..=11 - edge {
            let ring = (dx + 5i32).pow(2) + dy * dy;
            let ink = if dy.abs() == 8 || dx.abs() == 11 - edge || (48..=63).contains(&ring) {
                NIGHT
            } else if ring < 48 {
                if (14..=26).contains(&ring) {
                    Rgb565(0xbb04)
                } else {
                    Rgb565(0xff32)
                }
            } else {
                match dy {
                    -7..=-5 => Rgb565(0xd429),
                    -2 | 4 => Rgb565(0x60e3),
                    _ => Rgb565(0x9a05),
                }
            };
            fb.set((x + dx) as usize, (y + dy) as usize, ink);
        }
    }
}

fn finish(fb: &mut Framebuffer<'_>, s: &Summary, ms: u64) {
    title(fb, NAMES[usize::from(s.region)]);
    pill(fb, 116, 103, 168, 55, NIGHT);
    let rank = usize::from(s.medal);
    if rank > 0 {
        medal(fb, s.medal, 74, 72);
        text(fb, RANK[rank], 128, 65, 2, GOLD);
        if s.improved {
            text(fb, "NEW MEDAL", 116, 52, 1, MINT);
        }
    } else {
        text(fb, RANK[rank], 116, 65, 2, LABEL);
    }
    fruit(fb, s.region + 1, 72, 94, 1);
    number(fb, s.fruit.into(), 89, 91, 1, LABEL);
    text(fb, "OF", 106, 91, 1, COLORS[1]);
    number(fb, s.total.into(), 123, 91, 1, LABEL);
    text(fb, "+", 142, 91, 1, GOLD);
    number(fb, s.earned, 154, 91, 1, GOLD);
    sparkle(fb, 169, 94);
    text(fb, "BEST COMBO", 106, 106, 1, COLORS[1]);
    number(fb, s.combo.into(), 148, 106, 1, LABEL);
    if s.medal > 0 {
        pill(fb, 116, 133, 113, 12, MINT);
        text(fb, "SHARE A SNACK", 116, 130, 1, NIGHT);
    } else {
        text(fb, "JUMP FOR FRUIT", 116, 130, 1, GOLD);
    }
    pill(fb, 77, 181, 66, 13, TRACK);
    pill(fb, 155, 181, 68, 13, NIGHT);
    text(fb, "A MAP", 77, 178, 1, LABEL);
    text(fb, "B AGAIN", 155, 178, 1, MINT);
    if let Some(id) = s.outfit {
        text(fb, "NEW LOOK", 116, 198, 1, GOLD);
        text(
            fb,
            crate::wardrobe::NAMES[usize::from(id)],
            116,
            210,
            1,
            LABEL,
        );
    } else if s.medal > 0 {
        text(fb, FOODS[usize::from(s.region + 1)], 116, 200, 1, GOLD);
        for x in [64, 168] {
            sparkle(fb, x, 203 + (ms / 200 % 3) as usize);
        }
    }
}

fn picnic(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, basket: &Basket) {
    let pet = &session.pet;
    let preferred = favorite(pet.seed);
    title(fb, "PICNIC");
    let bite = basket.taste.map(|b| (b, session.now_ms - b.start));
    pill(fb, 116, 48, 108, 10, NIGHT);
    if let Some((bite, _)) = bite {
        text(
            fb,
            if bite.favorite {
                "MY FAVORITE"
            } else {
                "YUMMY"
            },
            116,
            45,
            1,
            GOLD,
        );
    } else {
        text(fb, name(pet.seed), 85, 45, 1, LABEL);
        text(fb, "LOVES", 121, 45, 1, COLORS[3]);
        fruit(fb, preferred, 151, 48, 1);
    }
    let mut pose = Pose::sample(session);
    pose.taste(
        basket.drag.map(|(_, p)| p),
        bite.map(|(b, t)| (t, b.favorite)),
    );
    let up = (pose.hop * 5.) as usize;
    pill(fb, 116, 149, 83, 4, TRACK);
    miniature::<112, false>(fb, scratch, session, pose, (116, 110 - up), 170.);
    // A gingham blanket under the four servings.
    for y in 160..=200 {
        let inset = (y - 160) / 2;
        for x in 32 + inset..=200 - inset {
            let color = match (x / 6 % 2) + (y / 6 % 2) {
                0 => Rgb565(0xae97),
                1 => Rgb565(0x7475),
                _ => Rgb565(0x3b12),
            };
            fb.set(x, y, color);
        }
    }
    for (i, cx) in SERVINGS.into_iter().enumerate() {
        let x = usize::from(cx);
        let open = i == 0 || pet.progress.medals[i - 1] > 0;
        pill(fb, x, usize::from(TRAY), 35, 17, NIGHT);
        if !open {
            fruit(fb, i as u8, i32::from(cx), 176, 1);
            text(fb, "LOCK", x, 184, 1, COLORS[1]);
        } else if basket.drag.is_none_or(|(id, _)| usize::from(id) != i) {
            fruit(fb, i as u8, i32::from(cx), 180, 2);
            if i == usize::from(preferred) {
                heart(fb, x + 9, 162, COLORS[3]);
            }
        }
    }
    if let Some((snack, (x, y))) = basket.drag {
        fruit(fb, snack, i32::from(x), i32::from(y), 2);
    }
    if let Some((b, age)) = bite {
        if age < 240 {
            let t = age as i32;
            let mix = |a, b| (a * (240 - t) + b * t) / 240;
            fruit(
                fb,
                b.snack,
                mix(i32::from(b.from.0), 116),
                mix(i32::from(b.from.1), 115),
                if t < 155 { 2 } else { 1 },
            );
        } else if age < 1300 {
            for x in [65, 159] {
                heart(fb, x, 116 - (age / 28) as usize, COLORS[3]);
            }
        }
    }
    if let Some(id) = basket.locked {
        text(fb, "WIN", 90, 210, 1, LABEL);
        text(fb, NAMES[usize::from(id)], 131, 210, 1, GOLD);
    } else if let Some((b, _)) = bite {
        text(
            fb,
            if b.favorite {
                "+3 BOND  +10 JOY"
            } else {
                "+1 BOND"
            },
            116,
            210,
            1,
            GOLD,
        );
    } else {
        text(fb, "DRAG A SNACK", 116, 210, 1, LABEL);
    }
}
