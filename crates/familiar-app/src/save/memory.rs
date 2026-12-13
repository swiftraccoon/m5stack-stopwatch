//! An optional second slot shares the preceding pet's seed and generation.
//! Leave the pet codec unchanged so old saves never need a migration.

use super::{RECORD_SIZE, Session, crc32};

pub(super) const HEADER: [u8; 4] = *b"FAM\x05";
pub(super) const EMPTY: [u8; 16] = [0; 16];

pub(super) enum Payload {
    Empty,
    Supported([u8; 16]),
    Unsupported,
}

impl Payload {
    // Classify only after the containing record has passed its checksum.
    // A newer schema can occupy the same 16 bytes as a known memory.
    pub(super) fn decode(bytes: [u8; 16]) -> Self {
        if bytes == EMPTY {
            Self::Empty
        } else if bytes[0] == Session::MEMORY_SCHEMA {
            Self::Supported(bytes)
        } else {
            Self::Unsupported
        }
    }
}

pub(super) fn encode(pet: &[u8; RECORD_SIZE], memory: [u8; 16]) -> [u8; RECORD_SIZE] {
    let mut bytes = [0; RECORD_SIZE];
    bytes[..4].copy_from_slice(&HEADER);
    bytes[4..12].copy_from_slice(&pet[4..12]);
    bytes[12..28].copy_from_slice(&memory);
    let checksum = crc32(&bytes[..28]);
    bytes[28..].copy_from_slice(&checksum.to_le_bytes());
    bytes
}

pub(super) fn valid(bytes: &[u8; RECORD_SIZE]) -> bool {
    bytes[..4] == HEADER && crc32(&bytes[..28]).to_le_bytes() == bytes[28..]
}
