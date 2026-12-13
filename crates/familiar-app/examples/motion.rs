//! Render a looping APNG at 30 fps. Pass `60` for a denser sample of the
//! same session. Pass `trio` to compare three temperaments side by side.
//! The preview rate is independent of the watch's refresh budget.
#![forbid(unsafe_code)]

mod common;

use std::env;
use std::f32::consts::TAU;

use familiar_app::{Screen, Session};
use familiar_core::CareAction;

const DURATION_MS: u32 = 11_600;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let fps = match (args.next().as_deref(), args.next()) {
        (None | Some("30"), None) => 30,
        (Some("60"), None) => 60,
        (Some("trio"), None) => return compare_temperaments(),
        _ => return Err("usage: motion [30|60|trio]".into()),
    };
    let frames = DURATION_MS * u32::from(fps) / 1000;
    let mut encoder = common::encoder("motion.apng")?;
    encoder.set_animated(frames, 0)?;
    encoder.set_frame_delay(1, fps)?;
    let mut writer = encoder.write_header()?;

    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    for frame in 0..frames {
        // Derive time from the frame number to avoid accumulating rounding error.
        let ms = u64::from(frame) * 1000 / u64::from(fps);
        let touch = match ms {
            1000..2600 => {
                let t = (ms - 1000) as f32 / 1600.0;
                let x = 100.0 + 50.0 * t - 88.0 * (TAU * t).sin();
                Some((x.round() as u16, 110))
            }
            3900..3950 => Some((116, 145)),
            3950..4000 => Some((116, 80)),
            7700..7900 => Some((193, 66)), // Tap the moon to wake up.
            _ => None,
        };
        let b = (5200..6000).contains(&ms);
        match session.update(ms, false, b, touch) {
            Some(CareAction::Rest) if !session.pet().asleep => println!("{ms} ms Wake"),
            Some(action) => println!("{ms} ms {action:?}"),
            None => {}
        }
        // Turn the watch toward the viewer after the fox wakes.
        let mg = match ms {
            0..9_400 => [0, 0, 1000],
            9_400..9_550 => [500, 0, 865],
            _ => [800, 0, 600],
        };
        if session.sample_acceleration(mg) {
            println!("{ms} ms Pickup");
        }
        common::render(&mut screen, &session, &mut rgba);
        writer.write_image_data(&rgba)?;
    }
    writer.finish()?;
    println!("target/preview/motion.apng ({frames} frames at {fps} fps)");
    Ok(())
}

// The same instant for every fox makes the small differences in posture
// easier to see. Take one sample per original pixel before 2x panel scaling.
fn compare_temperaments() -> Result<(), Box<dyn std::error::Error>> {
    const SIDE: usize = familiar_render::RENDER_WIDTH;
    const FRAMES: u32 = 312;
    let mut encoder = common::sized_encoder("trio.apng", 3 * SIDE as u32, SIDE as u32)?;
    encoder.set_animated(FRAMES, 0)?;
    encoder.set_frame_delay(1, 60)?;
    let mut writer = encoder.write_header()?;
    let mut screen = Screen::BLANK;
    let mut foxes = [6, 7, 8].map(Session::new);
    let mut rgba = Vec::new();
    let mut composite = vec![0; 3 * SIDE * SIDE * 4];
    for frame in 0..FRAMES {
        // A complete series of ear and paw gestures with similar idle
        // poses at the ends, sampled before the first decay tick.
        let ms = 91_500 + u64::from(frame) * 1000 / 60;
        for (i, fox) in foxes.iter_mut().enumerate() {
            fox.update(ms, false, false, None);
            common::render(&mut screen, fox, &mut rgba);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let src = 4 * (2 * y * (SIDE * 2) + 2 * x);
                    let dest = 4 * ((3 * y + i) * SIDE + x);
                    composite[dest..dest + 4].copy_from_slice(&rgba[src..src + 4]);
                }
            }
        }
        writer.write_image_data(&composite)?;
    }
    writer.finish()?;
    println!("target/preview/trio.apng (shy, affectionate, playful)");
    Ok(())
}
