//! Fixed-size checkpoints for the care loop.
//!
//! All integers use little-endian order. Version 1 stores a three-byte magic
//! and version, then four 32-bit values (generation, seed, age, elapsed ms),
//! four need bytes, health, flags, a 16-bit bond and a CRC-32 over bytes 0..28.
//! Flags record hatching and sleep. Age determines growth after hatching.
//! Temperament, mood and life status are reconstructed from their inputs.
//!
//! Version 2 uses only the spare bits of version 1. The low 20 bits of elapsed
//! time remain milliseconds. Bits 20..30 hold stars and 30..32 hold the low
//! two bits of the best score. The high bits of bytes 20 through 24 hold the
//! remaining score bits in order. The flags byte adds outfit in bits 2..5
//! and wish in bits 5..8.
//!
//! Version 3 keeps the entire version 2 payload, including the full 32-bit
//! age. The commit word starts with `FAM` and ends with a tag in 0xC0..=0xFE.
//! Its low six bits are the inverted two-bit medals, first region in bits
//! 0..2. With no medals the encoder uses the older formats, leaving 0xFF
//! reserved for erased flash. CRC-32 protects the commit word and payload.
//!
//! Version 4 adds kitten tags 0x80..=0xBF. The top two bits of the inverted
//! tag hold the species ID and the low six bits still hold the medals.
//! Foxes keep their original version 1–3 bytes. Keeping the `FAM` prefix
//! lets earlier firmware recognize an unsupported format and refuse writes.
//!
//! ```
//! use familiar_core::{Pet, checkpoint::Checkpoint};
//!
//! let mut pet = Pet::new(7);
//! pet.hatch();
//! let saved = Checkpoint { pet, elapsed_ms: 10_000, generation: 1 };
//! let record = saved.encode()?;
//! assert_eq!(Checkpoint::decode(&record)?, saved);
//! # Ok::<(), familiar_core::checkpoint::CheckpointError>(())
//! ```

use core::fmt;

use crate::{
    HATCH_TICKS, LifeStage, NEED_MAX, Needs, Pet, Progress, Species, TICK_MINUTES, stage_for_age,
};

/// Exact byte length of one record, including the checksum.
pub const RECORD_SIZE: usize = 32;
/// Duration of a complete care tick in milliseconds.
pub const TICK_MS: u32 = TICK_MINUTES as u32 * 60_000;

const HATCHED: u8 = 1;
const ASLEEP: u8 = 2;
// Each species needs a block of 64 tags. ID 2 can use 0x40..=0x7F.
// ID 3 would collide with the original 0x01 and 0x02 headers.
const SPECIES_TAGS: core::ops::RangeInclusive<u8> = {
    assert!(
        Species::ALL.len() <= 3,
        "a fourth species needs a new checkpoint format"
    );
    let mut id = 0;
    while id < Species::ALL.len() {
        assert!(
            Species::ALL[id] as usize == id,
            "keep checkpoint IDs contiguous"
        );
        id += 1;
    }
    let first = (256 - 64 * Species::ALL.len()) as u8;
    first..=0xfe
};
const _: () = assert!(TICK_MS <= 1 << 20 && NEED_MAX < 128);

/// Pet state and timing at a save boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// Complete state at the last simulation update.
    pub pet: Pet,
    /// Milliseconds accrued toward the next tick, strictly below [`TICK_MS`].
    pub elapsed_ms: u32,
    /// Save sequence number, incremented with wrapping arithmetic.
    pub generation: u32,
}

impl Checkpoint {
    /// Original format identifier, used for foxes without progress.
    pub const HEADER: [u8; 4] = *b"FAM\x01";
    /// Format identifier for foxes with progress but no trail medals.
    pub const HEADER_V2: [u8; 4] = *b"FAM\x02";

    /// All supported commit words, for identifying a partially programmed
    /// header by checking the stored payload and checksum against each candidate.
    pub fn commit_words() -> impl Iterator<Item = [u8; 4]> {
        [Self::HEADER, Self::HEADER_V2]
            .into_iter()
            .chain(SPECIES_TAGS.map(Self::tagged_header))
    }

