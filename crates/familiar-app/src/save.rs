//! Power-loss recovery for the watch. [`Journal`] appends small records on
//! ordinary NOR flash. [`EncryptedJournal`] rotates whole encrypted sectors.
//! Both leave the last verified checkpoint in place while writing the next.

use embedded_storage::nor_flash::NorFlash;
use familiar_core::checkpoint::{Checkpoint, CheckpointError, RECORD_SIZE};

use crate::Session;

mod encrypted;
mod memory;

pub use encrypted::{EncryptedJournal, EncryptedSectors};

const SECTOR: usize = 4096;
const SECTORS: usize = 16;
/// Original two-sector partition. Expansion preserves its offset and records.
pub const LEGACY_PARTITION_SIZE: usize = 2 * SECTOR;
/// Size of the dedicated pet partition in bytes.
pub const PARTITION_SIZE: usize = SECTORS * SECTOR;
const SLOTS: usize = SECTOR / RECORD_SIZE;
const _: () = assert!(SECTOR.is_multiple_of(RECORD_SIZE));

#[repr(align(4))]
struct Aligned<const N: usize>([u8; N]);

/// A storage error never prevents the user from caring for the pet in RAM.
#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Geometry,
    ForeignData,
    Record(CheckpointError),
    Flash(E),
    Verification,
}

fn restore(seed: u32, latest: Option<Checkpoint>, memory: [u8; 16]) -> Session {
    let mut session = latest.map_or_else(
        || Session::new(seed),
        |saved| Session::resume(saved.pet, saved.elapsed_ms),
    );
    session.load_memory(memory);
    session
}

fn next_checkpoint(latest: Option<Checkpoint>, session: &Session) -> Checkpoint {
    Checkpoint {
        pet: session.pet,
        elapsed_ms: session.tick_ms,
        generation: latest.map_or(1, |saved| saved.generation.wrapping_add(1)),
    }
}

fn pet_or_memory_changed(saved: Checkpoint, memory: [u8; 16], session: &Session) -> bool {
    // A rejected memory must never wake a dead pet's journal.
    saved.pet != session.pet || session.pet.alive && memory != session.memory_bytes()
}

// Match the pet codec's reflected CRC-32/ISO-HDLC over the header and payload.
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

#[derive(Default)]
struct Cursor {
    latest: Option<Checkpoint>,
    memory: [u8; 16],
    unsupported_memory: bool,
    sector: usize,
    used: [usize; SECTORS],
    // After a failed rotation, keep the last verified sector separate from
    // the one we can safely continue writing or erase if the retry won't fit.
    unfinished: Option<usize>,
}

// An interrupted NOR write can leave some of the target's zero bits at one.
// Check compatible commit words against the payload CRC. The reconstructed
// record proves ownership of the slot but must never be restored.
fn interrupted_commit(bytes: &[u8; RECORD_SIZE]) -> bool {
    if bytes[..3]
        .iter()
        .zip(&Checkpoint::HEADER[..3])
        .any(|(&actual, &target)| actual & target != target)
    {
        return false;
    }
    let mut candidate = *bytes;
    Checkpoint::commit_words()
        .chain([memory::HEADER])
        .any(|header| {
            if bytes[3] & header[3] != header[3] || bytes[..4] == header {
                return false;
            }
            candidate[..4].copy_from_slice(&header);
            memory::valid(&candidate) || Checkpoint::decode(&candidate).is_ok()
        })
}

// An interrupted payload can end after any generation byte. Once any
// later field was written, the entire generation must match.
fn started_generation(bytes: &[u8; RECORD_SIZE], next: [u8; 4]) -> bool {
    // A complete first record may have lost its checksum after publication.
    // The scan has already rejected unsupported commit words.
    if bytes[4..8] == next {
        return true;
    }
    bytes[..4] == [0xff; 4]
        && (1..4).any(|n| bytes[4..4 + n] == next[..n] && bytes[4 + n..].iter().all(|&b| b == 0xff))
}

fn verify<F: NorFlash>(
    flash: &mut F,
    offset: u32,
    expected: &[u8; RECORD_SIZE],
) -> Result<(), Error<F::Error>> {
    let mut check = Aligned([0; RECORD_SIZE]);
    flash.read(offset, &mut check.0).map_err(Error::Flash)?;
    if check.0 != *expected {
        return Err(Error::Verification);
    }
    Ok(())
}

impl Cursor {
    // A sector stands alone after rotation and a new seed starts a fresh life.
    fn inherited_memory(&self, sector: usize, seed: u32) -> [u8; 16] {
        if self.sector == sector && self.latest.is_some_and(|last| last.pet.seed == seed) {
            self.memory
        } else {
            memory::EMPTY
        }
    }

