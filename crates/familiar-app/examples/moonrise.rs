//! Compare the same pose by day and night. Pass `motion` for the firefly visit.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    for (minute, file) in [(12 * 60, "day.png"), (23 * 60, "moonrise.png")] {
        session.observe_watch(None, Some(minute));
        common::render(&mut screen, &session, &mut pixels);
        let mut writer = common::encoder(file)?.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        println!("target/preview/{file}");
    }
    match std::env::args().nth(1).as_deref() {
        Some("motion") => {}
        None => return Ok(()),
        _ => return Err("usage: moonrise [motion]".into()),
    }

    // Open the watch controls and invite the swarm with a simulated puff.
    let mut now = 0;
    for point in [(116, 205), (116, 184), (82, 145), (116, 130)] {
        now += 60;
        session.update(now, false, false, Some(point));
        now += 60;
        session.update(now, false, false, None);
    }
    assert!(session.listening());
    session.hear(10);
    assert_eq!(session.fireflies(), Some(0));
    let mut encoder = common::encoder("moonrise.apng")?;
    encoder.set_animated(301, 0)?;
    encoder.set_frame_delay(1, 30)?;
    let mut writer = encoder.write_header()?;
    for frame in 0..=300 {
        session.update(now + frame * 1000 / 30, false, false, None);
        common::render(&mut screen, &session, &mut pixels);
        writer.write_image_data(&pixels)?;
        if frame == 81 {
            let mut still = common::encoder("swarm.png")?.write_header()?;
            still.write_image_data(&pixels)?;
            still.finish()?;
            println!("target/preview/swarm.png");
        }
    }
    assert_eq!(session.fireflies(), None);
    writer.finish()?;
    println!("target/preview/moonrise.apng");
    Ok(())
}