    fn tagged_header(tag: u8) -> [u8; 4] {
        let mut header = Self::HEADER;
        header[3] = tag;
        header
    }

    /// Compare two records from the same sequence, allowing generation wrap.
    /// Equal generations and a gap of exactly half the range have no winner.
    pub fn is_newer_than(&self, other: &Self) -> bool {
        let distance = self.generation.wrapping_sub(other.generation);
        distance != 0 && distance < 1 << 31
    }

    /// Encode a validated checkpoint using the oldest compatible format.
    ///
    /// # Errors
    ///
    /// Returns [`CheckpointError::InvalidState`] for inconsistent pet state or
    /// a partial tick outside its valid range.
    pub fn encode(&self) -> Result<[u8; RECORD_SIZE], CheckpointError> {
        self.validate()?;
        let pet = self.pet;
        let progress = pet.progress;
        let mut bytes = [0; RECORD_SIZE];
        let [first, second, third] = progress.medals;
        let medals = first | (second << 2) | (third << 4);
        let species_and_medals = ((pet.species as u8) << 6) | medals;
        let header = if species_and_medals != 0 {
            Self::tagged_header(!species_and_medals)
        } else if progress == Progress::default() {
            Self::HEADER
        } else {
            Self::HEADER_V2
        };
        bytes[..4].copy_from_slice(&header);
        bytes[4..8].copy_from_slice(&self.generation.to_le_bytes());
        bytes[8..12].copy_from_slice(&pet.seed.to_le_bytes());
        bytes[12..16].copy_from_slice(&pet.age_ticks.to_le_bytes());
        let elapsed = self.elapsed_ms
            | (u32::from(progress.stars) << 20)
            | (u32::from(progress.best & 3) << 30);
        bytes[16..20].copy_from_slice(&elapsed.to_le_bytes());
        bytes[20..25].copy_from_slice(&[
            pet.needs.fullness,
            pet.needs.energy,
            pet.needs.hygiene,
            pet.needs.joy,
            pet.health,
        ]);
        for (i, meter) in bytes[20..25].iter_mut().enumerate() {
            *meter |= ((progress.best >> (i + 2)) & 1) << 7;
        }
        bytes[25] = (progress.outfit << 2) | (progress.wish << 5);
        if pet.stage != LifeStage::Egg {
            bytes[25] |= HATCHED;
        }
        if pet.asleep {
            bytes[25] |= ASLEEP;
        }
        bytes[26..28].copy_from_slice(&pet.bond.to_le_bytes());
        let checksum = crc32(&bytes[..28]);
        bytes[28..].copy_from_slice(&checksum.to_le_bytes());
        Ok(bytes)
    }

    /// Decode exactly one record and reconstruct its derived state.
    ///
    /// # Errors
    ///
    /// Rejects incorrect lengths, unknown headers, checksum failures and
    /// impossible state, including unknown flag bits.
    pub fn decode(bytes: &[u8]) -> Result<Self, CheckpointError> {
        let (
            [
                header,
                generation,
                seed,
                age,
                elapsed,
                needs,
                state,
                checksum,
            ],
            [],
        ) = bytes.as_chunks::<4>()
        else {
            return Err(CheckpointError::WrongLength);
        };
        if header[..3] != Self::HEADER[..3] {
            return Err(CheckpointError::BadMagic);
        }
        let (species, medals) = if *header == Self::HEADER || *header == Self::HEADER_V2 {
            (Species::Fox, [0; 3])
        } else if SPECIES_TAGS.contains(&header[3]) {
            let bits = !header[3];
            let species = Species::ALL[usize::from(bits >> 6)];
            (species, [bits & 3, (bits >> 2) & 3, (bits >> 4) & 3])
        } else {
            return Err(CheckpointError::UnsupportedVersion(header[3]));
        };
        if crc32(&bytes[..28]) != u32::from_le_bytes(*checksum) {
            return Err(CheckpointError::BadChecksum);
        }

        let elapsed = u32::from_le_bytes(*elapsed);
        let [health, flags, low, high] = *state;
        let mut meters = [needs[0], needs[1], needs[2], needs[3], health];
        let mut best = (elapsed >> 30) as u8;
        for (i, meter) in meters.iter_mut().enumerate() {
            best |= (*meter >> 7) << (i + 2);
            *meter &= 0x7f;
        }
        let progress = Progress {
            stars: (elapsed >> 20) as u16 & Progress::MAX_STARS,
            best,
            outfit: (flags >> 2) & 7,
            wish: flags >> 5,
            medals,
        };
        // Every bit used for progress was required to be zero in version 1.
        if *header == Self::HEADER && progress != Progress::default() {
            return Err(CheckpointError::InvalidState);
        }
        let [fullness, energy, hygiene, joy, health] = meters;
        let age_ticks = u32::from_le_bytes(*age);
        let mut pet = Pet {
            species,
            needs: Needs::new(fullness, energy, hygiene, joy),
            age_ticks,
            bond: u16::from_le_bytes([low, high]),
            progress,
            health,
            alive: health != 0,
            asleep: flags & ASLEEP != 0,
            ..Pet::new(u32::from_le_bytes(*seed))
        };
        if flags & HATCHED != 0 {
            pet.stage = stage_for_age(age_ticks).max(LifeStage::Baby);
        }
        pet.refresh_mood();
        let checkpoint = Self {
            pet,
            elapsed_ms: elapsed & 0x000f_ffff,
            generation: u32::from_le_bytes(*generation),
        };
        checkpoint.validate()?;
        Ok(checkpoint)
    }

