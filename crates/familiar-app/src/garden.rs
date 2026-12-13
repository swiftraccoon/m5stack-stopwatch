//! Home visitors, friend cards and the clearing where the fox plays Find Me.

use crate::{
    Session,
    animation::{Pose, wave},
    arcade::Spans,
    critters,
    friends::{FRIENDS, MINT, Page},
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, heart, number, pill, sparkle, text},
    landscape,
    scene::miniature,
    seek::{Phase, Seek},
};
use familiar_render::{Framebuffer, Rgb565};

mod meadow;
pub(super) use meadow::draw as meadow;

pub(super) struct Flight {
    pub x: f32,
    pub y: f32,
    left: bool,
    pub interest: f32,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Alternate perches, lifting over the fox's head. The fox perks up a
// little before takeoff and continues to watch through the landing.
pub(super) fn flight(ms: u64) -> Flight {
    let t = (ms % 6300) as f32;
    let left = ms % 12600 >= 6300;
    let fraction = ease((t - 3010.) / 1930.);
    let arc = 4. * fraction * (1. - fraction);
    let x = 31. + 98. * fraction + 2. * wave(ms, 1575);
    Flight {
        x: if left { 160. - x } else { x },
        y: 21. - 8. * arc + (5. - 3. * arc) * wave(ms, 1050),
        left: left != (t >= 5000.),
        interest: ease((t - 2450.) / 790.) * ease((5740. - t) / 970.),
    }
}

pub(super) fn touching_visitor(session: &Session) -> bool {
    let Some((x, y)) = session.touch else {
        return false;
    };
    if session.pet.asleep || y > 78 {
        return false;
    }
    let f = flight(session.now_ms);
    x.abs_diff(36 + f.x as u16) <= 13 && y.abs_diff(36 + f.y as u16) <= 13
}

pub(super) fn visitor(fb: &mut Framebuffer<'_>, session: &Session) {
    let f = flight(session.now_ms);
    let x = f.x as usize;
    let y = f.y as usize;
    if session.play.visit.arriving(session.now_ms) || session.motion.cuddle_ms() > 240 {
        let t = session.now_ms as usize % 900;
        if t < 730 {
            heart(fb, x - 4, y + 20 - t / 90, COLORS[3]);
        }
    }
    let guest = session.play.visit.guest(&session.pet);
    critters::draw(fb, guest, (x, y), session.now_ms, 1, f.left);
}

// Each visitor adds a bloom around the little patch beneath the paws.
pub(super) fn flowers(fb: &mut Framebuffer<'_>, session: &Session) {
    for friend in FRIENDS {
        if !friend.unlocked(&session.pet) {
            continue;
        }
        let (x, y, ink) = friend.flower;
        for j in y + 2..=139 {
            fb.set(x, j, Rgb565(0x234c));
        }
        for dy in 0..3 {
            for dx in 0..=dy.min(1) + 1 {
                fb.set(x - 2 - dx, y + 4 + dy, Rgb565(0x34b1));
                fb.set(x + 1 + dx, y + 5 + dy, Rgb565(0x25b1));
            }
        }
        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                let r2 = dx * dx + dy * dy;
                if r2 <= 10 && r2 != 8 {
                    fb.set(
                        (x as i32 + dx) as usize,
                        (y as i32 + dy) as usize,
                        if r2 <= 1 { COLORS[0] } else { ink },
                    );
                }
            }
        }
    }
}

pub(super) fn draw(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    page: &Page,
    warning: bool,
) -> Spans {
    landscape::garden(fb);
    let ms = session.now_ms - session.play.since;
    let mut spans = Spans::FULL;
    match page {
        Page::Album(id) => album(fb, session, *id, ms),
        Page::Search {
            friend,
            game,
            cursor,
        } => spans = search(fb, scratch, session, game, *friend, *cursor),
        &Page::Result {
            friend,
            score,
            stars,
            look,
        } => result(fb, friend, score, stars, look, ms),
    }
    pill(fb, 59, 33, 22, 11, NIGHT);
    text(fb, "X", 59, 30, 1, LABEL);
    if warning {
        pill(fb, 116, 215, 66, 6, NIGHT);
        text(fb, "NOT SAVED", 116, 212, 1, COLORS[3]);
    }
    spans
}

