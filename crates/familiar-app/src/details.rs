//! A short, read-only view within the same clipped viewport as the pet.

use familiar_core::{TICK_MINUTES, Temperament};
use familiar_render::{Framebuffer, Rgb565};

use crate::{
    Session,
    hud::{COLORS, LABEL, TRACK, text},
};

const HEALTH: Rgb565 = Rgb565::from_rgb(144, 237, 154);

pub(super) fn draw(fb: &mut Framebuffer<'_>, session: &Session) {
    crate::hud::pill(fb, 51, 151, 60, 8, TRACK);
    text(fb, "WATCH", 51, 148, 1, COLORS[2]);
    if !session.pet.asleep {
        crate::hud::pill(fb, 113, 151, 54, 8, COLORS[1]);
        text(fb, "TALK", 113, 148, 1, crate::hud::NIGHT);
    }
    let pet = session.pet();
    let name = match pet.temperament {
        Temperament::Shy => "SHY",
        Temperament::Affectionate => "AFFECTIONATE",
        Temperament::Playful => "PLAYFUL",
    };
    text(fb, name, 80, 12, 1, COLORS[1]);
    let minutes =
        u64::from(pet.age_ticks) * u64::from(TICK_MINUTES) + u64::from(session.tick_ms / 60_000);
    let age = age_label(minutes);
    let age = core::str::from_utf8(&age)
        .expect("ASCII age")
        .trim_ascii_start();
    let scale = if age.len() <= 8 { 2 } else { 1 };
    text(fb, "AGE", 77 - age.len() * 3 * scale, 32, 1, LABEL);
    text(fb, age, 93, if scale == 2 { 28 } else { 32 }, scale, LABEL);
    let n = pet.needs;
    for (index, (label, value, color)) in [
        ("FOOD", n.fullness, COLORS[0]),
        ("ENERGY", n.energy, COLORS[1]),
        ("CLEAN", n.hygiene, COLORS[2]),
        ("JOY", n.joy, COLORS[3]),
        ("HEALTH", pet.health, HEALTH),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 57 + index * 19;
        text(fb, label, 22 + 3 * label.len(), y, 1, color);
        let digits = digits(u64::from(value));
        let number = core::str::from_utf8(&digits)
            .expect("ASCII number")
            .trim_ascii_start();
        text(fb, number, 140 - 3 * number.len(), y, 1, LABEL);
        for dx in 0..50 {
            let inset = usize::from(dx == 0 || dx == 49);
            let fill = if dx * 2 < usize::from(value) {
                color
            } else {
                TRACK
            };
            for dy in 1 + inset..6 - inset {
                fb.set(65 + dx, y + dy, fill);
            }
        }
    }
}

// Ten columns accommodate every representable age, including u32::MAX ticks.
fn digits(mut n: u64) -> [u8; 10] {
    let mut buffer = [b' '; 10];
    for slot in buffer.iter_mut().rev() {
        *slot = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buffer
}

fn age_label(minutes: u64) -> [u8; 10] {
    let hours = minutes / 60;
    let days = hours / 24;
    let (major, unit, minor, small_unit) = if days == 0 {
        (hours, b'H', minutes % 60, b'M')
    } else {
        (days, b'D', hours % 24, b'H')
    };
    let mut label = [b' '; 10];
    if days >= 100_000 {
        label[..9].copy_from_slice(&digits(days)[1..]);
        label[9] = b'D';
    } else {
        label[..5].copy_from_slice(&digits(major)[5..]);
        label[5] = unit;
        label[7] = b'0' + (minor / 10) as u8;
        label[8] = b'0' + (minor % 10) as u8;
        label[9] = small_unit;
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_uses_hours_and_minutes_then_days_and_hours() {
        for (minutes, expected) in [
            (0, "0H 00M"),
            (1439, "23H 59M"),
            (1440, "1D 00H"),
            (2 * 1440 + 9 * 60, "2D 09H"),
            (u64::from(u32::MAX) * 10, "29826161D"),
        ] {
            assert_eq!(
                core::str::from_utf8(&age_label(minutes)).unwrap().trim(),
                expected
            );
        }
    }

    fn open(session: &mut Session, now: u64) {
        assert_eq!(session.update(now, false, false, Some((120, 205))), None);
        assert_eq!(session.update(now + 50, false, false, None), None);
        assert!(session.showing_details());
    }

    #[test]
    fn inspecting_a_sleeping_fox_is_read_only_even_during_timeout() {
        let mut session = Session::new(7);
        session.update(0, false, true, None);
        session.update(610, false, false, None);
        let before = session.pet;
        assert!(before.asleep);
        open(&mut session, 1000);
        session.update(7049, false, false, None);
        assert!(session.showing_details());
        session.update(7050, false, false, None);
        assert!(!session.showing_details());
        open(&mut session, 8000);
        session.update(14049, false, false, Some((116, 116)));
        assert!(!session.showing_details());
        assert_eq!(session.update(14100, false, false, None), None);
        assert_eq!(session.pet, before);
    }

    #[test]
    fn drag_off_and_cancellation_do_not_open_the_view_and_buttons_still_work() {
        let mut session = Session::new(8);
        let score = Some((92, 205));
        session.update(0, false, false, score);
        session.update(50, false, false, Some((116, 116)));
        assert_eq!(session.update(100, false, false, None), None);
        assert!(!session.showing_details());
        session.update(200, false, false, score);
        session.cancel_touch();
        session.update(250, false, false, None);
        assert!(!session.showing_details());
        open(&mut session, 300);
        session.update(400, false, true, None);
        assert!(!session.showing_details());
        assert_eq!(session.update(450, false, false, None), None);
        assert!(session.playing());
    }
}
