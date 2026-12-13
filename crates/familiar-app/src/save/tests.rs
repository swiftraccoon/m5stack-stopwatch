extern crate std;

use self::std::{vec, vec::Vec};
use embedded_storage::nor_flash::{
    ErrorType, NorFlashErrorKind, ReadNorFlash, check_erase, check_read, check_write,
};
use familiar_core::{CareAction, Progress, Species};

use super::*;
use crate::TICK_MS;

mod memories;

const EARNED: Progress = Progress {
    stars: 417,
    best: 69,
    outfit: 2,
    wish: 7,
    medals: [0; 3],
};
const TRAILS: Progress = Progress {
    medals: [1, 2, 3],
    ..EARNED
};

#[derive(Clone, Copy)]
enum Fault {
    LosePowerAfter(usize),
    InterruptErase,
    ReadError,
    BadReadback,
}

struct Flash {
    bytes: Vec<u8>,
    capacity: usize,
    // Programming a word twice is forbidden even if the first write stored all ones.
    programmed: Vec<bool>,
    fault: Option<Fault>,
    reads: usize,
    erases: [usize; SECTORS],
}

impl Flash {
    fn blank() -> Self {
        Self {
            bytes: vec![0xff; PARTITION_SIZE],
            capacity: PARTITION_SIZE,
            programmed: vec![false; PARTITION_SIZE / 4],
            fault: None,
            reads: 0,
            erases: [0; SECTORS],
        }
    }
}

impl ErrorType for Flash {
    type Error = NorFlashErrorKind;
}

impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 4;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        check_read(self, offset, bytes.len())?;
        self.reads += 1;
        let start = offset as usize;
        bytes.copy_from_slice(&self.bytes[start..start + bytes.len()]);
        match self.fault {
            Some(Fault::ReadError) => {
                self.fault = None;
                return Err(NorFlashErrorKind::Other);
            }
            Some(Fault::BadReadback) => {
                self.fault = None;
                bytes[0] ^= 1;
            }
            _ => {}
        }
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.capacity
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = SECTOR;

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        check_write(self, offset, bytes.len())?;
        let start = offset as usize;
        let mut count = bytes.len();
        // A power cut can hit either the payload or the commit word.
        if let Some(Fault::LosePowerAfter(left)) = self.fault {
            count = count.min(left);
            self.fault = left.checked_sub(bytes.len()).map(Fault::LosePowerAfter);
        }
        let words = &mut self.programmed[start / 4..(start + count).div_ceil(4)];
        assert!(!words.contains(&true), "overwrote NOR at {start:#x}");
        words.fill(true);
        self.bytes[start..start + count].copy_from_slice(&bytes[..count]);
        if count < bytes.len() {
            return Err(NorFlashErrorKind::Other);
        }
        Ok(())
    }

    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        check_erase(self, from, to)?;
        let start = from as usize;
        assert_eq!(to as usize - start, SECTOR);
        self.erases[start / SECTOR] += 1;
        let interrupted = matches!(self.fault, Some(Fault::InterruptErase));
        let end = if interrupted {
            start + SECTOR / 2
        } else {
            to as usize
        };
        self.bytes[start..end].fill(0xff);
        self.programmed[start / 4..end / 4].fill(false);
        if interrupted {
            self.fault = None;
            return Err(NorFlashErrorKind::Other);
        }
        Ok(())
    }
}

fn fresh() -> (Journal<Flash>, Session) {
    let (mut journal, session) = Journal::open(Flash::blank(), 7).unwrap();
    assert_eq!(journal.latest(), None);
    assert_eq!(journal.update(&session), Ok(true));
    (journal, session)
}

fn idle(
    journal: &mut Journal<Flash>,
    session: &mut Session,
    ms: u64,
) -> Result<bool, Error<NorFlashErrorKind>> {
    session.update(ms, false, false, None);
    journal.update(session)
}

