//! Play through the same touch targets as a watch owner. Pass `motion`
//! to record the round and first wardrobe visit as a looping APNG.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut session = Session::new(7);
    let mut rgba = Vec::new();
    const FRAMES: u32 = 750;
    let mut movie = if std::env::args().nth(1).as_deref() == Some("motion") {
        let mut encoder = common::encoder("starcatch.apng")?;
        encoder.set_animated(FRAMES, 0)?;
        encoder.set_frame_delay(1, 30)?;
        Some(encoder.write_header()?)
    } else {
        None
    };
    for frame in 0..FRAMES {
        let ms = u64::from(frame) * 1000 / 30;
        let touch = match ms {
            180..360 => Some((116, 116)),       // First wish
            22_200..22_400 => Some((116, 128)), // Try the prize
            23_500..23_800 => Some((116, 116)), // Wear it
            _ => session
                .next_lane()
                .map(|lane| (56 + 60 * u16::from(lane), 145)),
        };
        session.update(ms, false, (860..1000).contains(&ms), touch);
        let name = match ms {
            1800 => Some("first-star"),
            6100 => Some("thorns"),
            11_200 => Some("starcatch"),
            16_000 => Some("comet"),
            21_300 => Some("results"),
            22_900 => Some("wardrobe"),
            24_200 => Some("unlock"),
            _ => None,
        };
        if name.is_some() || movie.is_some() {
            common::render(&mut screen, &session, &mut rgba);
        }
        if let Some(name) = name {
            let mut writer = common::encoder(&format!("{name}.png"))?.write_header()?;
            writer.write_image_data(&rgba)?;
            writer.finish()?;
            println!("target/preview/{name}.png");
        }
        if let Some(writer) = &mut movie {
            writer.write_image_data(&rgba)?;
        }
    }
    if let Some(writer) = movie {
        writer.finish()?;
    }
    assert_eq!(session.pet().progress.best, 124);
    assert_eq!(session.pet().progress.outfit, 2);
    Ok(())
}
