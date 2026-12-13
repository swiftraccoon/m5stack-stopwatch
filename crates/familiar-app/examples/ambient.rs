//! Enable the dim watch face from WATCH → ACTIVITIES, then let the pet rest.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    for (i, point) in [
        (116, 205),
        (116, 185),
        (116, 166),
        (116, 155),
        (116, 180),
        (152, 185),
    ]
    .into_iter()
    .enumerate()
    {
        let ms = 100 + 200 * i as u64;
        session.update(ms, false, false, Some(point));
        session.update(ms + 80, false, false, None);
    }
    for (ms, minute, file) in [
        (31_200, None, "ambient-unset.png"),
        (45_000, Some(21 * 60 + 7), "ambient.png"),
    ] {
        session.observe_watch(None, minute);
        session.update(ms, false, false, None);
        assert!(session.ambient());
        common::render(&mut screen, &session, &mut pixels);
        let mut writer = common::encoder(file)?.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        println!("target/preview/{file}");
    }
    Ok(())
}