#[test]
fn rapid_care_is_grouped_and_idle_saves_are_spaced_a_minute_apart() {
    let (mut journal, mut session) = fresh();
    for ms in [100, 500, 900] {
        session.update(ms, false, false, Some((116, 116)));
        assert_eq!(idle(&mut journal, &mut session, ms + 50), Ok(false));
    }
    assert_eq!(idle(&mut journal, &mut session, 4_999), Ok(false));
    assert_eq!(idle(&mut journal, &mut session, 5_000), Ok(true));
    assert_eq!(journal.latest().unwrap().pet.bond, 9);
    assert_eq!(idle(&mut journal, &mut session, 64_999), Ok(false));
    assert_eq!(idle(&mut journal, &mut session, 65_000), Ok(true));
    assert_eq!(journal.latest().unwrap().generation, 3);
}

#[test]
fn sleep_and_partial_tick_resume_exactly_once_with_fresh_controls() {
    let (mut journal, mut original) = fresh();
    original.update(TICK_MS - 1_000, false, true, None);
    original.update(TICK_MS - 400, false, true, None);
    assert!(original.pet().asleep);
    assert_eq!(journal.update(&original), Ok(true));
    let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(resumed.pet(), original.pet());
    assert!(!resumed.dimmed());
    assert_eq!(idle(&mut journal, &mut resumed, 399), Ok(false));
    assert_eq!(resumed.pet(), original.pet());
    assert_eq!(idle(&mut journal, &mut resumed, 400), Ok(true));
    original.update(TICK_MS, false, false, None);
    assert_eq!(resumed.pet(), original.pet());
    assert_eq!(journal.latest().unwrap().elapsed_ms, 0);
}

#[test]
fn death_survives_reboot_without_periodic_writes_until_deliberate_hatch() {
    let (mut journal, mut session) = fresh();
    assert_eq!(idle(&mut journal, &mut session, 1_000 * TICK_MS), Ok(true));
    let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
    assert!(!resumed.pet().alive);
    assert_eq!(idle(&mut journal, &mut resumed, 60_000), Ok(false));
    resumed.update(61_000, true, true, None);
    resumed.update(64_000, true, true, None);
    assert!(resumed.pet().alive);
    assert_ne!(resumed.pet().seed, session.pet().seed);
    assert_eq!(journal.update(&resumed), Ok(true));
    assert_eq!(journal.latest().unwrap().pet, *resumed.pet());
}

#[test]
fn legacy_fox_upgrades_only_on_progress_and_keeps_its_last_checkpoint() {
    let (mut journal, mut session) = fresh();
    session.pet.apply(CareAction::Pet);
    session.pet.apply(CareAction::Rest);
    assert_eq!(idle(&mut journal, &mut session, 5_000), Ok(true));
    let legacy = journal.latest().unwrap();
    assert_eq!(legacy.pet.progress, Progress::default());
    let original = legacy.encode().unwrap();
    assert_eq!(&original[..4], b"FAM\x01");
    let (mut journal, mut restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.pet, legacy.pet);
    assert_eq!(journal.update(&restored), Ok(false));

    restored.pet.progress = EARNED;
    assert_eq!(idle(&mut journal, &mut restored, 5_000), Ok(true));
    assert_eq!(
        &journal.flash.bytes[RECORD_SIZE..2 * RECORD_SIZE],
        &original
    );
    assert_eq!(
        &journal.flash.bytes[2 * RECORD_SIZE..2 * RECORD_SIZE + 4],
        b"FAM\x02"
    );
    let (mut journal, mut resumed) = Journal::open(journal.flash, 100).unwrap();
    assert_eq!(resumed.pet, restored.pet);
    assert_eq!(resumed.tick_ms, legacy.elapsed_ms + 5_000);
    assert_eq!(journal.latest().unwrap().generation, legacy.generation + 1);
    resumed.pet.progress.medals = TRAILS.medals;
    assert_eq!(idle(&mut journal, &mut resumed, 5_000), Ok(true));
    let (journal, recovered) = Journal::open(journal.flash, 101).unwrap();
    assert_eq!(recovered.pet, resumed.pet);
    assert_eq!(recovered.tick_ms, legacy.elapsed_ms + 10_000);
    assert_eq!(journal.latest().unwrap().generation, legacy.generation + 2);
    assert_eq!(journal.flash.erases, [0; SECTORS]);
}

