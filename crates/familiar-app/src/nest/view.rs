//! Render the watch controls, playdate and return animation in the pet viewport.

use super::{Find, Link, Page, REVIEW_MS, SEARCH_MS, Session, Visit};
use crate::{
    animation::{Pose, wave},
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, number, pill, sparkle, text},
    scene,
};
use familiar_render::Framebuffer;
use familiar_social::PlaydateOutcome;
use familiar_social::verification::Match;

pub(crate) fn draw(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session) {
    let nest = &session.nest;
    if nest.page != Page::Settings {
        activity(fb, scratch, session);
        return;
    }
    text(fb, "NEST", 80, 3, 1, GOLD);
    if let Some(minute) = nest.minute {
        let digits = |n: u16| [b'0' + (n / 10) as u8, b'0' + (n % 10) as u8];
        let (h, m) = (digits(minute / 60), digits(minute % 60));
        let label = [h[0], h[1], b' ', m[0], m[1]];
        text(
            fb,
            core::str::from_utf8(&label).expect("digits"),
            80,
            17,
            2,
            LABEL,
        );
        for y in [20, 26] {
            fb.set(80, y, GOLD);
            fb.set(80, y + 1, GOLD);
        }
    } else {
        text(fb, "CLOCK UNSET", 80, 20, 1, LABEL);
    }
    if let Some(supply) = nest.power.latest {
        let (label, color) = if supply.external {
            match supply.charging {
                Some(true) => ("CHARGING", COLORS[2]),
                Some(false) => ("IDLE", LABEL),
                None => ("EXT", COLORS[2]),
            }
        } else if nest.power.reserve() {
            ("LOW", COLORS[3])
        } else {
            ("PACK", COLORS[0])
        };
        text(fb, label, 51, 40, 1, color);
        if let Some(mv) = supply.battery_mv {
            number(fb, mv, 93, 40, 1, LABEL);
            text(fb, "MV", 119, 40, 1, LABEL);
        }
    } else {
        text(fb, "POWER UNKNOWN", 80, 40, 1, TRACK);
    }
    for (y, label, enabled) in [(60, "SOUND", nest.audio), (84, "PULSE", nest.haptics)] {
        pill(fb, 80, y, 106, 9, TRACK);
        text(fb, label, 55, y - 3, 1, LABEL);
        pill(fb, 108, y, 32, 7, if enabled { COLORS[2] } else { NIGHT });
        text(
            fb,
            if enabled { "ON" } else { "OFF" },
            108,
            y - 3,
            1,
            if enabled { NIGHT } else { LABEL },
        );
    }
    if !session.can_play() {
        let reason = if nest.power.reserve() {
            "POWER SAVE"
        } else {
            "SLEEPING"
        };
        text(fb, reason, 80, 106, 1, GOLD);
    } else {
        for (x, label, color) in [(47, "BLOW", COLORS[2]), (113, "NEARBY", GOLD)] {
            if x == 113 && !nest.links.available() {
                continue;
            }
            pill(fb, x, 109, 60, 10, color);
            text(fb, label, x, 106, 1, NIGHT);
        }
    }
    pill(fb, 80, 130, 112, 7, TRACK);
    text(fb, "ACTIVITIES", 80, 127, 1, COLORS[1]);
    pill(fb, 55, 149, 69, 8, COLORS[1]);
    text(fb, "REST NOW", 55, 146, 1, NIGHT);
    text(fb, "BACK", 118, 146, 1, LABEL);
}