    fn scan<F: NorFlash>(
        flash: &mut F,
        retrying_first_save: bool,
    ) -> Result<Self, Error<F::Error>> {
        if !matches!(flash.capacity(), LEGACY_PARTITION_SIZE | PARTITION_SIZE)
            || F::ERASE_SIZE != SECTOR
            || !4usize.is_multiple_of(F::WRITE_SIZE)
            || !RECORD_SIZE.is_multiple_of(F::READ_SIZE)
        {
            return Err(Error::Geometry);
        }
        let mut cursor = Self::default();
        let mut buf = Aligned([0u8; SECTOR]);
        for sector in 0..flash.capacity() / SECTOR {
            flash
                .read((sector * SECTOR) as u32, &mut buf.0)
                .map_err(Error::Flash)?;
            let mut owned = false;
            let mut awaiting_memory = None;
            for (slot, bytes) in buf.0.as_chunks::<RECORD_SIZE>().0.iter().enumerate() {
                // A failed pair and its retry can use the same generation.
                // Only the slot immediately following a committed pet counts.
                let preceding_pet = awaiting_memory.take();
                if *bytes == [0xff; RECORD_SIZE] {
                    continue;
                }
                // Even a torn record occupies its slot until the next erase.
                cursor.used[sector] = slot + 1;
                match Checkpoint::decode(bytes) {
                    Ok(saved) => {
                        owned = true;
                        if cursor.latest.is_none_or(|old| saved.is_newer_than(&old)) {
                            cursor.memory = cursor.inherited_memory(sector, saved.pet.seed);
                            cursor.latest = Some(saved);
                            cursor.sector = sector;
                            awaiting_memory = Some(&bytes[4..12]);
                        }
                    }
                    Err(_) if memory::valid(bytes) => {
                        owned = true;
                        let mut payload = memory::EMPTY;
                        payload.copy_from_slice(&bytes[12..28]);
                        let known = match memory::Payload::decode(payload) {
                            memory::Payload::Empty => memory::EMPTY,
                            memory::Payload::Supported(bytes) => bytes,
                            memory::Payload::Unsupported => {
                                // Rotation can erase even an older or orphaned
                                // memory. Protect the entire partition.
                                cursor.unsupported_memory = true;
                                memory::EMPTY
                            }
                        };
                        if preceding_pet == Some(&bytes[4..12]) {
                            cursor.memory = known;
                        }
                    }
                    Err(_) if interrupted_commit(bytes) => owned = true,
                    // Like a pet with a bad CRC, a damaged memory occupies
                    // its slot but cannot supersede a verified record.
                    Err(_) if bytes[..4] == memory::HEADER => {}
                    Err(CheckpointError::UnsupportedVersion(_)) => return Err(Error::ForeignData),
                    Err(CheckpointError::BadMagic) if bytes[..4] != [0xff; 4] => {
                        return Err(Error::ForeignData);
                    }
                    Err(_) => {}
                }
            }
            // A valid legacy record does not prove ownership of the extra
            // sectors. Only a single sector can be in the middle of its
            // first write when a rotation loses power.
            if !owned
                && cursor.used[sector] > 0
                && !retrying_first_save
                && cursor.unfinished.replace(sector).is_some()
            {
                return Err(Error::ForeignData);
            }
        }
        if let Some(sector) = cursor.unfinished {
            let last = cursor.latest.ok_or(Error::ForeignData)?;
            // A pet and changed memory must fit together in the next sector.
            if cursor.used[cursor.sector] < SLOTS - 1 || cursor.used[sector] == SLOTS {
                return Err(Error::ForeignData);
            }
            // Only the recovery path reads a sector twice. By now the
            // generation is known even if the ring wrapped to sector zero.
            flash
                .read((sector * SECTOR) as u32, &mut buf.0)
                .map_err(Error::Flash)?;
            let next = last.generation.wrapping_add(1).to_le_bytes();
            let slots = buf.0.as_chunks::<RECORD_SIZE>().0;
            if !slots[..cursor.used[sector]]
                .iter()
                .all(|record| started_generation(record, next))
            {
                return Err(Error::ForeignData);
            }
        }
        Ok(cursor)
    }

    fn reserve<F: NorFlash>(
        &mut self,
        flash: &mut F,
        seed: u32,
        memory: [u8; 16],
    ) -> Result<(usize, bool), Error<F::Error>> {
        let changed = memory != self.inherited_memory(self.sector, seed);
        if self.unfinished.is_none() && self.used[self.sector] + 1 + usize::from(changed) <= SLOTS {
            return Ok((self.sector, changed));
        }

        // Copy a live memory once per sector so recycling the old sector
        // never discards the only copy. Empty memory is implicit on rotation.
        let copy = memory != memory::EMPTY;
        let sector = self.unfinished.unwrap_or_else(|| {
            let sectors = flash.capacity() / SECTOR;
            // A legacy journal can wrap back to sector zero before it
            // grows. Use all fresh sectors before recycling an older one.
            (1..sectors)
                .map(|step| (self.sector + step) % sectors)
                .find(|&candidate| self.used[candidate] == 0)
                .unwrap_or((self.sector + 1) % sectors)
        });
        let continuing =
            self.unfinished.is_some() && self.used[sector] + 1 + usize::from(copy) <= SLOTS;
        if self.used[sector] > 0 && !continuing {
            let from = (sector * SECTOR) as u32;
            flash
                .erase(from, from + SECTOR as u32)
                .map_err(Error::Flash)?;
            self.used[sector] = 0;
        }
        Ok((sector, copy))
    }

