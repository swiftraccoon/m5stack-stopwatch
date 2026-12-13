//! Preview the local clock routines and first pet birthday. Pass `motion`
//! to render the first candle and confetti as a 30 fps APNG.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

const DAY: u64 = 24 * 60 * 60_000;

fn birthday() -> Session {
    let mut session = Session::new(7);
    // Three long naps with food, cuddles and a wash in between.
    for end in [DAY / 3, 2 * DAY / 3, DAY] {
        let start = end - DAY / 3;
        session.update(start, false, true, None);
        session.update(start + 700, false, false, None);
        let mut tap = |now, point| {
            session.update(now, false, false, Some(point));
            session.update(now + 100, false, false, None);
        };
        tap(end - 5000, (39, 66));
        tap(end - 4650, (39, 66));
        tap(end - 4300, (39, 166));
        for i in 0..5 {
            tap(end - 3950 + 350 * i, (116, 116));
        }
    }
    session.update(DAY, false, false, None);
    assert!(session.pet().alive && !session.pet().asleep);
    assert!(!session.playing() && !session.results());
    session
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    let mut birthday = birthday();
    if std::env::args().nth(1).as_deref() == Some("motion") {
        let mut encoder = common::encoder("birthday.apng")?;
        encoder.set_animated(135, 0)?;
        encoder.set_frame_delay(1, 30)?;
        let mut writer = encoder.write_header()?;
        for frame in 0..135 {
            let ms = frame * 1000 / 30;
            let touch = (1000..1100).contains(&ms).then_some((116, 189));
            birthday.update(DAY + ms, false, false, touch);
            common::render(&mut screen, &birthday, &mut pixels);
            writer.write_image_data(&pixels)?;
        }
        writer.finish()?;
        println!("target/preview/birthday.apng");
        return Ok(());
    }
    let mut capture = |name: &str, session: &Session| -> Result<(), Box<dyn std::error::Error>> {
        common::render(&mut screen, session, &mut pixels);
        let path = format!("calendar-{name}.png");
        let mut writer = common::encoder(&path)?.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        println!("target/preview/{path}");
        Ok(())
    };
    capture("birthday", &birthday)?;
    for (month, hour, title) in [
        (3, 8, "morning"),
        (4, 12, "petals"),
        (7, 12, "bubbles"),
        (9, 12, "leaves"),
        (12, 12, "snow"),
        (11, 19, "lanterns"),
        (1, 21, "bedtime"),
    ] {
        let mut session = Session::new(8);
        session.observe_watch(None, Some(hour * 60));
        session.set_calendar(Some((26, month, 15)));
        session.update(0, false, false, None);
        capture(title, &session)?;
        session.update(200, false, false, Some((116, 189)));
        session.update(280, false, false, None);
        session.update(1540, false, false, None);
        assert_eq!(session.companion_active(), hour == 21);
        capture(&format!("{title}-tap"), &session)?;
    }
    Ok(())
}
