//! Play the first cuddle and its memory through the watch renderer and voice.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session, Speech};
use std::{error::Error, fs, io::Write};

fn main() -> Result<(), Box<dyn Error>> {
    let mut pet = Session::new(7);
    let mut screen = Screen::BLANK;
    let mut rgba = Vec::new();
    let mut last = None;
    let mut movie = if std::env::args().nth(1).as_deref() == Some("motion") {
        let mut encoder = common::encoder("talk.apng")?;
        encoder.set_animated(540, 0)?;
        encoder.set_frame_delay(1, 60)?;
        Some(encoder.write_header()?)
    } else {
        None
    };
    for frame in 0..540 {
        let ms = frame * 1000 / 60;
        let contact = match ms {
            200..320 | 4550..4660 | 7350..7460 => Some((116, 205)),
            680..780 | 4940..5060 | 7750..7850 => Some((153, 185)),
            1050..1170 => Some((86, 161)),
            1400..1510 => Some((116, 181)),
            2010..2360 => Some((116, 116)),
            5480..5580 => Some((116, 97)),
            8120..8230 => Some((147, 162)),
            _ => None,
        };
        pet.update(ms, false, false, contact);
        let still = match ms {
            500 => Some("watch-details"),
            950 => Some("say-hi"),
            2766 => Some("cuddle"),
            5350 => Some("talk"),
            6100 => Some("remember"),
            8500 => Some("claps"),
            _ => None,
        };
        if let Some(voice) = pet.speech()
            && last != Some(voice.id)
        {
            let name = if last.is_none() { "cuddle" } else { "remember" };
            println!(
                "{name} – {} ({} ms)",
                pet.line().unwrap(),
                voice.duration_ms
            );
            wav(name, voice)?;
            last = Some(voice.id);
        }
        if movie.is_none() && still.is_none() {
            continue;
        }
        common::render(&mut screen, &pet, &mut rgba);
        if let Some(name) = still {
            let mut writer = common::encoder(&format!("{name}.png"))?.write_header()?;
            writer.write_image_data(&rgba)?;
            writer.finish()?;
        }
        if let Some(writer) = movie.as_mut() {
            writer.write_image_data(&rgba)?;
        }
    }
    if let Some(writer) = movie {
        writer.finish()?;
    }
    assert!(last.is_some_and(|ms| ms >= 5580));
    assert_eq!(pet.pet().bond, 3);
    assert!(pet.recording().is_none());
    Ok(())
}

fn wav(name: &str, voice: Speech) -> std::io::Result<()> {
    let mut file = fs::File::create(format!("target/preview/{name}.wav"))?;
    let bytes = voice.duration_ms * 8 * 2;
    file.write_all(b"RIFF")?;
    file.write_all(&(bytes + 36).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    for v in [16_u32, 0x10001, 8000, 16000, 0x100002] {
        file.write_all(&v.to_le_bytes())?;
    }
    file.write_all(b"data")?;
    file.write_all(&bytes.to_le_bytes())?;
    for i in 0..bytes as usize / 2 {
        file.write_all(&voice.sample(i).to_le_bytes())?;
    }
    Ok(())
}
