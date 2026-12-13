use super::*;

const FIRST: [u8; 16] = [1, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const SECOND: [u8; 16] = [1, 1, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn remembered(capacity: usize) -> (Journal<Flash>, Session) {
    let mut flash = Flash::blank();
    flash.capacity = capacity;
    let (mut journal, mut session) = Journal::open(flash, 7).unwrap();
    session.load_memory(FIRST);
    assert_eq!(session.memory_bytes(), FIRST);
    assert_eq!(journal.update(&session), Ok(true));
    assert_eq!(journal.cursor.used[0], 2);
    (journal, session)
}

#[test]
fn memory_only_changes_share_the_care_interval_and_skip_redundant_copies() {
    let (mut journal, mut session) = fresh();
    session.load_memory(FIRST);
    session.now_ms = 4_999;
    assert_eq!(journal.update(&session), Ok(false));
    session.load_memory(SECOND);
    session.now_ms = 5_000;
    assert_eq!(journal.update(&session), Ok(true));
    assert_eq!(journal.cursor.used[0], 3);
    session.now_ms = 64_999;
    assert_eq!(journal.update(&session), Ok(false));
    session.now_ms = 65_000;
    assert_eq!(journal.update(&session), Ok(true));
    assert_eq!(journal.cursor.used[0], 4);

    let (mut journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.memory_bytes(), SECOND);
    assert_eq!(journal.update(&restored), Ok(false));
    assert_eq!(journal.latest().unwrap().generation, 3);
    assert_eq!(journal.flash.erases, [0; SECTORS]);
}

#[test]
fn clearing_and_rehatching_never_resurrect_an_earlier_memory() {
    for seed in [7, 8] {
        let (mut journal, _) = remembered(PARTITION_SIZE);
        let mut empty = Session::new(seed);
        empty.now_ms = 5_000;
        assert_eq!(journal.update(&empty), Ok(true));
        // A new seed implicitly starts empty. The same seed needs a clear.
        assert_eq!(journal.cursor.used[0], if seed == 7 { 4 } else { 3 });
        let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(restored.pet(), empty.pet());
        assert_eq!(restored.memory_bytes(), memory::EMPTY);
        assert_eq!(journal.latest().unwrap().generation, 2);
    }
}

#[test]
fn a_cut_at_any_byte_of_a_pair_preserves_the_previous_pet_and_memory() {
    for used in [2, SLOTS - 1, SLOTS] {
        for cut in 0..2 * RECORD_SIZE {
            let (mut journal, mut session) = remembered(LEGACY_PARTITION_SIZE);
            append_records(&mut journal, used - 2);
            let previous = journal.latest();
            session.load_memory(SECOND);
            session.pet.species = Species::Kitten;
            session.now_ms = 5_000;
            journal.flash.fault = Some(Fault::LosePowerAfter(cut));
            assert!(matches!(journal.update(&session), Err(Error::Flash(_))));

            let (mut journal, mut restored) = Journal::open(journal.flash, 99).unwrap();
            assert_eq!(
                journal.latest(),
                previous,
                "cut at {cut} after {used} slots"
            );
            assert_eq!(restored.memory_bytes(), FIRST);
            // Retry the same generation without the abandoned change.
            restored.now_ms = 60_000;
            assert_eq!(journal.update(&restored), Ok(true));
            let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
            assert_eq!(
                journal.latest().unwrap().generation,
                previous.unwrap().generation + 1
            );
            assert_eq!(restored.memory_bytes(), FIRST);
            assert_eq!(restored.pet().species, Species::Fox);
        }
    }
}

#[test]
fn a_failed_memory_readback_prevents_publication_and_can_retry() {
    let (mut journal, mut session) = remembered(PARTITION_SIZE);
    session.load_memory(SECOND);
    session.now_ms = 5_000;
    journal.flash.fault = Some(Fault::BadReadback);
    assert_eq!(journal.update(&session), Err(Error::Verification));
    let (_, restored) = Journal::open(&mut journal.flash, 99).unwrap();
    assert_eq!(restored.memory_bytes(), FIRST);
    session.now_ms = 64_999;
    assert_eq!(journal.update(&session), Ok(false));
    session.now_ms = 65_000;
    assert_eq!(journal.update(&session), Ok(true));
    let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest().unwrap().generation, 2);
    assert_eq!(restored.memory_bytes(), SECOND);
}

#[test]
fn each_sector_keeps_one_copy_across_multiple_erase_cycles() {
    for capacity in [LEGACY_PARTITION_SIZE, PARTITION_SIZE] {
        let (mut journal, _) = remembered(capacity);
        let sectors = capacity / SECTOR;
        for cycle in 0..=2 {
            let count = sectors * (SLOTS - 1) - usize::from(cycle == 0);
            append_records(&mut journal, count);
            let previous = journal.latest();
            let (reopened, session) = Journal::open(journal.flash, 99).unwrap();
            journal = reopened;
            assert_eq!(journal.latest(), previous);
            assert_eq!(session.memory_bytes(), FIRST);
            assert!(
                journal.cursor.used[..sectors]
                    .iter()
                    .all(|&used| used == SLOTS)
            );
            assert!(journal.flash.erases[..sectors].iter().all(|&n| n == cycle));
        }
    }
}

#[test]
fn interrupted_erase_cannot_remove_the_only_memory_copy() {
    let (mut journal, _) = remembered(LEGACY_PARTITION_SIZE);
    append_records(&mut journal, 2 * (SLOTS - 1) - 1);
    let last = journal.latest();
    journal.flash.fault = Some(Fault::InterruptErase);
    let mut session = Session::new(8);
    session.load_memory(SECOND);
    assert!(matches!(journal.update(&session), Err(Error::Flash(_))));
    let (mut journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest(), last);
    assert_eq!(restored.memory_bytes(), FIRST);
    assert_eq!(journal.update(&session), Ok(true));
    let (_, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.pet(), session.pet());
    assert_eq!(restored.memory_bytes(), SECOND);
}

#[test]
fn generation_wrap_and_bad_pet_checksums_select_the_matching_memory() {
    let (mut journal, mut session) = Journal::open(Flash::blank(), 7).unwrap();
    let previous = Checkpoint {
        pet: *session.pet(),
        generation: u32::MAX,
        elapsed_ms: 0,
    };
    journal
        .cursor
        .append(&mut journal.flash, previous, FIRST)
        .unwrap();
    session.load_memory(SECOND);
    session.now_ms = 5_000;
    assert_eq!(journal.update(&session), Ok(true));
    let (mut journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest().unwrap().generation, 0);
    assert_eq!(restored.memory_bytes(), SECOND);
    // Leave the second memory intact and damage only its paired pet.
    journal.flash.bytes[3 * RECORD_SIZE - 1] ^= 1;
    let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest(), Some(previous));
    assert_eq!(restored.memory_bytes(), FIRST);
}

