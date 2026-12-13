//! Run all three trails through the same controls as the watch. Pass `motion`
//! to record the first trip from home through the Grove and back via a picnic.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};
use familiar_core::CareAction;

const FPS: u32 = 30;
const MOVIE_FRAMES: u32 = 25 * FPS;

fn touch(ms: u64) -> Option<(u16, u16)> {
    match ms {
        // The map selects the first course without a medal.
        300..500 | 25_300..25_500 | 48_200..48_400 => Some((209, 116)),
        1500..1700 | 26_500..26_700 | 49_500..49_700 => Some((116, 181)),
        20_800..21_000 | 72_700..72_900 => Some((116, 133)),
        24_600..24_800 | 47_600..47_800 => Some((59, 33)),
        // Sweep a berry from the blanket to the fox's mouth.
        21_800..22_800 | 73_700..74_700 => {
            let start = if ms < 25_000 { 21_800 } else { 73_700 };
            let t = (ms - start) as f32 / 1000.;
            let x = 97. + 19. * t - 108. * t * (1. - t);
            Some((x.round() as u16, (180. - 67. * t).round() as u16))
        }
        _ => None,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut movie = match (args.next().as_deref(), args.next()) {
        (None, None) => None,
        (Some("motion"), None) => {
            let mut encoder = common::encoder("trails.apng")?;
            encoder.set_animated(MOVIE_FRAMES, 0)?;
            encoder.set_frame_delay(1, FPS as u16)?;
            Some(encoder.write_header()?)
        }
        _ => return Err("usage: trails [motion]".into()),
    };
    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    for frame in 0..76 * FPS {
        let ms = u64::from(frame) * 1000 / u64::from(FPS);
        let jump = session.trail_jump().unwrap_or(false);
        let bond = session.pet().bond;
        let action = session.update(ms, jump, false, touch(ms));
        match ms {
            1000 => assert_eq!(session.trail_map(), Some(0)),
            26_000 => assert_eq!(session.trail_map(), Some(1)),
            49_000 => assert_eq!(session.trail_map(), Some(2)),
            19_500 => assert_eq!(session.trail_result(), Some((28, 3))),
            46_500 => assert_eq!(session.trail_result(), Some((36, 3))),
            71_500 => assert_eq!(session.trail_result(), Some((48, 3))),
            22_800 | 74_700 => {
                assert_eq!(action, Some(CareAction::Feed));
                assert_eq!(session.pet().bond, bond + 3);
            }
            _ => {}
        }
        let still = match ms {
            1000 => Some("trail-map"),
            7700 => Some("grove"),
            34_800 => Some("shore"),
            61_400 => Some("aurora"),
            72_200 => Some("trail-result"),
            73_400 => Some("picnic"),
            74_300 => Some("picnic-drag"),
            75_200 => Some("picnic-bite"),
            _ => None,
        };
        if still.is_some() || movie.is_some() {
            common::render(&mut screen, &session, &mut rgba);
        } else {
            // Keep the retained watch face current across menu transitions.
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
        if frame + 1 == MOVIE_FRAMES
            && let Some(writer) = movie.take()
        {
            writer.finish()?;
            println!("target/preview/trails.apng");
        }
    }
    assert_eq!(session.pet().progress.medals, [3, 3, 3]);
    Ok(())
}