#[test]
fn species_changes_use_the_five_second_save_interval_and_resume_with_progress() {
    let (mut journal, mut session) = fresh();
    session.pet.progress = TRAILS;
    assert_eq!(idle(&mut journal, &mut session, 5_000), Ok(true));
    let fox = session.pet;
    session.pet.species = Species::Kitten;
    assert_eq!(idle(&mut journal, &mut session, 9_999), Ok(false));
    assert_eq!(journal.latest().unwrap().pet, fox);
    assert_eq!(idle(&mut journal, &mut session, 10_000), Ok(true));
    let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(resumed.pet, session.pet);
    resumed.pet.species = Species::Fox;
    assert_eq!(idle(&mut journal, &mut resumed, 5_000), Ok(true));
    let (_, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.pet, fox);
}

#[test]
fn interrupted_append_preserves_previous_record_and_never_reuses_a_torn_slot() {
    let versions = [
        (Species::Fox, Progress::default()),
        (Species::Fox, EARNED),
        (Species::Fox, TRAILS),
        (Species::Kitten, Progress::default()),
        (Species::Kitten, TRAILS),
    ];
    for (before_species, before) in versions {
        for (after_species, after) in versions {
            for cut in 0..RECORD_SIZE {
                let (mut journal, mut session) = Journal::open(Flash::blank(), 7).unwrap();
                session.pet.species = before_species;
                session.pet.progress = before;
                assert_eq!(journal.update(&session), Ok(true));
                let previous = journal.latest();
                session.pet.species = after_species;
                session.pet.progress = after;
                journal.flash.fault = Some(Fault::LosePowerAfter(cut));
                assert_eq!(
                    idle(&mut journal, &mut session, 60_000),
                    Err(Error::Flash(NorFlashErrorKind::Other))
                );
                let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
                assert_eq!(journal.latest(), previous, "cut at byte {cut}");
                assert_eq!(resumed.pet, previous.unwrap().pet);
                resumed.pet.species = after_species;
                resumed.pet.progress = after;
                assert_eq!(idle(&mut journal, &mut resumed, 60_000), Ok(true));
                assert_eq!(journal.flash.erases, [0; SECTORS]);
                assert_eq!(journal.latest().unwrap().generation, 2);
                let (_, restored) = Journal::open(journal.flash, 99).unwrap();
                assert_eq!(restored.pet, resumed.pet);
            }
        }
    }
}

#[test]
fn first_save_interrupted_before_commit_can_retry_without_formatting() {
    for (species, progress, header) in [
        (Species::Fox, Progress::default(), *b"FAM\x81"),
        (Species::Fox, EARNED, *b"FAM\x82"),
        // A torn 0xC6 tag can itself be a valid medal tag.
        (Species::Fox, TRAILS, *b"FAM\xC7"),
        // A torn kitten tag can look like a fox (0x86 to 0xC6) or erased flash.
        (Species::Kitten, TRAILS, *b"FAM\xC6"),
        (Species::Kitten, Progress::default(), *b"FAM\xFF"),
    ] {
        for partial_header in [false, true] {
            let (mut journal, mut session) = Journal::open(Flash::blank(), 7).unwrap();
            session.pet.species = species;
            session.pet.progress = progress;
            journal.flash.fault = Some(Fault::LosePowerAfter(RECORD_SIZE - 4));
            assert!(matches!(journal.update(&session), Err(Error::Flash(_))));
            if partial_header {
                // A partial commit can leave even the version byte half programmed.
                journal.flash.write(0, &header).unwrap();
            }
            let (mut journal, resumed) = Journal::open(journal.flash, 99).unwrap();
            assert_eq!(journal.latest(), None);
            assert_eq!(resumed.pet().seed, 99);
            assert_eq!(journal.update(&resumed), Ok(true));
            assert_eq!(journal.flash.erases, [0; SECTORS]);
        }
    }
}

#[test]
fn all_species_and_medal_commit_words_require_the_original_payload_checksum() {
    let mut record = Checkpoint {
        pet: *Session::new(7).pet(),
        generation: 1,
        elapsed_ms: 123_456,
    };
    for species in Species::ALL {
        record.pet.species = species;
        for bits in 0u8..64 {
            record.pet.progress.medals = [bits & 3, (bits >> 2) & 3, bits >> 4];
            let mut bytes = record.encode().unwrap();
            bytes[..4].fill(0xff);
            assert!(interrupted_commit(&bytes));
            bytes[4] ^= 1;
            assert!(!interrupted_commit(&bytes));
        }
    }
}