    fn append<F: NorFlash>(
        &mut self,
        flash: &mut F,
        record: Checkpoint,
        memory: [u8; 16],
    ) -> Result<(), Error<F::Error>> {
        let bytes = Aligned(record.encode().map_err(Error::Record)?);
        let (sector, write_memory) = self.reserve(flash, record.pet.seed, memory)?;
        let offset = (sector * SECTOR + self.used[sector] * RECORD_SIZE) as u32;
        // Write the payload and checksum first. Publish it with a separate
        // commit word, without programming any NOR word twice.
        flash
            .write(offset + 4, &bytes.0[4..])
            .map_err(Error::Flash)?;
        if write_memory {
            let extra = Aligned(memory::encode(&bytes.0, memory));
            let next = offset + RECORD_SIZE as u32;
            flash.write(next + 4, &extra.0[4..]).map_err(Error::Flash)?;
            flash.write(next, &extra.0[..4]).map_err(Error::Flash)?;
            verify(flash, next, &extra.0)?;
        }
        // The pet's header commits both slots, including a clear to empty.
        flash.write(offset, &bytes.0[..4]).map_err(Error::Flash)?;
        verify(flash, offset, &bytes.0)?;
        self.latest = Some(record);
        self.memory = memory;
        self.sector = sector;
        self.used[sector] += 1 + usize::from(write_memory);
        self.unfinished = None;
        Ok(())
    }
}

/// A ring of 16 sectors with 128 slots each. A checkpoint occupies one
/// slot, plus a second when saving a memory. The original two-sector
/// partition uses the same format and can grow in place.
pub struct Journal<F> {
    flash: F,
    cursor: Cursor,
    last_save: u64,
    retry: Option<u64>,
}

impl<F: NorFlash> Journal<F> {
    /// Open an isolated, writable pet partition and recover the newest valid
    /// record. A blank partition returns a fresh baby using the supplied seed.
    /// A recognized memory record with an unsupported schema allows the
    /// pet to resume read-only. Check [`Self::writable`] before saving.
    ///
    /// # Errors
    ///
    /// Rejects an incompatible device, unreadable data or an unknown format.
    /// Even one committed record with an unsupported tag blocks writes.
    /// A newer fox save cannot make a journal with kitten records safe for
    /// older firmware.
    pub fn open(mut flash: F, seed: u32) -> Result<(Self, Session), Error<F::Error>> {
        let cursor = Cursor::scan(&mut flash, false)?;
        let session = restore(seed, cursor.latest, cursor.memory);
        Ok((
            Self {
                flash,
                cursor,
                last_save: 0,
                retry: None,
            },
            session,
        ))
    }

    /// Return the last verified checkpoint, if any.
    pub fn latest(&self) -> Option<Checkpoint> {
        self.cursor.latest
    }

    /// False when a memory schema on the partition requires newer firmware.
    pub fn writable(&self) -> bool {
        !self.cursor.unsupported_memory
    }

    /// Save care, memory, outfit and species changes at most once every five seconds,
    /// and save at least once per minute while alive. Ticks and new pets save
    /// immediately. Call only after display transfers finish.
    /// Returns true when a write or retry scan verifies the current pet.
    ///
    /// # Errors
    ///
    /// Read-only recovery returns [`Error::ForeignData`] without writing.
    /// A failed write backs off for a minute, then rescans the journal before
    /// trying another slot. The pet keeps running in RAM.
    pub fn update(&mut self, session: &Session) -> Result<bool, Error<F::Error>> {
        let now = session.now_ms;
        let retrying = self.retry.is_some();
        if let Some(retry) = self.retry {
            if now < retry {
                return Ok(false);
            }
            self.retry = Some(now.saturating_add(60_000));
            self.cursor = Cursor::scan(&mut self.flash, self.cursor.latest.is_none())?;
            self.retry = None;
        }
        if !self.writable() {
            return Err(Error::ForeignData);
        }
        let age = now.saturating_sub(self.last_save);
        if let Some(saved) = self.cursor.latest {
            let changed = pet_or_memory_changed(saved, self.cursor.memory, session);
            let milestone =
                saved.pet.age_ticks != session.pet.age_ticks || saved.pet.seed != session.pet.seed;
            let periodic = session.pet.alive && age >= 60_000;
            if !(milestone || periodic || changed && age >= 5_000) {
                // A failed readback can leave a fully committed record.
                // A dead pet has no subsequent periodic write to clear the warning.
                return Ok(retrying);
            }
        }
        let record = next_checkpoint(self.cursor.latest, session);
        if let Err(e) = self
            .cursor
            .append(&mut self.flash, record, session.memory_bytes())
        {
            self.retry = Some(now.saturating_add(60_000));
            return Err(e);
        }
        self.last_save = now;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