#[test]
fn late_corruption_of_a_sectors_only_pet_recovers_the_previous_sector() {
    let (mut journal, _) = remembered(LEGACY_PARTITION_SIZE);
    append_records(&mut journal, SLOTS - 2);
    let previous = journal.latest();
    assert_eq!(journal.update(&Session::new(8)), Ok(true));
    journal.flash.bytes[SECTOR + RECORD_SIZE - 1] ^= 1;
    let (mut journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(journal.latest(), previous);
    assert_eq!(restored.memory_bytes(), FIRST);
    assert_eq!(journal.update(&Session::new(9)), Ok(true));
    let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.pet.seed, 9);
    assert_eq!(restored.memory_bytes(), memory::EMPTY);
    assert_eq!(journal.flash.erases, [0; SECTORS]);
}

#[test]
fn rejected_memory_cannot_trigger_writes_after_death() {
    let (mut journal, mut session) = remembered(PARTITION_SIZE);
    assert_eq!(idle(&mut journal, &mut session, 1_000 * TICK_MS), Ok(true));
    let mut previous = journal.latest().unwrap();
    assert!(!previous.pet.alive);
    previous.generation += 1;
    let mut invalid = FIRST;
    invalid[4] = u8::MAX;
    journal
        .cursor
        .append(&mut journal.flash, previous, invalid)
        .unwrap();
    let (mut journal, mut restored) = Journal::open(journal.flash, 99).unwrap();
    assert_eq!(restored.memory_bytes(), memory::EMPTY);
    assert_eq!(idle(&mut journal, &mut restored, 60_000), Ok(false));
    assert_eq!(journal.latest(), Some(previous));
}