#[test]
fn older_firmware_sees_kitten_records_as_unsupported_even_after_torn_header_checks() {
    let mut record = fresh().0.latest().unwrap();
    record.pet.species = Species::Kitten;
    for bits in 0u8..64 {
        record.pet.progress.medals = [bits & 3, (bits >> 2) & 3, bits >> 4];
        let bytes = record.encode().unwrap();
        // Versions 1–3 reject unknown FAM tags unless the CRC matches a
        // partially written older header. Recovery still tries all those words.
        assert_eq!(&bytes[..3], b"FAM");
        assert!(!matches!(bytes[3], 1 | 2 | 0xc0..=0xfe));
        assert!(!interrupted_commit(&bytes));
    }
}

// Keep the same pet alive across long wear tests without relying on the
// needs simulation. Every checkpoint still goes through the real NOR writer.
fn append_records(journal: &mut Journal<Flash>, count: usize) {
    let mut saved = journal.latest().unwrap();
    for _ in 0..count {
        saved.generation = saved.generation.wrapping_add(1);
        journal
            .cursor
            .append(&mut journal.flash, saved, journal.cursor.memory)
            .unwrap();
    }
}

#[test]
fn expanding_the_legacy_partition_preserves_both_sectors_until_all_fresh_space_is_used() {
    for fills in [2, 3] {
        let mut flash = Flash::blank();
        flash.capacity = LEGACY_PARTITION_SIZE;
        let (mut journal, mut session) = Journal::open(flash, 7).unwrap();
        session.pet.progress = TRAILS;
        session.pet.species = Species::Kitten;
        assert_eq!(idle(&mut journal, &mut session, TICK_MS + 12_345), Ok(true));
        append_records(&mut journal, fills * SLOTS - 1);
        let last = journal.latest().unwrap();
        let legacy = journal.flash.bytes[..LEGACY_PARTITION_SIZE].to_vec();
        let erases = journal.flash.erases;
        journal.flash.capacity = PARTITION_SIZE;
        let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest(), Some(last));
        assert_eq!(resumed.pet, session.pet);
        assert_eq!(resumed.tick_ms, 12_345);
        assert_eq!(idle(&mut journal, &mut resumed, 60_000), Ok(true));
        assert_eq!(journal.cursor.sector, 2);
        assert_eq!(journal.latest().unwrap().elapsed_ms, 72_345);
        append_records(&mut journal, (SECTORS - 2) * SLOTS - 1);
        assert_eq!(journal.flash.erases, erases);
        assert_eq!(&journal.flash.bytes[..LEGACY_PARTITION_SIZE], legacy);
        let (journal, resumed) = Journal::open(journal.flash, 98).unwrap();
        assert_eq!(resumed.pet, session.pet);
        assert_eq!(resumed.tick_ms, 72_345);
        assert_eq!(journal.cursor.sector, SECTORS - 1);
    }
}

#[test]
fn rotation_distributes_erases_evenly_after_the_first_fill() {
    let (mut journal, _) = fresh();
    append_records(&mut journal, SECTORS * SLOTS - 1);
    assert_eq!(journal.flash.erases, [0; SECTORS]);
    for cycle in 1..=2 {
        append_records(&mut journal, SECTORS * SLOTS);
        assert_eq!(journal.flash.erases, [cycle; SECTORS]);
        let last = journal.latest();
        (journal, _) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest(), last);
    }
}

#[test]
fn losing_power_on_the_first_write_in_an_added_sector_keeps_the_legacy_pet() {
    for cut in 0..RECORD_SIZE {
        let (mut journal, mut session) = fresh();
        append_records(&mut journal, 2 * SLOTS - 1);
        let last = journal.latest().unwrap();
        journal.flash.fault = Some(Fault::LosePowerAfter(cut));
        assert!(matches!(
            idle(&mut journal, &mut session, 60_000),
            Err(Error::Flash(_))
        ));
        let (mut journal, mut session) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest(), Some(last));
        assert_eq!(idle(&mut journal, &mut session, 60_000), Ok(true));
        assert_eq!(journal.flash.erases, [0; SECTORS]);
        let (journal, _) = Journal::open(journal.flash, 100).unwrap();
        assert_eq!(journal.latest().unwrap().generation, last.generation + 1);
    }
}