fn activity(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session) {
    let now = session.now_ms;
    let bob = (3.0 * (1. + wave(now, 1200))) as usize;
    match session.nest.page {
        Page::Talk => crate::mind::menu(fb, session),
        Page::Beat => crate::tricks::draw(fb, session),
        Page::Invite | Page::Listening(_) => {
            text(fb, "FIREFLIES", 80, 13, 2, GOLD);
            for (x, y) in [(45, 49 + bob), (78, 45 - bob), (115, 48 + bob)] {
                sparkle(fb, x, y);
            }
            if session.listening() {
                text(fb, "BLOW NOW", 80, 84, 2, COLORS[2]);
            } else {
                text(fb, "ONE SHORT MIC CHECK", 80, 63, 1, LABEL);
                pill(fb, 80, 94, 98, 13, COLORS[2]);
                text(fb, "TAP TO LISTEN", 80, 91, 1, NIGHT);
            }
        }
        Page::Links => {
            let links = &session.nest.links;
            let playdates = links.enabled(Link::Playdate);
            let bluetooth = links.enabled(Link::Bluetooth);
            if !playdates && !bluetooth {
                scene::miniature::<64, false>(
                    fb,
                    scratch,
                    session,
                    Pose::sample(session),
                    (80, 61 - bob),
                    93.,
                );
                text(fb, "PLAY WITH A PHONE", 80, 94, 1, LABEL);
            }
            menu(
                fb,
                "NEARBY",
                [
                    if playdates { "ESP PLAYDATE" } else { "" },
                    if playdates { "ESP GIFT SWAP" } else { "" },
                    if bluetooth { "BLE GIFT SWAP" } else { "" },
                    if links.enabled(Link::Phone) {
                        "WI-FI CHEER"
                    } else {
                        ""
                    },
                ],
            );
        }
        Page::Activities => {
            let ambient = if session.nest.ambient {
                "AMBIENT ON"
            } else {
                "AMBIENT OFF"
            };
            let rows = if session.can_play() {
                ["WALK", "ROCK TO SLEEP", "BALANCE", ambient]
            } else {
                ["", "", "", ambient]
            };
            menu(fb, "TOGETHER", rows);
        }
        Page::Gift(link) => {
            menu(
                fb,
                if link == Link::Bluetooth {
                    "BLE GIFT"
                } else {
                    "ESP GIFT"
                },
                ["BLOOM", "BERRY", "FIREFLY", ""],
            );
            for (i, find) in [Find::Blossom, Find::Berry, Find::Firefly]
                .into_iter()
                .enumerate()
            {
                icon(fb, find, 35, 38 + 27 * i);
            }
            text(fb, "SEND A COPY", 80, 116, 1, LABEL);
        }
        Page::Hosting(start) => return phone(fb, scratch, session, now - start),
        Page::Searching(start, link, gift) => {
            let title = match (link, gift) {
                (Link::Bluetooth, _) => "BLE SWAP",
                (_, Some(_)) => "ESP SWAP",
                _ => "PLAYDATE",
            };
            text(fb, title, 80, 11, 2, GOLD);
            text(fb, "OPEN ON BOTH WATCHES", 80, 33, 1, LABEL);
            scene::miniature::<64, false>(
                fb,
                scratch,
                session,
                Pose::sample(session),
                (80, 77 - bob),
                93.,
            );
            for distance in [35, 45, 55] {
                let pulse = (now / 160 % 3) as usize;
                let ink = if pulse == (distance - 35) / 10 {
                    GOLD
                } else {
                    TRACK
                };
                for x in [80 - distance, 80 + distance] {
                    pill(fb, x, 73, 6, 3, ink);
                }
            }
            let left = SEARCH_MS.saturating_sub(now - start);
            pill(fb, 80, 116, 110, 3, TRACK);
            let width = (left * 110 / SEARCH_MS) as usize;
            if width >= 6 {
                pill(fb, 25 + width / 2, 116, width, 3, COLORS[2]);
            }
        }
        Page::Review(_, visit) | Page::Together(visit, _) => {
            let Visit {
                outcome,
                species,
                gift: keepsake,
                verification,
            } = visit;
            let reviewing = matches!(session.nest.page, Page::Review(..));
            let (title, distance) = match outcome {
                PlaydateOutcome::Sniff => ("HELLO", 27 + bob),
                PlaydateOutcome::Chase => ("CHASE", 29 + 2 * bob),
                PlaydateOutcome::Groom => ("GROOM", 25),
                PlaydateOutcome::Gift => ("A GIFT", 34),
            };
            text(
                fb,
                match keepsake {
                    Some(Find::Blossom) => "BLOOM",
                    Some(Find::Berry) => "BERRY",
                    Some(Find::Firefly) => "FIREFLY",
                    Some(Find::Moth) => "MOTH",
                    None => title,
                },
                80,
                if reviewing { 3 } else { 12 },
                2,
                GOLD,
            );
            if reviewing {
                let status = match verification {
                    Match::Development => "TEST BUILD",
                    Match::Identical => "SAME RELEASE",
                    Match::Compatible => "COMPATIBLE",
                };
                text(fb, status, 80, 24, 1, LABEL);
            }
            let mut visitor = Session::new(7);
            visitor.pet.species = species;
            visitor.now_ms = now + 350;
            let jump = if outcome == PlaydateOutcome::Chase {
                2 * bob
            } else {
                bob
            };
            let baseline = if reviewing { 76 } else { 83 };
            scene::miniature::<72, false>(
                fb,
                scratch,
                session,
                Pose::sample(session),
                (80 - distance, baseline - jump),
                106.,
            );
            scene::miniature::<72, true>(
                fb,
                scratch,
                &visitor,
                Pose::sample(&visitor),
                (80 + distance, 71 + jump),
                106.,
            );
            if let Some(gift) = keepsake {
                icon(fb, gift, 80, 41 + bob);
            } else {
                sparkle(fb, 80, 41 + bob);
            }
            if let Page::Review(start, _) = session.nest.page {
                pill(fb, 80, 118, 108, 11, COLORS[2]);
                text(fb, "ACCEPT", 80, 112, 2, NIGHT);
                let left = REVIEW_MS.saturating_sub(now - start);
                let width = (left * 96 / REVIEW_MS) as usize;
                if width >= 4 {
                    pill(fb, 32 + width / 2, 157, width, 2, GOLD);
                }
            } else if let Page::Together(_, earned) = session.nest.page
                && earned != 0
            {
                pill(fb, 80, 116, 76, 8, TRACK);
                text(
                    fb,
                    ["", "+1 STAR", "+2 STARS", "+3 STARS"][usize::from(earned)],
                    80,
                    113,
                    1,
                    GOLD,
                );
            }
        }
        Page::Notice(message) => {
            scene::miniature::<72, false>(
                fb,
                scratch,
                session,
                Pose::sample(session),
                (80, 60),
                105.,
            );
            text(fb, message, 80, 106, 1, LABEL);
        }
        Page::Settings => return,
    }
    text(fb, "BACK", 80, 142, 1, LABEL);
}