#[test]
fn a_memory_requires_a_valid_checksum_and_an_adjacent_matching_pet() {
    for mismatch in ["checksum", "generation", "seed", "gap"] {
        let (mut journal, _) = fresh();
        let mut pet = journal.latest().unwrap();
        if mismatch == "generation" {
            pet.generation += 1;
        }
        if mismatch == "seed" {
            pet.pet = *Session::new(8).pet();
        }
        let mut bytes = memory::encode(&pet.encode().unwrap(), FIRST);
        if mismatch == "checksum" {
            bytes[20] ^= 1;
        }
        let offset = if mismatch == "gap" { 2 } else { 1 } * RECORD_SIZE;
        journal.flash.write(offset as u32, &bytes).unwrap();
        let (_, restored) = Journal::open(journal.flash, 99).unwrap();
        assert_eq!(restored.memory_bytes(), memory::EMPTY, "{mismatch}");
    }
}

#[test]
fn memory_tag_is_unsupported_by_legacy_readers_and_cannot_mask_foreign_data() {
    let (mut journal, _) = fresh();
    let pet = journal.latest().unwrap();
    let mut memory = memory::encode(&pet.encode().unwrap(), FIRST);
    assert_eq!(
        Checkpoint::decode(&memory),
        Err(CheckpointError::UnsupportedVersion(5))
    );
    assert!(!interrupted_commit(&memory));
    // Partial programming can leave any intended zero set, including a tag
    // that would otherwise belong to a kitten or a future firmware version.
    for tag in [0x07, 0x85, 0xc5, 0xff] {
        memory[3] = tag;
        assert!(interrupted_commit(&memory));
    }
    // This tag clears a required bit, so its CRC cannot prove ownership.
    memory[3] = 0x04;
    journal.flash.write(RECORD_SIZE as u32, &memory).unwrap();
    assert!(matches!(
        Journal::open(&mut journal.flash, 99),
        Err(Error::ForeignData)
    ));
    assert_eq!(journal.flash.erases, [0; SECTORS]);
}

#[test]
fn future_memory_schema_resumes_the_pet_without_downgrading_the_journal() {
    for capacity in [LEGACY_PARTITION_SIZE, PARTITION_SIZE] {
        let (mut journal, _) = remembered(capacity);
        let mut pet = journal.latest().unwrap();
        pet.generation += 1;
        let mut future = SECOND;
        future[0] = 2;
        journal
            .cursor
            .append(&mut journal.flash, pet, future)
            .unwrap();
        let before = journal.flash.bytes.clone();
        let (mut journal, mut restored) = Journal::open(journal.flash, 99).unwrap();
        assert!(!journal.writable());
        assert_eq!(journal.latest(), Some(pet));
        assert_eq!(restored.pet(), &pet.pet);
        assert_eq!(restored.memory_bytes(), memory::EMPTY);
        for ms in [5_000, 60_000, TICK_MS] {
            assert_eq!(
                idle(&mut journal, &mut restored, ms),
                Err(Error::ForeignData)
            );
        }
        assert_eq!(journal.flash.bytes, before);
        assert_eq!(journal.flash.erases, [0; SECTORS]);
    }
}

#[test]
fn an_older_future_memory_still_prevents_rotation_and_retry_writes() {
    let (mut journal, mut session) = fresh();
    let mut future = FIRST;
    future[0] = 2;
    let mut checkpoint = journal.latest().unwrap();
    checkpoint.generation += 1;
    journal
        .cursor
        .append(&mut journal.flash, checkpoint, future)
        .unwrap();
    checkpoint.generation += 1;
    journal
        .cursor
        .append(&mut journal.flash, checkpoint, SECOND)
        .unwrap();
    let before = journal.flash.bytes.clone();
    journal.retry = Some(60_000);
    assert_eq!(
        idle(&mut journal, &mut session, 60_000),
        Err(Error::ForeignData)
    );
    assert!(!journal.writable());
    let (journal, restored) = Journal::open(journal.flash, 99).unwrap();
    assert!(!journal.writable());
    assert_eq!(restored.memory_bytes(), SECOND);
    assert_eq!(journal.flash.bytes, before);
}
