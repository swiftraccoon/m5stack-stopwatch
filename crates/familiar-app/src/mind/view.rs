//! Three true stories, a greeting and the player's learned rhythm.

use super::{Context, Session};
use crate::hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, heart, number, pill, text};
use familiar_render::Framebuffer;

fn name(context: Context) -> &'static str {
    match context {
        Context::Hello => "HELLO",
        Context::Cuddle => "CUDDLE",
        Context::Walk => "WALK",
        Context::Rock => "ROCK",
        Context::Balance => "BALANCE",
        Context::Stars => "STARS",
        Context::Hop => "HOP",
        Context::Berry => "BERRY",
        Context::Bloom => "BLOOM",
        Context::Firefly => "FIREFLY",
        Context::Moth => "MOON MOTH",
        Context::Friend => "FRIEND",
        Context::Snack => "SNACK",
        Context::Wash => "BATH",
        Context::Sleep => "NAP",
    }
}

pub(crate) fn menu(fb: &mut Framebuffer<'_>, session: &Session) {
    text(fb, "TALK", 80, 2, 2, GOLD);
    pill(fb, 80, 31, 118, 10, COLORS[2]);
    text(fb, "SAY HI", 80, 28, 1, NIGHT);
    let favorite = session.favorite_activity();
    for i in 0..3 {
        let y = 59 + 22 * i;
        if let Some((event, age)) = session.memory(i) {
            pill(fb, 80, y, 120, 9, TRACK);
            if favorite == Some(event) {
                heart(fb, 26, y - 3, COLORS[3]);
            }
            text(fb, name(event), 64, y - 3, 1, LABEL);
            let ticks = session.pet.age_ticks.saturating_sub(u32::from(age));
            if age == u16::MAX {
                text(fb, "PAST", 115, y - 3, 1, GOLD);
            } else if ticks == 0 {
                text(fb, "NOW", 115, y - 3, 1, GOLD);
            } else {
                let (n, unit) = if ticks < 6 {
                    (ticks * 10, "M")
                } else if ticks < 144 {
                    (ticks / 6, "H")
                } else {
                    (ticks / 144, "D")
                };
                number(fb, n.min(999) as u16, 110, y - 3, 1, GOLD);
                text(fb, unit, 125, y - 3, 1, GOLD);
            }
        } else if i == 0 {
            text(fb, "MAKE A MEMORY", 80, 64, 1, LABEL);
            text(fb, "TRY A CUDDLE", 80, 82, 1, COLORS[3]);
            break;
        }
    }
    pill(fb, 48, 126, 60, 9, TRACK);
    text(
        fb,
        if session.feedback_enabled().0 {
            "SOUND ON"
        } else {
            "SOUND OFF"
        },
        48,
        123,
        1,
        LABEL,
    );
    pill(fb, 113, 126, 58, 9, GOLD);
    text(fb, "CLAPS", 113, 123, 1, NIGHT);
}

pub(crate) fn bubble(fb: &mut Framebuffer<'_>, session: &Session) {
    let Some(reply) = session.reply() else { return };
    let line = reply.thought.text();
    let (top, bottom) = if line.len() <= 18 {
        (line, "")
    } else {
        let split = line[..=18].rfind(' ').expect("model wraps on words");
        (&line[..split], &line[split + 1..])
    };
    let color = if reply.recall { GOLD } else { LABEL };
    let width = (top.len().max(bottom.len()) * 6 + 14).max(38);
    let r = if bottom.is_empty() { 8 } else { 12 };
    pill(fb, 80, 2 + r, width, r, color);
    for i in 0..6 {
        for x in 75 + i..86 - i {
            fb.set(x, 2 + 2 * r + i, color);
        }
    }
    text(fb, top, 80, if bottom.is_empty() { 7 } else { 5 }, 1, NIGHT);
    if !bottom.is_empty() {
        text(fb, bottom, 80, 16, 1, NIGHT);
    }
}
