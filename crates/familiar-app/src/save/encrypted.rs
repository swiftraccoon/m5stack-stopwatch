//! One self-contained save per encrypted sector. The envelope covers the
//! ordinary checkpoint and the complete memory, including a clear to empty.
//! Require a matching checksum and a final marker so a partial sector cannot
//! publish either half. The checksum detects accidental corruption.
//! A version 2 record also reserves the following sector. The reservation
//! survives a power cut that erases the destination's entire header.

mod factory;

use super::{
    Aligned, Checkpoint, CheckpointError, Error, RECORD_SIZE, SECTOR, SECTORS, Session, crc32,
    memory, next_checkpoint, pet_or_memory_changed, restore,
};

const INTERVAL_MS: u64 = 10 * 60_000;
const LEGACY: [u8; 4] = *b"FES\x01";
const HEADER: [u8; 4] = *b"FES\x02";
const END: [u8; 4] = *b"DONE";
const MEMORY_START: usize = HEADER.len() + RECORD_SIZE;
const INTENT: usize = MEMORY_START + memory::EMPTY.len();
const PAYLOAD: usize = INTENT + 12;
const CHECKSUM: usize = SECTOR - END.len() - 4;
const _: () = assert!(SECTORS.is_power_of_two());
const _: () = assert!(factory::SECTOR_INDEX + 1 == SECTORS);

/// Exclusive access to sixteen encrypted 4 KiB sectors. The board adapter
/// checks the partition's location, size and encryption before opening it.
/// Indices are relative to the pet partition and range from 0 through 15.
pub trait EncryptedSectors {
    /// Storage driver error.
    type Error;

    /// Read and decrypt one complete sector into `data`.
    ///
    /// # Errors
    ///
    /// Report any read failure or index outside the partition.
    fn read(&mut self, index: usize, data: &mut [u8; SECTOR]) -> Result<(), Self::Error>;

    /// Erase and replace one sector with the encrypted form of `data`.
    ///
    /// # Errors
    ///
    /// Report any erase or write failure or index outside the partition.
    /// An interrupted replacement may leave arbitrary contents at `index`.
    fn replace(&mut self, index: usize, data: &[u8; SECTOR]) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    checkpoint: Checkpoint,
    memory: [u8; 16],
}

impl Snapshot {
    fn sector(self) -> usize {
        // Generation one starts at sector zero. The ring divides the full
        // generation range, including the transition through generation zero.
        self.checkpoint.generation.wrapping_sub(1) as usize % SECTORS
    }

    fn intent(self) -> [u8; 12] {
        let mut bytes = *b"NEXT\0\0\0\0\0\0\0\0";
        let index = (self.sector() + 1) % SECTORS;
        bytes[4..8].copy_from_slice(&(index as u32).to_le_bytes());
        bytes[8..].copy_from_slice(&self.checkpoint.generation.wrapping_add(1).to_le_bytes());
        bytes
    }

    fn write<F: EncryptedSectors>(self, flash: &mut F) -> Result<(), Error<F::Error>> {
        let mut bytes = Aligned([0xff; SECTOR]);
        bytes.0[..4].copy_from_slice(&HEADER);
        bytes.0[4..MEMORY_START].copy_from_slice(&self.checkpoint.encode().map_err(Error::Record)?);
        bytes.0[MEMORY_START..INTENT].copy_from_slice(&self.memory);
        bytes.0[INTENT..PAYLOAD].copy_from_slice(&self.intent());
        let checksum = crc32(&bytes.0[..PAYLOAD]);
        bytes.0[CHECKSUM..SECTOR - 4].copy_from_slice(&checksum.to_le_bytes());
        bytes.0[SECTOR - 4..].copy_from_slice(&END);
        flash.replace(self.sector(), &bytes.0).map_err(Error::Flash)
    }