fn album(fb: &mut Framebuffer<'_>, session: &Session, id: usize, ms: u64) {
    let selected = &FRIENDS[id];
    let open = selected.unlocked(&session.pet);
    pill(fb, 116, 26, 88, 13, NIGHT);
    text(fb, "FRIENDS", 116, 19, 2, LABEL);
    pill(fb, 116, 50, 76, 7, TRACK);
    let gaps = FRIENDS.len() - 1;
    let spacing = 12.min(60 / gaps.max(1));
    for (i, card) in FRIENDS.iter().enumerate() {
        let x = 116 - spacing * gaps / 2 + spacing * i;
        if id == i {
            sparkle(fb, x, 50);
        } else {
            pill(
                fb,
                x,
                50,
                4,
                2,
                if card.unlocked(&session.pet) {
                    MINT
                } else {
                    Rgb565(0x72b0)
                },
            );
        }
    }
    for (x, left) in [(27, true), (205, false)] {
        pill(fb, x, 107, 26, 13, NIGHT);
        for i in 0..7 {
            let k = if left { x - 4 + i } else { x + 2 - i };
            for j in 0..3 {
                fb.set(k + j, 107 - i, LABEL);
                fb.set(k + j, 107 + i, LABEL);
            }
        }
    }
    pill(fb, 116, 95, 72, 36, TRACK);
    pill(fb, 116, 95, 68, 34, NIGHT);
    let y = (94. + 3. * wave(ms, 1450)) as usize;
    critters::draw(fb, id, (116, y), ms, 3, false);
    pill(fb, 116, 141, 105, 17, NIGHT);
    text(
        fb,
        selected.name,
        116,
        128,
        2,
        if open { GOLD } else { LABEL },
    );
    text(fb, selected.species, 116, 146, 1, COLORS[1]);
    if open {
        pill(fb, 116, 179, 108, 14, MINT);
        text(fb, "B  FIND ME", 116, 176, 1, NIGHT);
        text(fb, "TAP TO VISIT", 116, 202, 1, LABEL);
    } else {
        pill(fb, 116, 179, 123, 14, NIGHT);
        text(fb, selected.hint, 116, 176, 1, GOLD);
        text(fb, "LOCKED", 116, 202, 1, LABEL);
    }
}

fn search(
    fb: &mut Framebuffer<'_>,
    scratch: &mut [u16],
    session: &Session,
    game: &Seek,
    friend: usize,
    cursor: u8,
) -> Spans {
    let ms = game.phase_ms();
    let phase = game.phase();
    let centers = game.centers();
    let target = game.target();
    let x = centers[usize::from(target)].0;
    let hit = game.guess() == Some(target);
    let (caption, color) = match phase {
        Phase::Hide => ("WATCH", GOLD),
        Phase::Shuffle => ("FOLLOW", LABEL),
        Phase::Choose => ("FIND ME", MINT),
        Phase::Reveal if hit => ("FOUND", GOLD),
        Phase::Reveal if game.guess().is_none() => ("TIME UP", COLORS[3]),
        Phase::Reveal => ("HERE", LABEL),
        Phase::Done => unreachable!("completed searches show the result page"),
    };
    pill(fb, 116, 26, 96, 14, NIGHT);
    text(fb, caption, 116, 19, 2, color);
    pill(fb, 116, 49, 86, 7, TRACK);
    text(fb, "ROUND", 94, 46, 1, LABEL);
    number(fb, game.round().into(), 116, 46, 1, LABEL);
    for i in 0..3 {
        heart(
            fb,
            126 + 9 * i,
            46,
            if i < usize::from(game.score()) {
                COLORS[3]
            } else {
                Rgb565(0x72b0)
            },
        );
    }
    let mut pose = Pose::sample(session);
    let reveal = phase == Phase::Reveal;
    let pop = if reveal { ease(ms as f32 / 340.) } else { 0. };
    // Follow the flight, then relax before the first swap. A glance
    // during the shuffle would give the hiding place away.
    let approach = ease(ms as f32 / 490.);
    let relax = ease(game.remaining_ms() as f32 / 340.);
    let attention = match phase {
        Phase::Hide => approach * relax,
        Phase::Reveal => pop * relax,
        _ => 0.,
    };
    let toward = ((x as f32 - 116.) * attention) as i32;
    let leap = if reveal && hit {
        4. * pop * (1. - pop)
    } else {
        0.
    };
    pose.chase(toward, leap, 0.);
    miniature::<64, false>(
        fb,
        scratch,
        session,
        pose,
        (116, 79 - (leap * 4.) as usize),
        88.,
    );
    // Scan only the changing bands. The previous spans erase the old
    // cap positions even when a whole exchange goes unrendered.
    let mut spans = Spans::EMPTY;
    spans.include(68, 12, 97, 45);
    spans.include(84, 43, 64, 69);
    // The save warning can appear or clear at any time.
    spans.include(72, 209, 89, 13);
    if phase != Phase::Shuffle {
        spans.include(52, 176, 129, 34);
    }
    if matches!(phase, Phase::Hide | Phase::Reveal) {
        spans.include(32, 95, 169, 60);
    }
    if phase == Phase::Hide {
        let drop = ease((ms as f32 - 1040.) / 470.);
        let dx = x as f32 - 116.;
        let cx = (116. + dx * approach) as usize;
        let arc = 4. * approach * (1. - approach);
        let y = (108. + 3. * wave(ms, 660) + 27. * drop - 7. * arc) as usize;
        if drop < 1. {
            critters::draw(fb, friend, (cx, y), ms, 1, x > 116);
        }
    }
    if reveal {
        let cy = (135. - 28. * pop + wave(ms, 660)) as usize;
        critters::draw(fb, friend, (x, cy), ms, 1, x > 116);
        if hit && ms > 300 {
            for dx in [x - 18, x + 12] {
                heart(fb, dx, cy - 4, COLORS[3]);
            }
        }
    }
    for (i, (cx, cy)) in centers.into_iter().enumerate() {
        let i = i as u8;
        let mut base = cy;
        if phase == Phase::Choose && cursor == i {
            pill(fb, cx, 164, 52, 4, GOLD);
        }
        if reveal && target == i {
            base += (6. * pop) as usize;
        }
        if reveal && !hit && game.guess() == Some(i) {
            pill(fb, cx, 109, 20, 10, NIGHT);
            text(fb, "X", cx, 102, 2, COLORS[3]);
        }
        critters::mushroom(fb, (cx, base));
        spans.include(cx as i32 - 26, base as i32 - 22, 53, 48);
    }
    if phase == Phase::Choose {
        pill(fb, 116, 189, 126, 12, NIGHT);
        text(fb, "TAP A MUSHROOM", 116, 186, 1, MINT);
        pill(fb, 116, 207, 76, 2, TRACK);
        text(fb, "A MOVE  B PICK", 116, 212, 1, LABEL);
        let width = (game.remaining_ms() * 76 / 7000) as usize;
        for y in 206..=208 {
            fb.row_mut(y)[78..78 + width].fill(GOLD.0);
        }
    } else if phase != Phase::Shuffle {
        pill(fb, 116, 190, 126, 12, NIGHT);
        let msg = if !reveal {
            "WHERE WILL I HIDE"
        } else if hit {
            "YOU FOUND ME"
        } else {
            "OVER HERE"
        };
        text(fb, msg, 116, 187, 1, LABEL);
    }
    spans
}

