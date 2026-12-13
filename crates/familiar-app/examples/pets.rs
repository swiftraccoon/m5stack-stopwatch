//! Preview every species through the watch controls and hold the kitten to see it knead.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session, Species};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const FPS: u16 = 60;
    const FRAMES: u32 = 420;
    let mut movie = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => None,
        [arg] if arg == "motion" => {
            let mut encoder = common::encoder("pets.apng")?;
            encoder.set_animated(FRAMES, 0)?;
            encoder.set_frame_delay(1, FPS)?;
            Some(encoder.write_header()?)
        }
        _ => return Err("usage: pets [motion]".into()),
    };

    let mut session = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    for frame in 0..FRAMES {
        let ms = u64::from(frame) * 1000 / u64::from(FPS);
        let touch = match ms {
            400..500 => Some((116, 26)),    // Name
            900..1000 => Some((145, 23)),   // Pets
            1400..1500 => Some((211, 116)), // Next
            2250..2350 => Some((116, 116)), // Choose
            4000..5700 => Some((100, 106)), // Cuddle
            _ => None,
        };
        session.update(ms, false, false, touch);
        if (1500..2350).contains(&ms) {
            assert_eq!(session.species(), Species::Kitten);
            assert_eq!(session.pet().species, Species::Fox);
        }
        if ms >= 2350 {
            assert_eq!(session.pet().species, Species::Kitten);
        }
        let still = match ms {
            1800 => Some("pets.png"),
            2850 => Some("kitten-wave.png"),
            3750 => Some("kitten.png"),
            4933 => Some("knead.png"),
            _ => None,
        };
        if movie.is_none() && still.is_none() {
            continue;
        }
        common::render(&mut screen, &session, &mut rgba);
        if let Some(name) = still {
            still_image(name, &rgba)?;
        }
        if let Some(writer) = movie.as_mut() {
            writer.write_image_data(&rgba)?;
        }
    }
    if let Some(writer) = movie {
        writer.finish()?;
        println!("target/preview/pets.apng ({FRAMES} frames at {FPS} fps)");
    }
    preview_roster(&mut screen, &mut rgba)
}

fn preview_roster(
    screen: &mut Screen,
    rgba: &mut Vec<u8>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new(7);
    let mut ms = 0;
    let mut tap = |pet: &mut Session, x, y| {
        pet.update(ms, false, false, Some((x, y)));
        pet.update(ms + 100, false, false, None);
        ms += 300;
    };
    tap(&mut session, 116, 26);
    tap(&mut session, 142, 13);
    for species in Species::ALL {
        assert_eq!(session.species(), species);
        assert_eq!(session.pet().species, Species::Fox);
        common::render(screen, &session, rgba);
        still_image(&format!("pet-{}.png", species as u8), rgba)?;
        tap(&mut session, 211, 116);
    }
    assert_eq!(session.species(), Species::Fox);
    Ok(())
}

fn still_image(name: &str, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut writer = common::encoder(name)?.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    println!("target/preview/{name}");
    Ok(())
}
