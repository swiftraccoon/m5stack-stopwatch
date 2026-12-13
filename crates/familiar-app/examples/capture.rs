//! Reconstruct the measured green channel from a panel-capture serial log.
//! No mesh or reference frame participates in decoding.
#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::{self, BufRead, BufWriter};

use familiar_drivers::display::{INTERNAL_HEIGHT, INTERNAL_WIDTH, PANEL_HEIGHT, PANEL_WIDTH};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut pixels = Vec::new();
    let mut rows = 0;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let Some(record) = line.strip_prefix("GRAM ") else {
            continue;
        };
        let (num, data) = record.split_once(' ').ok_or("missing scanline")?;
        if num.parse::<u16>()? != rows
            || data.len() != 2 * usize::from(INTERNAL_WIDTH)
            || !data.is_ascii()
        {
            return Err("missing or damaged scanline".into());
        }
        for i in (0..data.len()).step_by(2) {
            let green = u8::from_str_radix(&data[i..i + 2], 16)?;
            pixels.extend([green, green]);
        }
        pixels.extend_from_within(pixels.len() - usize::from(PANEL_WIDTH)..);
        rows += 1;
        if rows == INTERNAL_HEIGHT {
            break;
        }
    }
    if rows != INTERNAL_HEIGHT {
        return Err("incomplete capture, enable panel-capture and record the boot log".into());
    }
    fs::create_dir_all("target/preview")?;
    let path = "target/preview/readback.png";
    let file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(file, PANEL_WIDTH.into(), PANEL_HEIGHT.into());
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    println!("Saved panel green channel to {path}");
    Ok(())
}
