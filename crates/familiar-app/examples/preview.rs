//! Render sample interactions using the same pixels and timing as the watch.
#![forbid(unsafe_code)]

mod common;

use familiar_app::{Screen, Session};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = Screen::BLANK;
    let mut session = Session::new(7);
    let mut rgba = Vec::new();
    for (name, ms, a, b, touch) in [
        ("idle", 0, false, false, None),
        ("touch", 450, false, false, Some((180, 108))),
        ("look", 630, false, false, Some((155, 108))),
        ("cuddle", 1220, false, false, Some((88, 101))),
        ("release", 1250, false, false, None),
        ("pet", 1660, false, false, None),
        ("press", 2000, false, false, Some((116, 145))),
        ("swipe", 2060, false, false, Some((116, 80))),
        ("play", 2100, false, false, None),
        ("hop", 2480, false, false, None),
        ("hold", 3600, false, true, None),
        ("rest", 4250, false, true, None),
        ("sleep", 4900, false, false, None),
        ("morning", 8 * 3600 * 1000, false, false, None),
        ("inspect", 28_800_100, false, false, Some((121, 205))),
        ("details", 28_800_200, false, false, None),
        ("goodbye", 100 * 3600 * 1000, false, false, None),
    ] {
        session.update(ms, a, b, touch);
        let pixels = common::render(&mut screen, &session, &mut rgba);
        let mut writer = common::encoder(&format!("{name}.png"))?.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        println!("target/preview/{name}.png ({pixels} display pixels updated)");
    }
    Ok(())
}
