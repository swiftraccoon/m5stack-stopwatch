//! Convert two complete, matching CO5300 palette sweeps into a bit per RGB565 shade.
//! Read the serial log from stdin and write the result outside the tracked assets.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead};

type Readings = BTreeMap<u16, u32>;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut log = io::stdin().lock().lines();
    let first = sweep(&mut log, 0)?;
    let second = sweep(&mut log, 27357)?;
    if first != second || first.is_empty() {
        return Err("expected repeatable color mismatches from both sweeps".into());
    }
    let mut mask = [0u8; 65536 / 8];
    for &rgb in first.keys() {
        mask[usize::from(rgb) / 8] |= 1 << (rgb % 8);
    }
    fs::create_dir_all("target/preview")?;
    fs::write("target/preview/co5300.bin", mask)?;
    println!("target/preview/co5300.bin ({} shades)", first.len());
    Ok(())
}

// Each of three 160×160 patches wraps around the 16-bit range. Check
// redundant readings too, since a dropped line would change the mask.
fn sweep(
    log: &mut impl Iterator<Item = io::Result<String>>,
    offset: u32,
) -> Result<Readings, Box<dyn std::error::Error>> {
    let mut readings = Readings::new();
    for pass in 0..3 {
        let start = (offset + pass * 160 * 160) as u16;
        let mut count = 0;
        let mut previous = None;
        loop {
            let line = log.next().ok_or("incomplete sweep")??;
            let mut fields = line.split_whitespace();
            match fields.next() {
                Some("PALETTE") => {
                    let base: u32 = fields.next().ok_or("missing offset")?.parse()?;
                    let rgb = u16::from_str_radix(fields.next().ok_or("missing color")?, 16)?;
                    let sample = u32::from_str_radix(fields.next().ok_or("missing reading")?, 16)?;
                    let index = rgb.wrapping_sub(start);
                    if base != offset || index >= 160 * 160 || previous.is_some_and(|i| i >= index)
                    {
                        return Err("unexpected color or row order".into());
                    }
                    if sample > 0xffffff
                        || readings
                            .insert(rgb, sample)
                            .is_some_and(|old| old != sample)
                    {
                        return Err("invalid or inconsistent reading".into());
                    }
                    previous = Some(index);
                    count += 1;
                }
                Some("SWEEP") => {
                    if line != format!("SWEEP {offset} {pass} {count}") {
                        return Err("missing readings or incorrect sweep order".into());
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    Ok(readings)
}
