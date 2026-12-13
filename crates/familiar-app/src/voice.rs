//! The model's complete sentences are rendered once on the host. Select
//! the matching line in flash, then shape its timbre at playback time.

use familiar_core::{Pet, Species, Temperament};

mod bank;
#[cfg(test)]
mod validate;

static BANK: &[u8] = include_bytes!("../../../assets/voices.bin");
const ONE: usize = 256;
const SAMPLES_PER_MS: usize = 8;
const MAX_MS: usize = 3200;

/// One short reply at 8 kHz mono. Copies share the same flash storage.
#[derive(Clone, Copy)]
pub struct Speech {
    /// Start time on this boot. A later repeat gets a fresh ID.
    pub id: u64,
    /// Playback time, rounded up to whole milliseconds.
    pub duration_ms: u32,
    source: Source,
}

#[derive(Clone, Copy)]
enum Source {
    Line { clip: &'static [u8], step: usize },
    Song([u8; 3]),
}

fn recording<'a>(data: &'a [u8], sentence: &str, voice: usize) -> Option<&'a [u8]> {
    let bank = bank::Bank::open(data)?;
    let key = sentence.as_bytes();
    let position = bank
        .index
        .binary_search_by(|entry| bank::text(entry).cmp(&Some(key)))
        .ok()?;
    let record = bank.index.get(position)?;
    Some(bank.clip(record, voice)?.1)
}

impl Speech {
    pub(super) fn compose(text: &str, pet: &Pet, id: u64) -> Option<Self> {
        let (voice, base) = match pet.species {
            Species::Fox => (1, 278),
            Species::Kitten => (0, 253),
        };
        let clip = recording(BANK, text, voice)?;
        let spirit = match pet.temperament {
            Temperament::Shy => 0,
            Temperament::Affectionate => 5,
            Temperament::Playful => 13,
        };
        // Older pets settle into a lower register. Never truncate a sentence.
        let youth = (4 - pet.stage as usize) * 8;
        let phases = clip.len().checked_mul(ONE)?;
        let step = (base + spirit + youth).max(phases.div_ceil(MAX_MS * SAMPLES_PER_MS));
        let duration_ms = phases.div_ceil(step * SAMPLES_PER_MS) as u32;
        Some(Self {
            id,
            duration_ms,
            source: Source::Line { clip, step },
        })
    }

    pub(super) fn echo(id: u64, gaps: [u8; 3]) -> Self {
        Self {
            id,
            duration_ms: 2600,
            source: Source::Song(gaps),
        }
    }

    /// Interpolate companded samples at the pet's pitch. Return silence
    /// outside the line, including for padding at the end of a DMA block.
    #[inline]
    pub fn sample(&self, index: usize) -> i16 {
        if index >= (self.duration_ms as usize).min(MAX_MS) * SAMPLES_PER_MS {
            return 0;
        }
        let (clip, step) = match self.source {
            Source::Song(gaps) => return crate::tricks::note(gaps, index),
            Source::Line { clip, step } => (clip, step),
        };
        let phase = index * step;
        let Some(&[a, b]) = clip.get(phase / ONE..).and_then(|s| s.first_chunk::<2>()) else {
            return 0;
        };
        let decode = |byte| {
            let v = i32::from(byte as i8);
            v * v.abs()
        };
        let fraction = (phase % ONE) as i32;
        ((decode(a) * (256 - fraction) + decode(b) * fraction) >> 8) as i16
    }

    pub(super) fn openness(&self, elapsed: u64) -> f32 {
        // Sample around the current syllable. The lead includes amplifier
        // startup and the short silence at the front of the DMA stream.
        if !(95..=95 + MAX_MS as u64 + 20).contains(&elapsed) {
            return 0.;
        }
        let center = (elapsed - 95) as usize * SAMPLES_PER_MS;
        let energy = (0..36)
            .map(|i| {
                self.sample(center.saturating_sub(160) + 11 * i)
                    .unsigned_abs() as u32
            })
            .sum::<u32>();
        (energy as f32 / 95_000.).min(1.)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{vec, vec::Vec};
    use super::*;
    use bank::{HEADER, LINE, RECORD};

    fn two_lines() -> Vec<u8> {
        let mut data = vec![0; HEADER + 2 * RECORD];
        data[..4].copy_from_slice(bank::MAGIC);
        data[4..8].copy_from_slice(&2u32.to_le_bytes());
        for (i, key) in b"AB".iter().enumerate() {
            let start = HEADER + i * RECORD;
            data[start] = *key;
            for voice in 0..2 {
                let field = start + LINE + 8 * voice;
                let offset = data.len() as u32;
                data[field..field + 4].copy_from_slice(&offset.to_le_bytes());
                data[field + 4..field + 8].copy_from_slice(&1_200u32.to_le_bytes());
                data.resize(data.len() + 1_200, (2 * i + voice) as u8);
            }
        }
        data
    }

    #[test]
    fn damaged_headers_and_clip_ranges_fall_back_to_captions() {
        let original = two_lines();
        assert_eq!(validate::validate(&original), Ok(()));
        assert_eq!(recording(&original, "B", 1).unwrap(), &[3; 1_200]);
        for len in [0, 4, 7, HEADER + 1, HEADER + 2 * RECORD, original.len() - 1] {
            let short = &original[..len];
            assert!(validate::validate(short).is_err());
            assert_eq!(recording(short, "B", 1), None);
        }
        let offset = HEADER + RECORD + LINE + 8;
        for (at, value) in [
            (0, 0),
            (4, u32::MAX),
            (offset, 0),
            (offset, u32::MAX),
            (offset + 4, 1),
            (offset + 4, u32::MAX),
        ] {
            let mut damaged = original.clone();
            damaged[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(validate::validate(&damaged).is_err());
            assert_eq!(recording(&damaged, "B", 1), None);
        }
    }

    #[test]
    fn host_rejects_unsorted_keys_bad_padding_and_aliased_recordings() {
        let data = two_lines();
        for (at, value) in [
            (HEADER, b'B'),
            (HEADER, b'C'),
            (HEADER, 0xff),
            (HEADER + 2, b'!'),
        ] {
            let mut damaged = data.clone();
            damaged[at] = value;
            assert!(validate::validate(&damaged).is_err());
        }
        let mut alias = data.clone();
        alias.copy_within(HEADER + LINE..HEADER + LINE + 4, HEADER + LINE + 8);
        assert!(validate::validate(&alias).is_err());
        let mut extra = data;
        extra.push(0);
        assert!(validate::validate(&extra).is_err());
    }

    #[test]
    fn every_possible_sentence_has_two_playable_takes() {
        assert_eq!(validate::validate(BANK), Ok(()));
        let mut pet = Pet::new(17);
        pet.hatch();
        familiar_mind::visit_sentences(|line| {
            for species in Species::ALL {
                pet.species = species;
                let voice = Speech::compose(line, &pet, 1).unwrap_or_else(|| panic!("{line}"));
                assert!((100..=3200).contains(&voice.duration_ms));
                let samples = voice.duration_ms as usize * SAMPLES_PER_MS;
                assert!(
                    (0..samples)
                        .step_by(8)
                        .any(|i| voice.sample(i).unsigned_abs() > 1000)
                );
                assert_eq!(voice.sample(samples), 0);
                assert_eq!(voice.sample(usize::MAX), 0);
            }
        });
    }
}