    fn validate(&self) -> Result<(), CheckpointError> {
        let pet = self.pet;
        if pet.progress.stars > Progress::MAX_STARS
            || pet.progress.best > Progress::MAX_BEST
            || pet.progress.outfit > 7
            || pet.progress.wish > 7
            || pet.progress.medals.iter().any(|&medal| medal > 3)
        {
            return Err(CheckpointError::InvalidState);
        }
        let mut expected = Pet::new(pet.seed);
        expected.species = pet.species;
        expected.age_ticks = pet.age_ticks;
        expected.progress = pet.progress;
        if pet.stage != LifeStage::Egg {
            expected.stage = stage_for_age(pet.age_ticks).max(LifeStage::Baby);
            expected.bond = pet.bond;
            expected.needs = pet.needs.clamp();
            expected.health = pet.health.min(NEED_MAX);
            expected.alive = pet.health != 0;
            expected.asleep = pet.asleep && expected.alive;
            expected.refresh_mood();
        } else if pet.age_ticks >= HATCH_TICKS {
            return Err(CheckpointError::InvalidState);
        }
        if self.elapsed_ms >= TICK_MS || expected != pet {
            return Err(CheckpointError::InvalidState);
        }
        Ok(())
    }
}

/// Reason a checkpoint cannot be saved or restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointError {
    WrongLength,
    BadMagic,
    UnsupportedVersion(u8),
    BadChecksum,
    InvalidState,
}

impl fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength => write!(f, "expected {RECORD_SIZE} checkpoint bytes"),
            Self::BadMagic => f.write_str("invalid checkpoint header"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported checkpoint version {version}")
            }
            Self::BadChecksum => f.write_str("checkpoint checksum mismatch"),
            Self::InvalidState => f.write_str("invalid checkpoint state"),
        }
    }
}

impl core::error::Error for CheckpointError {}

