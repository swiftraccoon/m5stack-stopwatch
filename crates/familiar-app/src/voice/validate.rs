//! Check the whole index on the host. Playback reads only the selected take.

use super::bank::{self, Bank};

pub fn validate(data: &[u8]) -> Result<(), &'static str> {
    let bank = Bank::open(data).ok_or("invalid VOX1 header or truncated index")?;
    let mut next = bank.audio_start;
    let mut previous = None;
    for record in bank.index {
        let line = bank::text(record).ok_or("invalid sentence or text padding")?;
        if previous.is_some_and(|last| line <= last) {
            return Err("sentences must be unique and sorted");
        }
        previous = Some(line);
        for voice in 0..2 {
            let (start, clip) = bank
                .clip(record, voice)
                .ok_or("invalid voice offset or length")?;
            if start != next {
                return Err("voice recordings must be contiguous and in index order");
            }
            next += clip.len();
        }
    }
    if next != data.len() {
        return Err("extra bytes after the final recording");
    }
    Ok(())
}
