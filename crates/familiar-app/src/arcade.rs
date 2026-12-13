//! Starcatch twilight sky, playfield and prize screen.

use crate::{
    Session,
    animation::Pose,
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, number, pill, sparkle, text},
    play::{COSTS, Results, Wish},
    scene,
    starcatch::{DURATION_MS, Item, Kind, Round},
    wardrobe::NAMES,
};
use familiar_render::{Framebuffer, Rgb565};

const TEAL: Rgb565 = Rgb565::from_rgb(77, 255, 235);
const CORAL: Rgb565 = Rgb565::from_rgb(255, 72, 100);

// Bound the moving objects by band. The union with the last frame
// also covers disappearing objects, even across a long dropped frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Spans([(u8, u8); scene::BANDS]);

impl Spans {
    pub const EMPTY: Self = Self([(233, 0); scene::BANDS]);
    pub const FULL: Self = Self([(0, 233); scene::BANDS]);
    pub fn include(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let first = y as usize / scene::BAND;
        let last = (y + h - 1) as usize / scene::BAND;
        for (left, right) in &mut self.0[first..=last] {
            *left = (*left).min(x as u8);
            *right = (*right).max((x + w) as u8);
        }
    }

    pub fn range(&self, band: usize) -> (usize, usize) {
        let (left, right) = self.0[band];
        (usize::from(left), usize::from(right))
    }

    pub fn union(mut self, other: Self) -> Self {
        for ((left, right), (a, b)) in self.0.iter_mut().zip(other.0) {
            *left = (*left).min(a);
            *right = (*right).max(b);
        }
        self
    }
}

pub(super) fn draw_round(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    round: &Round,
) -> Spans {
    let mut spans = Spans::EMPTY;
    let ms = session.now_ms - session.play.since;
    crate::landscape::twilight(fb);
    spans.include(79, 5, 98, 23);
    spans.include(30, 182, 173, 40);
    field(fb, round, ms, session);
    spans.include(round.x() - 36, 123, 72, 69);
    stardust(fb, round, &mut spans);
    draw_catcher(fb, scratch, session, round);
    if let Some((item, age)) = round.hit() {
        spans.include(item.x - 50, item.y - 56, 100, 78);
        burst(fb, item, age, round);
    }
    for item in round.items() {
        spans.include(item.x - 9, item.y - 26, 19, 34);
        falling(fb, item);
    }
    spans
}

fn field(fb: &mut Framebuffer<'_>, round: &Round, ms: u64, session: &Session) {
    let left = DURATION_MS - ms;
    let tint = if left <= 5000 { CORAL } else { TEAL };
    pill(fb, 116, 7, 67, 1, TRACK);
    let count = (left * 68 / DURATION_MS) as usize;
    fb.row_mut(7)[82..82 + count].fill(tint.0);
    pill(fb, 68, 24, 18, 9, TRACK);
    text(fb, "X", 68, 21, 1, LABEL);
    number(fb, round.score.into(), 116, 13, 2, GOLD);
    number(fb, left.div_ceil(1000) as u16, 162, 19, 1, tint);
    text(fb, "S", 172, 19, 1, tint);
    for x in [56, 116, 176] {
        for y in (45..140).step_by(12) {
            fb.set(x, y, Rgb565(0x9499));
            fb.set(x, y + 1, Rgb565(0x9499));
        }
        let active = x == 56 + 60 * usize::from(round.target());
        pill(fb, x, 185, 47, 3, if active { TEAL } else { TRACK });
    }
    text(fb, "A", 61, 199, 1, TEAL);
    text(fb, "B", 171, 199, 1, TEAL);
    for i in 0..5 {
        for x in [69 + i, 163 - i] {
            fb.set(x, 202 - i, LABEL);
            fb.set(x, 202 + i, LABEL);
        }
    }
    if ms < 3300 {
        let hint = if round.lean().is_some() {
            "TILT OR SLIDE"
        } else {
            "SLIDE TO MOVE"
        };
        text(fb, hint, 116, 199, 1, LABEL);
    } else if (4400..5900).contains(&ms) {
        text(fb, "DODGE RED", 116, 199, 1, CORAL);
    } else if round.combo > 1 {
        text(fb, "COMBO", 105, 199, 1, LABEL);
        number(fb, round.combo.into(), 135, 199, 1, GOLD);
    } else {
        text(fb, "CATCH STARS", 116, 199, 1, GOLD);
    }
    // Keep the catch goal visible under the steering hint. Combos can
    // break, but every prize in this round counts toward the wish.
    if let Some(Wish::Catch(goal)) = session.play.round_wish {
        if round.caught >= goal {
            text(fb, "WISH MET", 116, 212, 1, TEAL);
        } else {
            text(fb, "WISH", 96, 212, 1, COLORS[1]);
            for i in 0..goal {
                let x = 116 + usize::from(i) * 7;
                pill(
                    fb,
                    x,
                    215,
                    4,
                    2,
                    if round.caught > i { GOLD } else { TRACK },
                );
            }
        }
    } else if session.pet().progress.best > 0 {
        text(fb, "BEST", 105, 212, 1, COLORS[1]);
        number(fb, session.pet().progress.best.into(), 134, 212, 1, LABEL);
    }
}

