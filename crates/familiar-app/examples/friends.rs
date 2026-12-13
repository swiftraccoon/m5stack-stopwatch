//! Render a visitor, browse the album, play Find Me, and meet a butterfly.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

const FPS: u32 = 30;
const FRAMES: u32 = 36 * FPS;

// Walk the real album controls so contributors can inspect every card
// without earning its milestone first.
fn album() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    session.update(0, false, false, Some((116, 213)));
    session.update(50, false, false, None);
    for index in 0..=u8::MAX {
        assert_eq!(session.friend_card(), Some(index));
        common::render(&mut screen, &session, &mut rgba);
        let filename = format!("friend-{index}.png");
        let mut writer = common::encoder(&filename)?.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        println!("target/preview/{filename}");

        let ms = 100 + 150 * u64::from(index);
        session.update(ms, false, false, Some((205, 107)));
        session.update(ms + 50, false, false, None);
        if session.friend_card() == Some(0) {
            return Ok(());
        }
    }
    Err("album did not return to Honey".into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut movie = match (args.next().as_deref(), args.next()) {
        (None, None) => None,
        (Some("album"), None) => return album(),
        (Some("motion"), None) => {
            let mut encoder = common::encoder("friends.apng")?;
            encoder.set_animated(FRAMES, 0)?;
            encoder.set_frame_delay(1, FPS as u16)?;
            Some(encoder.write_header()?)
        }
        _ => return Err("usage: friends [album|motion]".into()),
    };
    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    let mut choosing = None;
    for frame in 0..FRAMES {
        let ms = u64::from(frame) * 1000 / u64::from(FPS);
        let touch = match ms {
            4900..5100 => Some((116, 213)),
            // Step backward to Nova, then forward to Honey. The album wraps.
            5800..6200 if ms.is_multiple_of(100) && session.friend_card() != Some(5) => {
                Some((28, 108))
            }
            7200..7600 if ms.is_multiple_of(100) && session.friend_card() != Some(0) => {
                Some((205, 108))
            }
            31_000..31_200 => Some((59, 33)),
            31_900..32_300 | 33_400..33_800 => Some((116, 116)),
            _ => {
                if let Some(slot) = session.hideout() {
                    let since = choosing.get_or_insert(ms);
                    (ms - *since >= 1050).then_some((54 + 62 * u16::from(slot), 143))
                } else {
                    choosing = None;
                    None
                }
            }
        };
        session.update(ms, false, (8500..8700).contains(&ms), touch);
        match ms {
            5300 => assert_eq!(session.friend_card(), Some(0)),
            6200 => assert_eq!(session.friend_card(), Some(5)),
            9500 => assert!(session.seeking()),
            30_000 => assert_eq!(session.found(), Some(3)),
            _ => {}
        }
        let still = match ms {
            1200 => Some("garden-visitor"),
            4000 => Some("flight"),
            5400 => Some("friends"),
            6500 => Some("dragon"),
            9200 => Some("find-me"),
            10_600 => Some("shuffle"),
            12_700 => Some("choice"),
            14_100 => Some("found"),
            30_000 => Some("perfect"),
            35_400 => Some("poppy"),
            _ => None,
        };
        if still.is_some() || movie.is_some() {
            common::render(&mut screen, &session, &mut rgba);
        } else {
            screen.render(&session).count();
        }
        if let Some(name) = still {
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
        println!("target/preview/friends.apng");
    }
    assert_eq!(session.pet().bond, 8);
    Ok(())
}
