//! Shared VOX1 index reader for the host baker, app build and watch.

pub const MAGIC: &[u8; 4] = b"VOX1";
pub const HEADER: usize = 8;
pub const LINE: usize = 38;
pub const RECORD: usize = LINE + 2 * 8;
pub const SAMPLES: core::ops::Range<usize> = 1_200..40_000;

pub struct Bank<'a> {
    data: &'a [u8],
    pub index: &'a [[u8; RECORD]],
    pub audio_start: usize,
}

fn number(data: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(*data.first_chunk()?) as usize)
}

impl<'a> Bank<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        let (header, rest) = data.split_at_checked(HEADER)?;
        let count = number(header.strip_prefix(MAGIC)?)?;
        if count == 0 {
            return None;
        }
        let entries = rest.get(..count.checked_mul(RECORD)?)?;
        Some(Self {
            data,
            index: entries.as_chunks().0,
            audio_start: HEADER + entries.len(),
        })
    }

    pub fn clip(&self, record: &[u8; RECORD], voice: usize) -> Option<(usize, &'a [u8])> {
        let field = record[LINE..].as_chunks::<8>().0.get(voice)?;
        let start = number(field)?;
        let len = number(&field[4..])?;
        if start < self.audio_start || !SAMPLES.contains(&len) {
            return None;
        }
        Some((start, self.data.get(start..)?.get(..len)?))
    }
}

pub fn text(record: &[u8; RECORD]) -> Option<&[u8]> {
    let field = &record[..LINE];
    let end = field.iter().position(|&byte| byte == 0)?;
    let line = &field[..end];
    if line.is_empty() || !line.is_ascii() || field[end..].iter().any(|&byte| byte != 0) {
        return None;
    }
    Some(line)
}