/// Draw the collectible inside the prompt's existing tap target.
pub(crate) fn prompt(fb: &mut Framebuffer<'_>, session: &Session) {
    let (name, color) = match session.nest.ready {
        Some(Find::Blossom) => ("BLOOM", COLORS[3]),
        Some(Find::Berry) => ("BERRY", COLORS[2]),
        Some(Find::Firefly) => ("FIREFLY", GOLD),
        Some(Find::Moth) => ("MOON MOTH", COLORS[1]),
        None => return,
    };
    pill(fb, 80, 153, 104, 7, color);
    text(fb, name, 69, 150, 1, NIGHT);
    let bonus = (familiar_core::Progress::MAX_STARS - session.pet.progress.stars).min(3);
    text(
        fb,
        ["", "+1", "+2", "+3"][usize::from(bonus)],
        108,
        150,
        1,
        NIGHT,
    );
    sparkle(fb, 128, 149 + (session.now_ms % 1000 / 500) as usize);
}

/// Float beside the face, then scatter small copies above the pet on collection.
pub(crate) fn show_find(fb: &mut Framebuffer<'_>, session: &Session) {
    let now = session.now_ms;
    if session.nest.moth && session.nest.ready.is_none() {
        let x = (23. + wave(now, 5400) * 10.) as usize;
        let y = (80. + wave(now, 3100) * 21.) as usize;
        moth(fb, x, y, now % 330 < 165);
    }
    if let Some(gift) = session.nest.links.keepsake {
        let y = (101. + wave(now, 2700) * 3.) as usize;
        icon(fb, gift, 145, y);
    }
    if let Some(find) = session.nest.ready {
        let y = (47. + wave(now, 1900) * 4.) as usize;
        icon(fb, find, 17, y);
        sparkle(fb, 10, y + 11);
    }
    if let Some((find, start)) = session.nest.celebration {
        let age = now.saturating_sub(start);
        if age < 1400 {
            let t = age as f32 / 1400.;
            for n in 0..5 {
                let x = 28. + n as f32 * 24. + wave(age + n * 300, 1300) * 6.;
                let y = 12. + (1. - t) * (1. - t) * 92. + wave(age + n * 500, 2100) * 5.;
                if t < 0.82 {
                    icon(fb, find, x as usize, y as usize);
                } else {
                    sparkle(fb, x as usize, y as usize);
                }
            }
        }
    }
}

