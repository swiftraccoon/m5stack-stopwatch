//! Finish Starcatch entirely by tilting. Pass `motion` to save the whole round.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const FRAMES: u32 = 645;
    let mut movie = match std::env::args().nth(1).as_deref() {
        None => None,
        Some("motion") => {
            let mut encoder = common::encoder("tilt.apng")?;
            encoder.set_animated(FRAMES, 0)?;
            encoder.set_frame_delay(1, 30)?;
            Some(encoder.write_header()?)
        }
        _ => return Err("usage: tilt [motion]".into()),
    };
    let mut game = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut pixels = Vec::new();
    let mut y = 0i16;
    for frame in 0..FRAMES {
        let ms = u64::from(frame) * 1000 / 30;
        game.update(ms, false, (100..300).contains(&ms), None);
        if game.playing() {
            // Relax into the starting position, then roll toward each
            // visible prize. Keep the acceleration vector at one g.
            if ms >= 800
                && let Some(lane) = game.next_lane()
            {
                let target = (i16::from(lane) - 1) * 310;
                y += (target - y).clamp(-95, 95);
            }
            let z = (1_000_000 - i32::from(y).pow(2)).isqrt() as i16;
            assert!(!game.sample_acceleration([0, y, z]));
        }
        let still = match ms {
            700 => Some("tilt.png"),
            1000 => Some("tilt-glide.png"),
            _ => None,
        };
        if still.is_some() || movie.is_some() {
            common::render(&mut screen, &game, &mut pixels);
        }
        if let Some(name) = still {
            let mut writer = common::encoder(name)?.write_header()?;
            writer.write_image_data(&pixels)?;
            writer.finish()?;
            println!("target/preview/{name}");
        }
        if let Some(writer) = movie.as_mut() {
            writer.write_image_data(&pixels)?;
        }
    }
    if let Some(writer) = movie {
        writer.finish()?;
        println!("target/preview/tilt.apng");
    }
    assert!(game.results());
    assert_eq!(game.pet().progress.best, 124);
    Ok(())
}
