//! Shared by the provisioning image builder and the encrypted journal.
//! The last sector reserves sector zero for the first write. Its remaining
//! bytes and all other sectors contain encrypted all-0xff plaintext.

pub const SECTOR_INDEX: usize = 15;
pub const MARKER: [u8; 16] = *b"FES2-FACTORY-000";