    fn verified<F: EncryptedSectors>(self, flash: &mut F) -> Result<bool, Error<F::Error>> {
        let mut bytes = Aligned([0; SECTOR]);
        flash
            .read(self.sector(), &mut bytes.0)
            .map_err(Error::Flash)?;
        Ok(matches!(decode(&bytes.0), Sector::Saved { snapshot, intent: true } if snapshot == self))
    }
}

enum Sector {
    Blank,
    Factory,
    Saved { snapshot: Snapshot, intent: bool },
    // Legacy snapshots need the generation in a surviving header to prove ownership.
    Interrupted(Option<u32>),
    Foreign,
}

fn decode(bytes: &[u8; SECTOR]) -> Sector {
    if bytes.iter().all(|&b| b == 0xff) {
        return Sector::Blank;
    }
    if bytes.starts_with(&factory::MARKER)
        && bytes[factory::MARKER.len()..].iter().all(|&b| b == 0xff)
    {
        return Sector::Factory;
    }
    let intent = bytes[..4] == HEADER;
    let complete = bytes[SECTOR - 4..] == END;
    if !intent && bytes[..4] != LEGACY {
        // An erased ciphertext block decrypts to arbitrary bytes. Never
        // reclaim a complete record, a NOR save, or another envelope version
        // wrapping an identifiable checkpoint.
        if complete
            || bytes.starts_with(b"FAM")
            || (bytes.starts_with(b"FES") && bytes[4..7] == *b"FAM")
        {
            return Sector::Foreign;
        }
        return Sector::Interrupted(None);
    }
    let pet = &bytes[4..MEMORY_START];
    let payload = if intent { PAYLOAD } else { INTENT };
    if !complete
        || bytes[CHECKSUM..SECTOR - 4] != crc32(&bytes[..payload]).to_le_bytes()
        || bytes[payload..CHECKSUM].iter().any(|&b| b != 0xff)
    {
        if matches!(
            Checkpoint::decode(pet),
            Err(CheckpointError::BadMagic | CheckpointError::UnsupportedVersion(_))
        ) {
            return if complete {
                Sector::Foreign
            } else {
                Sector::Interrupted(None)
            };
        }
        let generation = u32::from_le_bytes([pet[4], pet[5], pet[6], pet[7]]);
        return Sector::Interrupted(Some(generation));
    }
    let Ok(checkpoint) = Checkpoint::decode(pet) else {
        return Sector::Foreign;
    };
    let mut memory = memory::EMPTY;
    memory.copy_from_slice(&bytes[MEMORY_START..INTENT]);
    let memory = match memory::Payload::decode(memory) {
        memory::Payload::Empty => memory::EMPTY,
        memory::Payload::Supported(bytes) => bytes,
        memory::Payload::Unsupported => return Sector::Foreign,
    };
    let snapshot = Snapshot { checkpoint, memory };
    if intent && bytes[INTENT..PAYLOAD] != snapshot.intent() {
        return Sector::Foreign;
    }
    Sector::Saved { snapshot, intent }
}

/// A 16-sector journal for a driver that erases and encrypts each whole
/// sector in one write. The driver supplies encryption and decrypted reads.
/// Use [`super::Journal`] for ordinary NOR flash.
pub struct EncryptedJournal<F> {
    flash: F,
    latest: Option<Snapshot>,
    pending: Option<Snapshot>,
    last_attempt_ms: Option<u64>,
    writable: bool,
}

