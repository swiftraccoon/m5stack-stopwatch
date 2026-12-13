//! The pet moves with each footfall and roll. Keep every control inside
//! the clipped home viewport, with the owner's progress visible below.

use super::{Activity, Balance, Rock, Walk};
use crate::{
    Session,
    animation::{Pose, wave},
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, heart, number, pill, sparkle, text},
    landscape, scene,
};
use familiar_render::{Framebuffer, Rgb565};

pub(crate) fn draw(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session) {
    let Some(activity) = &session.companion.activity else {
        return;
    };
    let ms = session.companion_ms();
    let title = match activity {
        Activity::Walk(walk) => {
            stroll(fb, scratch, session, walk, ms);
            "WALK"
        }
        Activity::Rock(rock) => {
            lullaby(fb, scratch, session, rock, ms);
            "ROCK"
        }
        Activity::Balance(game) => {
            firelight(fb, scratch, session, game, ms);
            "BALANCE"
        }
        Activity::Result { title, stars } => {
            if session.pet.asleep {
                landscape::moonrise(fb);
                // Keep the rising moon visible above the sleeping pet.
                text(fb, title, 80, 101, 1, LABEL);
            }
            scene::miniature::<94, false>(
                fb,
                scratch,
                session,
                Pose::sample(session),
                (80, if session.pet.asleep { 62 } else { 69 }),
                if session.pet.asleep { 125. } else { 140. },
            );
            if *stars > 0 {
                for x in [31, 129] {
                    let y = (58. + 6. * wave(u64::from(ms) + x * 12, 1450)) as usize;
                    sparkle(fb, x as usize, y);
                }
                pill(fb, 80, 120, 80, 9, TRACK);
                text(fb, "+", 53, 117, 1, GOLD);
                number(fb, *stars, 61, 117, 1, GOLD);
                text(
                    fb,
                    if *stars == 1 { "STAR" } else { "STARS" },
                    87,
                    117,
                    1,
                    LABEL,
                );
                sparkle(fb, 111, 120);
            } else {
                text(fb, "BACK HOME", 80, 117, 1, COLORS[2]);
            }
            title
        }
    };
    if !session.pet.asleep {
        text(fb, title, 80, 4, 2, LABEL);
    }
    if !matches!(activity, Activity::Result { .. }) {
        let limit = activity.limit_ms();
        let width = (limit.saturating_sub(ms) * 100 / limit) as usize;
        pill(fb, 80, 23, 100, 1, TRACK);
        fb.row_mut(23)[30..30 + width].fill(COLORS[1].0);
    }
    pill(fb, 80, 149, 60, 8, TRACK);
    text(fb, "BACK", 80, 146, 1, LABEL);
}

fn stroll(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, walk: &Walk, ms: u32) {
    let distance = walk.distance(ms);
    // Two bands of hills pass slowly behind the pet. The stepping stones
    // and feet travel at the same pace, including when the player stops.
    for (x, y, width) in [(49, 84, 54), (100, 79, 77), (124, 86, 38)] {
        pill(fb, x, y, width, 8, Rgb565(0x124d));
    }
    pill(fb, 120, 49, 18, 9, COLORS[0]);
    pill(fb, 120, 47, 14, 7, GOLD);
    for i in 0..4 {
        let x = 22 + (i * 29 + 116 - distance as usize / 8) % 116;
        let base = 88 - (i * 7 % 9);
        for j in 0..14 {
            let width = 1 + j / 3;
            fb.row_mut(base + j - 14)[x - width..=x + width].fill(0x1b2e);
        }
    }
    pill(fb, 80, 94, 123, 5, Rgb565(0x23b0));
    for i in 0..6 {
        let x = 25 + (i * 19 + 114 - distance as usize % 114) % 114;
        pill(fb, x, 93 + (i % 2) * 3, 7, 1, Rgb565(0x4d92));
    }
    let mut pose = Pose::sample(session);
    pose.run(distance, 0, 0.);
    scene::miniature::<80, true>(fb, scratch, session, pose, (80, 66), 115.);
    number(fb, u16::from(walk.steps), 41, 106, 2, GOLD);
    text(fb, "OF 24 STEPS", 96, 110, 1, LABEL);
    let hint = if ms < 3000 {
        "SCREEN WILL REST"
    } else {
        "TAP TO CHECK"
    };
    text(fb, hint, 80, 126, 1, COLORS[2]);
}

fn lullaby(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, rock: &Rock, ms: u32) {
    let roll = i32::from(rock.roll.offset.clamp(-340, 340));
    let center = (80 + roll / 22) as usize;
    for (x, y) in [(33, 47), (126, 52), (115, 35), (45, 73)] {
        sparkle(
            fb,
            x,
            (y as f32 + 2. * wave(u64::from(ms) + x as u64 * 13, 2300)) as usize,
        );
    }
    // A cradle hangs from two cords. The pet and blanket share its swing.
    for y in 30..90 {
        let shift = roll * (y - 30) / 1320;
        for x in [42, 118] {
            fb.set((x + shift) as usize, y as usize, TRACK);
        }
    }
    let mut pose = Pose::sample(session);
    pose.chase(roll / 6, 0., 0.);
    scene::miniature::<78, false>(fb, scratch, session, pose, (center, 68), 116.);
    for n in 0..10 {
        let color = if n < 3 { COLORS[1] } else { Rgb565(0x624f) };
        for x in -38i32..=38 {
            let y = 95 + n - x * x / 135 + roll * x / 3500;
            fb.set((center as i32 + x) as usize, y as usize, color);
        }
    }
    for i in 0..Rock::GOAL {
        let ink = if i < rock.sways { COLORS[3] } else { TRACK };
        heart(fb, 41 + usize::from(i) * 14, 110, ink);
    }
    let hint = if ms < rock.ease_until {
        "MORE GENTLY"
    } else if !rock.roll.ready(ms) {
        rock.roll.calibration_hint()
    } else if rock.direction() < 0 {
        "SWAY LEFT"
    } else {
        "SWAY RIGHT"
    };
    text(fb, hint, 80, 125, 1, COLORS[2]);
}

fn firelight(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    game: &Balance,
    ms: u32,
) {
    let goal = game.target().unwrap_or(0);
    let offset = game.roll.offset.clamp(-360, 360);
    let mut pose = Pose::sample(session);
    pose.chase(i32::from(offset) / 6, 0., 0.);
    scene::miniature::<72, false>(fb, scratch, session, pose, (80, 58), 102.);
    pill(fb, 80, 95, 118, 4, TRACK);
    let x = (80 + goal / 7) as usize;
    pill(fb, x, 95, 22, 8, COLORS[2]);
    pill(fb, x, 95, 18, 6, NIGHT);
    let width = (20 * game.held_ms(ms) / Balance::HOLD_MS) as usize;
    if width >= 4 {
        pill(fb, x, 106, width, 1, GOLD);
    }
    sparkle(fb, (80 + offset / 7) as usize, 95);
    for i in 0..Balance::TARGETS.len() {
        let color = if i < game.reached { GOLD } else { TRACK };
        pill(fb, 62 + 12 * i, 115, 6, 3, color);
    }
    let hint = if !game.roll.ready(ms) {
        game.roll.calibration_hint()
    } else if offset < goal - Balance::RADIUS {
        "TILT RIGHT"
    } else if offset > goal + Balance::RADIUS {
        "TILT LEFT"
    } else {
        "HOLD STEADY"
    };
    text(fb, hint, 80, 125, 1, COLORS[2]);
}
