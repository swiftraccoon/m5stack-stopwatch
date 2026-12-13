//! Shared PNG output for the still and animated watch previews.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::Path;

use familiar_app::{Screen, Session};
use familiar_drivers::display::{PANEL_HEIGHT, PANEL_WIDTH};
use familiar_render::Rgb565;

pub fn encoder(name: &str) -> io::Result<png::Encoder<'static, BufWriter<File>>> {
    sized_encoder(name, PANEL_WIDTH.into(), PANEL_HEIGHT.into())
}

pub fn sized_encoder(
    name: &str,
    width: u32,
    height: u32,
) -> io::Result<png::Encoder<'static, BufWriter<File>>> {
    let directory = Path::new("target/preview");
    fs::create_dir_all(directory)?;
    let file = BufWriter::new(File::create(directory.join(name))?);
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.validate_sequence(true);
    Ok(encoder)
}

/// Convert the retained panel to RGBA and count pixels sent to the watch.
pub fn render(screen: &mut Screen, session: &Session, rgba: &mut Vec<u8>) -> u32 {
    let pixels = screen
        .render(session)
        .map(|w| u32::from(w.width()) * u32::from(w.height()))
        .sum();
    rgba.clear();
    for y in 0..PANEL_HEIGHT {
        for x in 0..PANEL_WIDTH {
            // Test pixel centers against the circular opening.
            let dx = 2 * i32::from(x) + 1 - i32::from(PANEL_WIDTH);
            let dy = 2 * i32::from(y) + 1 - i32::from(PANEL_HEIGHT);
            let (r, g, b) = Rgb565(screen.pixel(x, y)).to_rgb();
            let inside = dx * dx + dy * dy < i32::from(PANEL_WIDTH).pow(2);
            rgba.extend([r, g, b, if inside { 255 } else { 0 }]);
        }
    }
    pixels
}