fn icon(fb: &mut Framebuffer<'_>, find: Find, x: usize, y: usize) {
    match find {
        Find::Blossom => {
            for (cx, cy) in [(x - 4, y), (x + 4, y), (x, y - 4), (x, y + 4)] {
                pill(fb, cx, cy, 6, 3, COLORS[3]);
            }
            pill(fb, x, y, 6, 3, GOLD);
        }
        Find::Berry => {
            pill(fb, x + 2, y - 4, 8, 2, COLORS[2]);
            pill(fb, x, y + 2, 10, 5, COLORS[3]);
            pill(fb, x - 2, y, 2, 1, LABEL);
        }
        Find::Moth => moth(fb, x, y, true),
        Find::Firefly => {
            for cx in [x - 3, x + 3] {
                pill(fb, cx, y - 3, 6, 2, COLORS[2]);
            }
            sparkle(fb, x, y + 1);
        }
    }
}

fn moth(fb: &mut Framebuffer<'_>, x: usize, y: usize, spread: bool) {
    let wing = if spread { 5 } else { 2 };
    for cx in [x - wing, x + wing] {
        pill(fb, cx, y - 2, wing + 4, 3, COLORS[1]);
        pill(fb, cx, y + 3, 4, 2, COLORS[2]);
        fb.set(cx, y - 2, LABEL);
    }
    for i in 0..6 {
        fb.set(x, y - 3 + i, GOLD);
    }
}

fn menu(fb: &mut Framebuffer<'_>, title: &str, labels: [&str; 4]) {
    text(fb, title, 80, 4, 2, GOLD);
    for (i, label) in labels.into_iter().enumerate() {
        if !label.is_empty() {
            let y = 38 + 27 * i;
            pill(fb, 80, y, 120, 10, TRACK);
            text(
                fb,
                label,
                80,
                y - 3,
                1,
                if i % 2 == 0 { COLORS[2] } else { LABEL },
            );
        }
    }
}

fn phone(fb: &mut Framebuffer<'_>, scratch: &mut [u16], session: &Session, age: u64) {
    let links = &session.nest.links;
    if let Some(at) = links.cheered
        && session.now_ms - at < 2200
    {
        let t = session.now_ms - at;
        text(fb, "CHEER", 80, 7, 2, GOLD);
        scene::miniature::<94, false>(fb, scratch, session, Pose::sample(session), (80, 79), 136.);
        for x in [24, 39, 121, 136] {
            sparkle(fb, x, 108 - ((t / 18 + x as u64) % 76) as usize);
        }
        text(fb, "BACK", 80, 142, 1, LABEL);
        return;
    }
    if let Some(join) = &links.phone {
        join.draw(fb, age);
    } else {
        text(fb, "STARTING", 80, 64, 1, LABEL);
        text(fb, "BACK", 80, 142, 1, LABEL);
    }
}