#[test]
fn repeated_power_failures_at_wraparound_preserve_the_last_good_sector() {
    let (mut journal, _) = fresh();
    append_records(&mut journal, SECTORS * SLOTS - 1);
    let last = journal.latest().unwrap();
    let pending = Checkpoint {
        generation: last.generation + 1,
        ..last
    };
    for cut in [1, 3, 4, 19] {
        journal.flash.fault = Some(Fault::LosePowerAfter(cut));
        assert!(matches!(
            journal
                .cursor
                .append(&mut journal.flash, pending, journal.cursor.memory),
            Err(Error::Flash(_))
        ));
        (journal, _) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest(), Some(last));
    }
    append_records(&mut journal, 1);
    assert_eq!(journal.flash.erases[0], 1);
    let (journal, _) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest(), Some(pending));
}

#[test]
fn interrupted_rotation_erases_only_the_older_sector() {
    for capacity in [LEGACY_PARTITION_SIZE, PARTITION_SIZE] {
        let mut flash = Flash::blank();
        flash.capacity = capacity;
        let (mut journal, mut session) = Journal::open(flash, 7).unwrap();
        assert_eq!(journal.update(&session), Ok(true));
        append_records(&mut journal, capacity / RECORD_SIZE - 1);
        let last = journal.latest().unwrap();
        journal.flash.fault = Some(Fault::InterruptErase);
        assert!(matches!(
            idle(&mut journal, &mut session, 60_000),
            Err(Error::Flash(_))
        ));
        let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest(), Some(last));
        assert_eq!(idle(&mut journal, &mut resumed, 60_000), Ok(true));
        assert_eq!(journal.flash.erases[0], 2);
        assert_eq!(journal.flash.erases[1..], [0; SECTORS - 1]);
        let (journal, _) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(journal.latest().unwrap().generation, last.generation + 1);
    }
}

#[test]
fn wrapped_generation_wins_until_its_checksum_is_damaged() {
    let mut flash = Flash::blank();
    let previous = Checkpoint {
        pet: *Session::new(7).pet(),
        generation: u32::MAX,
        elapsed_ms: 0,
    };
    flash.write(0, &previous.encode().unwrap()).unwrap();
    let (mut journal, mut session) = Journal::open(flash, 99).unwrap();
    assert_eq!(idle(&mut journal, &mut session, 60_000), Ok(true));
    let (mut journal, _) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest().unwrap().generation, 0);
    journal.flash.bytes[2 * RECORD_SIZE - 1] ^= 1;
    let (mut journal, mut resumed) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest(), Some(previous));
    assert_eq!(idle(&mut journal, &mut resumed, 60_000), Ok(true));
    assert_eq!(journal.flash.erases, [0; SECTORS]);
}

#[test]
fn a_single_sector_cannot_support_rotation_and_is_rejected_before_io() {
    let mut flash = Flash::blank();
    flash.capacity = SECTOR;
    assert!(matches!(Journal::open(&mut flash, 7), Err(Error::Geometry)));
    assert_eq!(flash.reads, 0);
    assert_eq!(flash.erases, [0; SECTORS]);
    assert!(!flash.programmed.contains(&true));
}

#[test]
fn foreign_data_and_newer_formats_are_left_untouched() {
    for (mut flash, offset, header) in [
        (Flash::blank(), 0, *b"DATA"),
        (fresh().0.flash, SECTOR as u32, *b"FAM\x03"),
        (fresh().0.flash, LEGACY_PARTITION_SIZE as u32, *b"DATA"),
        (fresh().0.flash, LEGACY_PARTITION_SIZE as u32 + 4, *b"DATA"),
        (fresh().0.flash, (PARTITION_SIZE - 4) as u32, *b"DATA"),
        (
            fresh().0.flash,
            (PARTITION_SIZE - RECORD_SIZE) as u32,
            *b"FAM\x03",
        ),
    ] {
        flash.write(offset, &header).unwrap();
        let before = flash.bytes.clone();
        assert!(matches!(
            Journal::open(&mut flash, 7),
            Err(Error::ForeignData)
        ));
        assert_eq!(flash.bytes, before);
        assert_eq!(flash.erases, [0; SECTORS]);
    }
}

