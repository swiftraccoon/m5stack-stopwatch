extern crate std;

use self::std::{vec, vec::Vec};
use super::*;
use familiar_core::Species;

const FIRST: [u8; 16] = [1, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const SECOND: [u8; 16] = [1, 1, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

enum Fault {
    CutAfter(usize),
    BadReadback,
    Unreadable,
}

struct Flash {
    sectors: Vec<[u8; SECTOR]>,
    writes: [usize; SECTORS],
    fault: Option<Fault>,
}

impl Flash {
    fn blank() -> Self {
        Self {
            sectors: vec![[0xff; SECTOR]; SECTORS],
            writes: [0; SECTORS],
            fault: None,
        }
    }

    fn provisioned() -> Self {
        let mut flash = Self::blank();
        flash.sectors[factory::SECTOR_INDEX][..factory::MARKER.len()]
            .copy_from_slice(&factory::MARKER);
        flash
    }
}

impl EncryptedSectors for Flash {
    type Error = ();

    fn read(&mut self, index: usize, bytes: &mut [u8; SECTOR]) -> Result<(), ()> {
        bytes.copy_from_slice(&self.sectors[index]);
        match self.fault {
            Some(Fault::Unreadable) => {
                self.fault = None;
                return Err(());
            }
            Some(Fault::BadReadback) => {
                self.fault = None;
                bytes[SECTOR / 2] ^= 1;
            }
            _ => {}
        }
        Ok(())
    }

    fn replace(&mut self, index: usize, bytes: &[u8; SECTOR]) -> Result<(), ()> {
        self.writes[index] += 1;
        let sector = &mut self.sectors[index];
        // An erased ciphertext sector has no predictable plaintext value.
        sector.fill(0x69);
        if let Some(Fault::CutAfter(n)) = self.fault {
            self.fault = None;
            sector[..n].copy_from_slice(&bytes[..n]);
            return Err(());
        }
        sector.copy_from_slice(bytes);
        Ok(())
    }
}

fn fresh() -> (EncryptedJournal<Flash>, Session) {
    let (mut journal, mut session) = EncryptedJournal::open(Flash::provisioned(), 7).unwrap();
    assert!(journal.writable());
    assert_eq!(journal.latest(), None);
    assert_eq!(journal.flash.writes, [0; SECTORS]);
    session.load_memory(FIRST);
    assert_eq!(journal.update(&session), Ok(true));
    assert_eq!(journal.latest().unwrap().generation, 1);
    (journal, session)
}

#[test]
fn throttles_new_pets_ticks_and_memory_changes_even_across_restart() {
    let (journal, _) = fresh();
    let (mut journal, mut session) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert_eq!(session.pet.seed, 7);
    assert_eq!(session.memory_bytes(), FIRST);
    session.load_memory(SECOND);
    session.now_ms = INTERVAL_MS - 1;
    assert_eq!(journal.update(&session), Ok(false));
    session.now_ms += 1;
    assert_eq!(journal.update(&session), Ok(true));
    session.now_ms += INTERVAL_MS;
    assert_eq!(journal.update(&session), Ok(false));

    session.tick_ms = 1;
    assert_eq!(journal.update(&session), Ok(true));
    session.update(session.now_ms + 100, false, false, None);
    assert_eq!(journal.update(&session), Ok(false));
    let (journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert_eq!(restored.memory_bytes(), SECOND);
    assert_eq!(restored.tick_ms, 1);
    assert_eq!(journal.latest().unwrap().generation, 3);

    let (mut journal, _) = EncryptedJournal::open(journal.flash, 42).unwrap();
    let mut replacement = Session::new(99);
    replacement.now_ms = 5_000;
    assert_eq!(journal.update(&replacement), Ok(false));
    replacement.now_ms = INTERVAL_MS;
    assert_eq!(journal.update(&replacement), Ok(true));
    let (_, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert_eq!(restored.pet.seed, 99);
    assert_eq!(restored.memory_bytes(), memory::EMPTY);
}

#[test]
fn each_sector_takes_one_write_per_rotation_including_generation_wrap() {
    let mut flash = Flash::blank();
    let mut checkpoint = next_checkpoint(None, &Session::new(7));
    checkpoint.generation = u32::MAX;
    Snapshot {
        checkpoint,
        memory: FIRST,
    }
    .write(&mut flash)
    .unwrap();
    let (mut journal, mut session) = EncryptedJournal::open(flash, 42).unwrap();
    for step in 1..2 * SECTORS {
        session.now_ms = step as u64 * INTERVAL_MS;
        session.tick_ms = step as u32;
        assert_eq!(journal.update(&session), Ok(true));
        assert_eq!(journal.latest().unwrap().generation, step as u32 - 1);
        let (reopened, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert_eq!(restored.tick_ms, session.tick_ms);
        assert_eq!(restored.memory_bytes(), FIRST);
        journal = reopened;
    }
    assert_eq!(journal.flash.writes, [2; SECTORS]);
}

#[test]
fn interrupted_replacement_never_splits_pet_from_memory() {
    for cut in (0..=PAYLOAD).chain([SECTOR / 2]).chain(CHECKSUM..SECTOR) {
        let (mut journal, mut session) = fresh();
        let previous = journal.latest();
        session.pet.species = Species::Kitten;
        session.load_memory(SECOND);
        session.now_ms = INTERVAL_MS;
        journal.flash.fault = Some(Fault::CutAfter(cut));
        assert_eq!(journal.update(&session), Err(Error::Flash(())));
        assert_eq!(journal.latest(), previous);
        let (mut journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert_eq!(journal.latest(), previous, "cut after {cut} bytes");
        assert_eq!(restored.pet.species, Species::Fox);
        assert_eq!(restored.memory_bytes(), FIRST);
        assert!(journal.writable(), "cut after {cut} bytes blocked rotation");
        assert_eq!(journal.update(&session), Ok(true));
        let (_, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert_eq!(restored.pet.species, Species::Kitten);
        assert_eq!(restored.memory_bytes(), SECOND);
    }
}

#[test]
fn failed_verification_rechecks_the_target_before_another_erase() {
    for fault in [
        Fault::BadReadback,
        Fault::Unreadable,
        Fault::CutAfter(SECTOR),
    ] {
        let (mut journal, mut session) = fresh();
        let previous = journal.latest();
        session.now_ms = INTERVAL_MS;
        session.load_memory(SECOND);
        let expected = if matches!(fault, Fault::BadReadback) {
            Error::Verification
        } else {
            Error::Flash(())
        };
        journal.flash.fault = Some(fault);
        assert_eq!(journal.update(&session), Err(expected));
        assert_eq!(journal.latest(), previous);
        session.now_ms += INTERVAL_MS - 1;
        assert_eq!(journal.update(&session), Ok(false));
        session.now_ms += 1;
        assert_eq!(journal.update(&session), Ok(true));
        assert_eq!(journal.latest().unwrap().generation, 2);
        assert_eq!(journal.flash.writes.iter().sum::<usize>(), 2);
    }
}

#[test]
fn unrecognized_data_never_authorizes_a_write() {
    let mut flash = Flash::blank();
    flash.fault = Some(Fault::Unreadable);
    assert!(matches!(
        EncryptedJournal::open(flash, 7),
        Err(Error::Flash(()))
    ));
    for cut in [0, 1, 12, PAYLOAD, SECTOR - 1] {
        let mut flash = Flash::blank();
        flash.fault = Some(Fault::CutAfter(cut));
        let (mut journal, session) = EncryptedJournal::open(flash, 7).unwrap();
        assert_eq!(journal.update(&session), Err(Error::Flash(())));
        assert!(matches!(
            EncryptedJournal::open(journal.flash, 42),
            Err(Error::ForeignData)
        ));
    }
}

#[test]
fn unknown_and_future_formats_allow_only_read_only_recovery() {
    for (offset, value) in [(0, 0), (3, 3), (7, 6), (MEMORY_START, 2), (INTENT, 0)] {
        let (mut journal, mut session) = fresh();
        session.load_memory(SECOND);
        session.now_ms = INTERVAL_MS;
        assert_eq!(journal.update(&session), Ok(true));
        let bytes = &mut journal.flash.sectors[0];
        bytes[offset] = value;
        let checksum = crc32(&bytes[..PAYLOAD]);
        bytes[CHECKSUM..SECTOR - 4].copy_from_slice(&checksum.to_le_bytes());
        let (mut journal, mut restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert!(!journal.writable());
        assert_eq!(restored.memory_bytes(), SECOND);
        restored.now_ms = INTERVAL_MS;
        assert_eq!(journal.update(&restored), Err(Error::ForeignData));
        assert_eq!(journal.flash.writes.iter().sum::<usize>(), 2);
    }
}

#[test]
fn retry_preserves_a_complete_save_and_records_care_during_backoff() {
    for (cut, expected_generation) in [(13, 2), (SECTOR, 3)] {
        let (mut journal, mut session) = fresh();
        journal.flash.fault = Some(Fault::CutAfter(cut));
        session.now_ms = INTERVAL_MS;
        session.load_memory(SECOND);
        assert_eq!(journal.update(&session), Err(Error::Flash(())));
        session.pet.species = Species::Kitten;
        session.now_ms += INTERVAL_MS;
        assert_eq!(journal.update(&session), Ok(true));
        let (journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert_eq!(journal.latest().unwrap().generation, expected_generation);
        assert_eq!(restored.pet.species, Species::Kitten);
        assert_eq!(restored.memory_bytes(), SECOND);
        assert_eq!(journal.flash.writes[0], 1);
    }
}

#[test]
fn death_stops_periodic_writes_and_a_new_pet_starts_without_memories() {
    let (mut journal, mut session) = fresh();
    session.update(1_000 * crate::TICK_MS, false, false, None);
    assert!(!session.pet.alive);
    assert_eq!(journal.update(&session), Ok(true));
    let (mut journal, mut restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
    restored.update(INTERVAL_MS + 1_000, false, false, None);
    assert_eq!(journal.update(&restored), Ok(false));
    restored.update(INTERVAL_MS + 2_000, true, true, None);
    restored.update(INTERVAL_MS + 5_000, true, true, None);
    assert!(restored.pet.alive);
    assert_eq!(journal.update(&restored), Ok(true));
    let (journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert_eq!(journal.latest().unwrap().generation, 3);
    assert_eq!(restored.memory_bytes(), memory::EMPTY);
}

#[test]
fn changed_memory_or_padding_fails_verification_after_a_complete_write() {
    for offset in [MEMORY_START + 4, SECTOR / 2, CHECKSUM, SECTOR - 1] {
        let (mut journal, mut session) = fresh();
        session.load_memory(SECOND);
        session.now_ms = INTERVAL_MS;
        assert_eq!(journal.update(&session), Ok(true));
        journal.flash.sectors[1][offset] ^= 1;
        let (journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert_eq!(journal.latest().unwrap().generation, 1);
        assert_eq!(restored.memory_bytes(), FIRST);
    }
}

#[test]
fn factory_guard_recovers_an_interruption_during_the_first_save() {
    for cut in (0..=PAYLOAD).chain(CHECKSUM..SECTOR) {
        let (mut journal, session) = EncryptedJournal::open(Flash::provisioned(), 7).unwrap();
        journal.flash.fault = Some(Fault::CutAfter(cut));
        assert_eq!(journal.update(&session), Err(Error::Flash(())));
        let (mut journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert!(journal.writable());
        assert_eq!(journal.latest(), None);
        assert_eq!(restored.pet.seed, 42);
        assert_eq!(journal.update(&restored), Ok(true));
        assert_eq!(journal.flash.writes[0], 2);
        assert_eq!(journal.flash.writes[factory::SECTOR_INDEX], 0);
    }
}

#[test]
fn reservation_survives_replacing_the_factory_guard_and_wrapping() {
    let (mut journal, mut session) = fresh();
    for index in 1..=SECTORS {
        session.tick_ms = index as u32;
        session.now_ms += INTERVAL_MS;
        if index >= SECTORS - 1 {
            let previous = journal.latest();
            journal.flash.fault = Some(Fault::CutAfter(0));
            assert_eq!(journal.update(&session), Err(Error::Flash(())));
            (journal, _) = EncryptedJournal::open(journal.flash, 42).unwrap();
            assert_eq!(journal.latest(), previous);
            assert!(journal.writable());
        }
        assert_eq!(journal.update(&session), Ok(true));
    }
    assert_eq!(journal.latest().unwrap().generation, SECTORS as u32 + 1);
}

#[test]
fn only_the_reserved_sector_can_recover_and_future_formats_remain_protected() {
    for index in [0, 1, 2, SECTORS - 1] {
        let mut flash = Flash::provisioned();
        flash.sectors[index].fill(0x69);
        let result = EncryptedJournal::open(flash, 7);
        if index == 0 {
            assert!(result.unwrap().0.writable());
        } else {
            assert!(matches!(result, Err(Error::ForeignData)));
        }
    }
    for (index, prefix) in [(1, b"FAM\x01"), (1, b"FES\x03"), (2, b"????")] {
        let (mut journal, _) = fresh();
        let bytes = &mut journal.flash.sectors[index];
        bytes[..4].copy_from_slice(prefix);
        bytes[4..7].copy_from_slice(b"FAM");
        let (journal, _) = EncryptedJournal::open(journal.flash, 42).unwrap();
        assert!(!journal.writable());
    }
}

#[test]
fn legacy_checkpoint_has_no_authority_over_an_unidentified_sector() {
    let (mut journal, _) = fresh();
    let bytes = &mut journal.flash.sectors[0];
    bytes[..4].copy_from_slice(&LEGACY);
    bytes[INTENT..PAYLOAD].fill(0xff);
    let checksum = crc32(&bytes[..INTENT]);
    bytes[CHECKSUM..SECTOR - 4].copy_from_slice(&checksum.to_le_bytes());
    let (mut journal, restored) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert!(journal.writable());
    assert_eq!(restored.memory_bytes(), FIRST);
    journal.flash.sectors[1].fill(0x69);
    let (journal, _) = EncryptedJournal::open(journal.flash, 42).unwrap();
    assert!(!journal.writable());
}