// Leave a short arc of cooling sparks where the paws crossed the platforms.
// The trail follows elapsed time even when the watch skips a frame.
fn stardust(fb: &mut Framebuffer<'_>, round: &Round, spans: &mut Spans) {
    for ((x, age), offset) in round.trail().zip([0, 6, 2, 8, 1, 5]) {
        let rise = (age * (400 - age) / 3200) as i32;
        let y = 179 - rise - offset;
        spans.include(x - 2, y - 2, 5, 5);
        let (x, y) = (x as usize, y as usize);
        let color = match age {
            0..70 => GOLD,
            70..140 => TEAL,
            _ => COLORS[1],
        };
        let radius = match age {
            0..90 => 2,
            90..155 => 1,
            _ => 0,
        };
        for r in 1..=radius {
            fb.set(x + r, y, color);
            fb.set(x - r, y, color);
            fb.set(x, y + r, color);
            fb.set(x, y - r, color);
        }
        fb.set(x, y, if radius > 0 { LABEL } else { color });
    }
}

fn draw_catcher(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, round: &Round) {
    let mut pose = Pose::sample(session);
    let mut leap = 0.0;
    let mut flinch = 0.0;
    let mut shake = 0;
    if let Some((hit, age)) = round.hit() {
        if hit.kind == Kind::Thorn {
            flinch = (1.0 - age as f32 / 300.0).max(0.0);
            shake = match age / 60 {
                0 | 2 => -3,
                1 | 3 => 3,
                _ => 0,
            };
        } else {
            let t = age as f32 / 400.0;
            leap = 4.0 * t * (1.0 - t);
        }
    }
    pose.chase(
        56 + 60 * i32::from(round.target()) - round.x() + round.lean().unwrap_or(0),
        leap,
        flinch,
    );
    let lift = (pose.hop * 5.0) as usize;
    let cx = (round.x() + shake) as usize;
    pill(fb, cx, 181, 38, 2, TRACK);
    scene::miniature::<64, false>(fb, scratch, session, pose, (cx, 160 - lift), 92.);
}

fn ink(kind: Kind) -> Rgb565 {
    match kind {
        Kind::Star => GOLD,
        Kind::Comet => TEAL,
        Kind::Thorn => CORAL,
    }
}

fn burst(fb: &mut Framebuffer<'_>, item: Item, age: u64, round: &Round) {
    // Float in a lane gap so the next falling object stays legible.
    let x = if item.x == 176 {
        146
    } else {
        item.x as usize + 30
    };
    let y = item.y as usize - 24 - age as usize / 14;
    if item.kind == Kind::Thorn {
        pill(fb, x, y, 36, 6, NIGHT);
        text(fb, "OUCH", x, y - 3, 1, CORAL);
    } else {
        pill(fb, x, y, 20, 6, NIGHT);
        text(fb, "+", x - 4, y - 3, 1, ink(item.kind));
        number(
            fb,
            round.points(item.kind).into(),
            x + 3,
            y - 3,
            1,
            ink(item.kind),
        );
    }
    let radius = 12 + age as i32 / 14;
    for (dx, dy) in [
        (-5, -1),
        (5, -1),
        (-3, -4),
        (3, -4),
        (0, -5),
        (-4, 2),
        (4, 2),
    ] {
        let x = (item.x + radius * dx / 5) as usize;
        let y = (item.y + radius * dy / 5) as usize;
        let tint = ink(item.kind);
        fb.set(x, y, tint);
        if age < 230 {
            for d in 0..=2 {
                fb.set(x - d, y, tint);
                fb.set(x + d, y, tint);
                fb.set(x, y - d, tint);
                fb.set(x, y + d, tint);
            }
            fb.set(x, y, LABEL);
        }
    }
}