#[test]
fn a_known_payload_cannot_override_an_impossible_commit_word() {
    let (journal, _) = fresh();
    let mut record = journal.latest().unwrap();
    let mut flash = journal.flash;
    record.pet.progress = EARNED;
    let mut bytes = record.encode().unwrap();
    // Tag 0x04 cleared bits that a torn write of version 1 or 2 would leave set.
    bytes[3] = 4;
    flash.write(RECORD_SIZE as u32, &bytes).unwrap();
    let before = flash.bytes.clone();
    assert!(matches!(
        Journal::open(&mut flash, 99),
        Err(Error::ForeignData)
    ));
    assert_eq!(flash.bytes, before);
}

#[test]
fn transient_read_error_at_boot_never_starts_a_replacement_pet() {
    let (mut journal, session) = fresh();
    journal.flash.fault = Some(Fault::ReadError);
    assert!(matches!(
        Journal::open(&mut journal.flash, 99),
        Err(Error::Flash(NorFlashErrorKind::Other))
    ));
    let (_, resumed) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(resumed.pet(), session.pet());
}

#[test]
fn verification_failure_backs_off_then_rescans_before_appending() {
    for (fault, expected) in [
        (Fault::BadReadback, Error::Verification),
        (Fault::ReadError, Error::Flash(NorFlashErrorKind::Other)),
    ] {
        let (mut journal, mut session) = fresh();
        let previous = journal.latest();
        journal.flash.fault = Some(fault);
        assert_eq!(idle(&mut journal, &mut session, 60_000), Err(expected));
        assert_eq!(journal.latest(), previous);
        let reads = journal.flash.reads;
        assert_eq!(idle(&mut journal, &mut session, 119_999), Ok(false));
        assert_eq!(journal.flash.reads, reads);
        journal.flash.fault = Some(Fault::ReadError);
        assert!(matches!(
            idle(&mut journal, &mut session, 120_000),
            Err(Error::Flash(_))
        ));
        assert_eq!(idle(&mut journal, &mut session, 179_999), Ok(false));
        assert_eq!(idle(&mut journal, &mut session, 180_000), Ok(true));
        // Generation two made it to flash despite the failed readback.
        let saved = journal.latest().unwrap();
        assert_eq!(saved.generation, 3);
        assert_eq!(saved.elapsed_ms, 180_000);
    }
}

#[test]
fn failed_first_payload_can_retry_in_the_same_session() {
    for cut in 1..RECORD_SIZE - 4 {
        let (mut journal, mut session) = Journal::open(Flash::blank(), 8).unwrap();
        journal.flash.fault = Some(Fault::LosePowerAfter(cut));
        assert!(matches!(journal.update(&session), Err(Error::Flash(_))));
        assert!(matches!(
            Journal::open(&mut journal.flash, 12),
            Err(Error::ForeignData)
        ));
        assert_eq!(idle(&mut journal, &mut session, 60_000), Ok(true));
        assert_eq!(journal.latest().unwrap().generation, 1);
        assert_eq!(journal.flash.erases, [0; SECTORS]);
        let (_, restored) = Journal::open(journal.flash, 12).unwrap();
        assert_eq!(restored.pet, session.pet);
    }
}

#[test]
fn a_verified_final_save_clears_the_warning_without_another_write() {
    let (mut journal, mut session) = fresh();
    let end = 1_000 * TICK_MS;
    journal.flash.fault = Some(Fault::ReadError);
    assert!(matches!(
        idle(&mut journal, &mut session, end),
        Err(Error::Flash(_))
    ));
    assert!(!session.pet.alive);
    assert_eq!(idle(&mut journal, &mut session, end + 60_000), Ok(true));
    assert_eq!(journal.latest().unwrap().generation, 2);
    assert_eq!(idle(&mut journal, &mut session, end + 120_000), Ok(false));
}