fn result(
    fb: &mut Framebuffer<'_>,
    friend: usize,
    score: u8,
    stars: u16,
    look: Option<u8>,
    ms: u64,
) {
    pill(fb, 116, 26, 88, 13, NIGHT);
    text(fb, "FIND ME", 116, 19, 2, LABEL);
    pill(fb, 116, 101, 161, 54, NIGHT);
    text(
        fb,
        match score {
            0 => "TRY AGAIN",
            3 => "PERFECT",
            _ => "NICE WORK",
        },
        116,
        58,
        2,
        GOLD,
    );
    critters::draw(
        fb,
        friend,
        (83, (110. + 4. * wave(ms, 1350)) as usize),
        ms,
        2,
        false,
    );
    text(fb, "FOUND", 143, 87, 1, LABEL);
    number(fb, u16::from(score), 123, 101, 2, MINT);
    text(fb, "OF 3", 146, 104, 1, LABEL);
    text(fb, "+", 123, 126, 1, GOLD);
    number(fb, stars, 137, 126, 1, GOLD);
    sparkle(fb, 151, 129);
    if score == 3 {
        // Two staggered fountain arcs frame a perfect score.
        for delay in [0, 230, 460] {
            let age = ms.saturating_sub(delay) % 1850;
            if !(1..860).contains(&age) {
                continue;
            }
            let t = age as f32 / 860.;
            let dx = (55. + 28. * t) as usize;
            let y = (122. - 201. * t + 224. * t * t) as usize;
            for x in [116 - dx, 116 + dx] {
                if delay == 230 {
                    heart(fb, x - 4, y - 3, COLORS[3]);
                } else {
                    sparkle(fb, x, y);
                }
            }
        }
    }
    for (x, label) in [(78, "A ALBUM"), (154, "B AGAIN")] {
        pill(fb, x, 177, 68, 13, NIGHT);
        text(fb, label, x, 174, 1, if x < 116 { LABEL } else { MINT });
    }
    if let Some(id) = look {
        text(fb, "NEW LOOK", 116, 196, 1, GOLD);
        text(
            fb,
            crate::wardrobe::NAMES[usize::from(id)],
            116,
            207,
            1,
            LABEL,
        );
    }
}