impl<F: EncryptedSectors> EncryptedJournal<F> {
    /// Recover a pet or start one on a provisioned partition. The factory
    /// marker reserves the first sector. A verified version 2 save reserves
    /// its successor. Unrecognized data outside that reservation and future
    /// formats allow only read-only recovery.
    /// Check [`Self::writable`] before enabling the save indicator.
    ///
    /// # Errors
    ///
    /// Rejects read errors and a nonblank partition without a supported,
    /// complete checkpoint.
    pub fn open(mut flash: F, seed: u32) -> Result<(Self, Session), Error<F::Error>> {
        let mut latest: Option<Snapshot> = None;
        let mut writable = true;
        let mut factory = false;
        let mut reserved = false;
        let mut torn = None;
        let mut buf = Aligned([0; SECTOR]);
        for sector in 0..SECTORS {
            flash.read(sector, &mut buf.0).map_err(Error::Flash)?;
            match decode(&buf.0) {
                Sector::Blank => {}
                Sector::Factory if sector == factory::SECTOR_INDEX => factory = true,
                Sector::Saved {
                    snapshot: saved,
                    intent,
                } if saved.sector() == sector => {
                    if latest.is_none_or(|old| saved.checkpoint.is_newer_than(&old.checkpoint)) {
                        latest = Some(saved);
                        reserved = intent;
                    }
                }
                Sector::Interrupted(generation) if torn.is_none() => {
                    torn = Some((sector, generation))
                }
                _ => writable = false,
            }
        }

        // Never use an older reservation. In particular, the factory marker
        // grants access to sector zero only while no checkpoint exists.
        if let Some((sector, generation)) = torn {
            writable &= match latest {
                None => factory && sector == 0,
                Some(last) => {
                    sector == (last.sector() + 1) % SECTORS
                        && (reserved
                            || generation == Some(last.checkpoint.generation.wrapping_add(1)))
                }
            };
        }
        if !writable && latest.is_none() {
            return Err(Error::ForeignData);
        }
        let memory = latest.map_or(memory::EMPTY, |saved| saved.memory);
        let session = restore(seed, latest.map(|saved| saved.checkpoint), memory);
        writable &= session.memory_bytes() == memory;
        Ok((
            Self {
                flash,
                latest,
                pending: None,
                last_attempt_ms: latest.map(|_| 0),
                writable,
            },
            session,
        ))
    }

    /// Most recent verified checkpoint, including a read-only recovery.
    pub fn latest(&self) -> Option<Checkpoint> {
        self.latest.map(|saved| saved.checkpoint)
    }

    /// False if an unknown or damaged sector prevents safe rotation.
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Save an initial pet immediately, then space attempts at least ten
    /// minutes apart. Resuming also starts a ten-minute wait. Unchanged pets
    /// need no write. Call after display transfers finish.
    ///
    /// Returns true when a write or retry confirms the current pet is saved.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ForeignData`] for read-only recovery. A failed write or
    /// readback leaves the previous verified checkpoint intact.
    pub fn update(&mut self, session: &Session) -> Result<bool, Error<F::Error>> {
        if !self.writable {
            return Err(Error::ForeignData);
        }
        let now = session.now_ms;
        if self
            .last_attempt_ms
            .is_some_and(|last| now.saturating_sub(last) < INTERVAL_MS)
        {
            return Ok(false);
        }
        let retrying = self.pending.is_some();
        if let Some(pending) = self.pending {
            // We own this target for the duration of this boot. A failed
            // readback can leave a complete write, so check before erasing.
            self.last_attempt_ms = Some(now);
            if pending.verified(&mut self.flash)? {
                self.latest = self.pending.take();
            }
        }
        if self.latest.is_some_and(|saved| {
            !pet_or_memory_changed(saved.checkpoint, saved.memory, session)
                && (!session.pet.alive || session.tick_ms == saved.checkpoint.elapsed_ms)
        }) {
            // A failed change may have been undone since the last attempt.
            self.pending = None;
            return Ok(retrying);
        }
        let next = Snapshot {
            checkpoint: next_checkpoint(self.latest(), session),
            memory: session.memory_bytes(),
        };
        self.last_attempt_ms = Some(now);
        self.pending = Some(next);
        next.write(&mut self.flash)?;
        if !next.verified(&mut self.flash)? {
            return Err(Error::Verification);
        }
        self.latest = self.pending.take();
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