fn falling(fb: &mut Framebuffer<'_>, item: Item) {
    let x = item.x as usize;
    let y = item.y as usize;
    let color = ink(item.kind);
    let thorn = item.kind == Kind::Thorn;
    if !thorn {
        let trail = if item.kind == Kind::Star { 13 } else { 26 };
        for d in 6..=trail.min(y - 25) {
            let w = (trail - d) / 6;
            for i in x - w..=x + w {
                fb.set(
                    i,
                    y - d,
                    if item.kind == Kind::Star {
                        Rgb565(0xf3c9)
                    } else {
                        Rgb565(0x3ddb)
                    },
                );
            }
        }
    }
    // Numeric silhouettes leave a readable outline even over the pet.
    let widths = if thorn {
        [1, 2, 7, 7, 6, 6, 8, 9, 8, 6, 6, 7, 7, 2, 1]
    } else {
        [0, 1, 2, 2, 3, 8, 7, 6, 5, 4, 4, 5, 5, 5, 5]
    };
    for (row, r) in widths.into_iter().enumerate() {
        let py = y + row - 7;
        let cut = if thorn { 0 } else { row.saturating_sub(11) };
        for px in x - r..=x + r {
            if px.abs_diff(x) < cut {
                continue;
            }
            let value = if thorn && (row > 10 || px > x + 3) {
                Rgb565(0xb86a)
            } else if !thorn && px <= x && row < 8 {
                LABEL
            } else {
                color
            };
            fb.set(px, py, value);
        }
    }
    for eye in [x - 2, x + 2] {
        fb.set(eye, y, NIGHT);
        fb.set(eye, y + 1, NIGHT);
        if thorn {
            fb.set(if eye < x { eye - 1 } else { eye + 1 }, y - 1, NIGHT);
        }
    }
}

pub(super) fn draw_results(
    fb: &mut Framebuffer<'_>,
    session: &Session,
    result: &Results,
    warning: bool,
) -> Spans {
    crate::landscape::twilight(fb);
    let ms = session.now_ms - session.play.since;
    let progress = session.pet.progress;
    text(
        fb,
        if result.record {
            "NEW BEST"
        } else {
            "STARCATCH"
        },
        116,
        24,
        2,
        LABEL,
    );
    number(fb, result.score.into(), 116, 48, 4, GOLD);
    for (x, y) in [(53, 60), (172, 51), (61, 77), (185, 69)] {
        sparkle(fb, x, y + ((ms / 180 + x as u64) % 3) as usize);
    }
    text(fb, "BEST", 74, 84, 1, LABEL);
    number(fb, progress.best.into(), 101, 84, 1, GOLD);
    text(fb, "COMBO", 137, 84, 1, LABEL);
    number(fb, result.best_combo.into(), 166, 84, 1, TEAL);
    pill(fb, 116, 126, 180, 28, NIGHT);
    sparkle(fb, 72, 112);
    text(fb, "+", 85, 109, 1, GOLD);
    number(fb, result.earned, 98, 109, 1, GOLD);
    text(
        fb,
        if result.wish { "WISH MET" } else { "STARS" },
        139,
        109,
        1,
        LABEL,
    );
    if let Some(id) = result.unlock {
        text(
            fb,
            "NEW",
            109 - NAMES[usize::from(id)].len() * 6,
            124,
            1,
            TEAL,
        );
        text(fb, NAMES[usize::from(id)], 129, 122, 2, TEAL);
    } else if let Some(&goal) = COSTS.iter().find(|&&goal| goal > progress.stars) {
        text(fb, "NEXT LOOK IN", 94, 124, 1, LABEL);
        number(fb, goal - progress.stars, 147, 124, 1, GOLD);
        sparkle(fb, 166, 127);
    } else {
        text(fb, "ALL LOOKS OPEN", 116, 124, 1, TEAL);
    }
    text(fb, "TAP TO TRY", 116, 141, 1, COLORS[1]);
    pill(fb, 76, 178, 68, 13, TRACK);
    text(fb, "A HOME", 76, 175, 1, LABEL);
    pill(fb, 156, 178, 68, 13, TEAL);
    text(fb, "B AGAIN", 156, 175, 1, NIGHT);
    if warning {
        text(fb, "NOT SAVED", 116, 202, 1, CORAL);
    }
    Spans::FULL
}