// Reflected CRC-32/ISO-HDLC. A short save record needs no lookup table.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ADULT_TICKS, CareAction, Mood, Temperament};

    const RECORD: [u8; RECORD_SIZE] = [
        0x46, 0x41, 0x4D, 0x01, 0x10, 0x32, 0x54, 0x76, 0xEF, 0xBE, 0xAD, 0xDE, 0x08, 0x00, 0x00,
        0x00, 0xBF, 0x27, 0x09, 0x00, 0x57, 0x64, 0x5D, 0x5C, 0x64, 0x03, 0x21, 0x43, 0xC1, 0x42,
        0x6C, 0x81,
    ];

    const RECORD_V2: [u8; RECORD_SIZE] = [
        0x46, 0x41, 0x4D, 0x02, 0x10, 0x32, 0x54, 0x76, 0xEF, 0xBE, 0xAD, 0xDE, 0x08, 0x00, 0x00,
        0x00, 0xBF, 0x27, 0xA9, 0x6A, 0xD7, 0x64, 0xDD, 0x5C, 0xE4, 0x77, 0x21, 0x43, 0xCC, 0x12,
        0xBE, 0x27,
    ];

    const RECORD_V3: [u8; RECORD_SIZE] = {
        let mut bytes = RECORD_V2;
        bytes[3] = 0xC6; // Medals [1, 2, 3].
        bytes[28] = 0x7D;
        bytes[29] = 0xF2;
        bytes[30] = 0x04;
        bytes[31] = 0xCA;
        bytes
    };

    const RECORD_V4: [u8; RECORD_SIZE] = {
        let mut bytes = RECORD_V3;
        bytes[3] = 0x86; // Kitten with medals [1, 2, 3].
        bytes[28] = 0x84;
        bytes[29] = 0x69;
        bytes[30] = 0x29;
        bytes[31] = 0x71;
        bytes
    };

    #[test]
    fn version_one_layout_and_checksum_are_stable() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let saved = Checkpoint {
            pet: Pet {
                needs: Needs::new(87, 100, 93, 92),
                mood: Mood::Sleepy,
                stage: LifeStage::Baby,
                age_ticks: 8,
                bond: 0x4321,
                asleep: true,
                ..Pet::new(0xDEAD_BEEF)
            },
            generation: 0x7654_3210,
            elapsed_ms: 599_999,
        };
        assert_eq!(saved.encode(), Ok(RECORD));
        assert_eq!(Checkpoint::decode(&RECORD), Ok(saved));
    }

    #[test]
    fn version_two_keeps_the_original_pet_and_partial_tick() {
        let mut saved = Checkpoint::decode(&RECORD).unwrap();
        assert_eq!(saved.pet.progress, Progress::default());
        saved.pet.progress = Progress {
            stars: 682,
            best: 85,
            outfit: 5,
            wish: 3,
            medals: [0; 3],
        };
        assert_eq!(saved.encode(), Ok(RECORD_V2));
        assert_eq!(Checkpoint::decode(&RECORD_V2), Ok(saved));
        saved.pet.progress = Progress::default();
        assert_eq!(saved.encode(), Ok(RECORD));
    }

    #[test]
    fn version_three_changes_only_the_commit_word_and_checksum() {
        let mut saved = Checkpoint::decode(&RECORD_V2).unwrap();
        saved.pet.progress.medals = [1, 2, 3];
        assert_eq!(saved.encode(), Ok(RECORD_V3));
        assert_eq!(Checkpoint::decode(&RECORD_V3), Ok(saved));
        // Another legitimate medal pattern still needs its own checksum.
        let mut damaged = RECORD_V3;
        damaged[3] ^= 1;
        assert_eq!(
            Checkpoint::decode(&damaged),
            Err(CheckpointError::BadChecksum)
        );
    }

    #[test]
    fn switching_species_preserves_the_payload_and_restores_the_original_fox_bytes() {
        let mut saved = Checkpoint::decode(&RECORD_V3).unwrap();
        assert_eq!(saved.pet.species, Species::Fox);
        saved.pet.species = Species::Kitten;
        assert_eq!(saved.encode(), Ok(RECORD_V4));
        assert_eq!(Checkpoint::decode(&RECORD_V4), Ok(saved));
        saved.pet.species = Species::Fox;
        assert_eq!(saved.encode(), Ok(RECORD_V3));
    }

    #[test]
    fn unknown_species_is_rejected_even_with_a_valid_checksum() {
        let mut bytes = RECORD_V4;
        bytes[3] = 0x06;
        let checksum = crc32(&bytes[..28]);
        bytes[28..].copy_from_slice(&checksum.to_le_bytes());
        assert_eq!(
            Checkpoint::decode(&bytes),
            Err(CheckpointError::UnsupportedVersion(0x06))
        );
    }

    #[test]
    fn every_species_and_medal_combination_preserves_full_age_and_generation() {
        for legacy in [RECORD, RECORD_V2] {
            let mut saved = Checkpoint::decode(&legacy).unwrap();
            saved.pet.stage = LifeStage::Adult;
            saved.pet.age_ticks = u32::MAX;
            saved.pet.bond = u16::MAX;
            saved.generation = u32::MAX;
            let before = saved.encode().unwrap();
            for species in Species::ALL {
                saved.pet.species = species;
                for bits in 0u8..64 {
                    saved.pet.progress.medals = [bits & 3, (bits >> 2) & 3, bits >> 4];
                    let encoded = saved.encode().unwrap();
                    let tag = match species {
                        Species::Fox if bits == 0 => legacy[3],
                        Species::Fox => !bits,
                        Species::Kitten => 0xbf - bits,
                    };
                    assert_eq!(encoded[3], tag);
                    assert_eq!(&encoded[4..28], &before[4..28]);
                    assert_eq!(Checkpoint::decode(&encoded), Ok(saved));
                }
            }
            saved.pet.species = Species::Fox;
            saved.pet.progress.medals = [0; 3];
            assert_eq!(saved.encode(), Ok(before));
        }
    }

    #[test]
    fn all_progress_bits_round_trip_individually_and_together() {
        let mut saved = Checkpoint::decode(&RECORD).unwrap();
        for bits in (0..23).map(|bit| 1u32 << bit).chain([0x7f_ffff]) {
            saved.pet.progress = Progress {
                stars: (bits & 1023) as u16,
                best: ((bits >> 10) & 127) as u8,
                outfit: ((bits >> 17) & 7) as u8,
                wish: (bits >> 20) as u8,
                medals: [0; 3],
            };
            let bytes = saved.encode().unwrap();
            assert_eq!(&bytes[..4], &Checkpoint::HEADER_V2);
            assert_eq!(Checkpoint::decode(&bytes), Ok(saved));
        }
    }

    #[test]
    fn out_of_range_progress_cannot_spill_into_other_fields() {
        let mut saved = Checkpoint::decode(&RECORD).unwrap();
        let empty = Progress::default();
        for progress in [
            Progress {
                stars: 1024,
                ..empty
            },
            Progress { best: 128, ..empty },
            Progress { outfit: 8, ..empty },
            Progress { wish: 8, ..empty },
            Progress {
                medals: [4, 0, 0],
                ..empty
            },
            Progress {
                medals: [0, 4, 0],
                ..empty
            },
            Progress {
                medals: [0, 0, 4],
                ..empty
            },
        ] {
            saved.pet.progress = progress;
            assert_eq!(saved.encode(), Err(CheckpointError::InvalidState));
        }
    }

    #[test]
    fn care_and_growth_keep_the_same_progress() {
        for record in [RECORD, RECORD_V2, RECORD_V3, RECORD_V4] {
            let mut saved = Checkpoint::decode(&record).unwrap();
            let progress = saved.pet.progress;
            let species = saved.pet.species;
            saved.pet.wake();
            for _ in saved.pet.age_ticks..ADULT_TICKS {
                for action in [
                    CareAction::Play,
                    CareAction::Feed,
                    CareAction::Clean,
                    CareAction::Rest,
                ] {
                    saved.pet.apply(action);
                }
                saved.pet.advance(1);
                saved.pet.wake();
                assert!(saved.pet.alive);
                assert_eq!(saved.pet.progress, progress);
                assert_eq!(saved.pet.species, species);
                assert_eq!(Checkpoint::decode(&saved.encode().unwrap()), Ok(saved));
            }
            assert_eq!(saved.pet.stage, LifeStage::Adult);
        }
    }

    #[test]
    fn restored_pet_matches_uninterrupted_care_through_death() {
        for seed in 0..3 {
            let mut pet = Pet::new(seed);
            if seed == 0 {
                pet.hatch();
                pet.progress.best = 97;
            }
            for generation in 0..=ADULT_TICKS + 48 {
                let saved = Checkpoint {
                    pet,
                    generation,
                    elapsed_ms: if generation == 0 { 0 } else { TICK_MS - 1 },
                };
                assert_eq!(Checkpoint::decode(&saved.encode().unwrap()), Ok(saved));
                if seed == 1 {
                    pet.apply(CareAction::Rest);
                }
                pet.advance(1);
            }
            assert!(!pet.alive);
        }
    }

    #[test]
    fn corrupt_erased_and_partial_records_are_rejected() {
        for length in 0..RECORD_SIZE {
            assert_eq!(
                Checkpoint::decode(&RECORD[..length]),
                Err(CheckpointError::WrongLength)
            );
        }
        assert_eq!(
            Checkpoint::decode(&[0; RECORD_SIZE + 1]),
            Err(CheckpointError::WrongLength)
        );
        assert_eq!(
            Checkpoint::decode(&[0xFF; RECORD_SIZE]),
            Err(CheckpointError::BadMagic)
        );
        for record in [RECORD, RECORD_V2, RECORD_V3, RECORD_V4] {
            for bit in 0..RECORD_SIZE * 8 {
                let mut damaged = record;
                damaged[bit / 8] ^= 1 << (bit % 8);
                let error = match bit / 8 {
                    0..=2 => CheckpointError::BadMagic,
                    3 if !SPECIES_TAGS.contains(&damaged[3]) => {
                        CheckpointError::UnsupportedVersion(damaged[3])
                    }
                    _ => CheckpointError::BadChecksum,
                };
                assert_eq!(Checkpoint::decode(&damaged), Err(error));
            }
        }
    }

    #[test]
    fn a_valid_checksum_cannot_hide_invalid_fields() {
        let assert_invalid = |mut bytes: [u8; RECORD_SIZE]| {
            let checksum = crc32(&bytes[..28]);
            bytes[28..].copy_from_slice(&checksum.to_le_bytes());
            assert_eq!(
                Checkpoint::decode(&bytes),
                Err(CheckpointError::InvalidState)
            );
        };
        for record in [RECORD, RECORD_V2, RECORD_V3, RECORD_V4] {
            for index in 20..=24 {
                let mut bytes = record;
                bytes[index] = NEED_MAX + 1;
                assert_invalid(bytes);
            }
            let mut bytes = record;
            bytes[16..20].copy_from_slice(&TICK_MS.to_le_bytes());
            assert_invalid(bytes);
        }
        let mut bytes = RECORD;
        bytes[25] |= 0x80;
        assert_invalid(bytes);
        let mut bytes = RECORD;
        bytes[24] = 0; // Cannot remain asleep after death.
        assert_invalid(bytes);
        let mut bytes = Checkpoint {
            pet: Pet::new(7),
            generation: 0,
            elapsed_ms: 0,
        }
        .encode()
        .unwrap();
        bytes[12..16].copy_from_slice(&HATCH_TICKS.to_le_bytes());
        assert_invalid(bytes);
    }

    #[test]
    fn encoding_rejects_inconsistent_derived_state() {
        let egg = Pet::new(0);
        let mut baby = egg;
        baby.hatch();
        for pet in [
            Pet { bond: 1, ..egg },
            Pet {
                asleep: true,
                ..egg
            },
            Pet {
                age_ticks: HATCH_TICKS,
                ..egg
            },
            Pet {
                temperament: Temperament::Playful,
                ..baby
            },
            Pet {
                mood: Mood::Content,
                ..baby
            },
            Pet {
                stage: LifeStage::Adult,
                ..baby
            },
            Pet {
                age_ticks: ADULT_TICKS,
                ..baby
            },
            Pet { health: 0, ..baby },
            Pet {
                alive: false,
                mood: Mood::Sad,
                ..baby
            },
        ] {
            let saved = Checkpoint {
                pet,
                generation: 0,
                elapsed_ms: 0,
            };
            assert_eq!(saved.encode(), Err(CheckpointError::InvalidState));
        }
    }

    #[test]
    fn generation_comparison_wraps_and_rejects_ambiguous_order() {
        let saved = |generation| Checkpoint {
            pet: Pet::new(0),
            generation,
            elapsed_ms: 0,
        };
        assert!(saved(0).is_newer_than(&saved(u32::MAX)));
        assert!(!saved(u32::MAX).is_newer_than(&saved(0)));
        assert!(!saved(0).is_newer_than(&saved(0)));
        assert!(!saved(0).is_newer_than(&saved(1 << 31)));
        assert!(!saved(1 << 31).is_newer_than(&saved(0)));
    }
}
