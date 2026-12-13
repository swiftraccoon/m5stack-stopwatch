//! A single public policy record inside the signed application's read-only
//! data. The watch and packaging tools read the same bytes.
use super::identity::public;

/// The record version fixes the game and certificate format.
pub const TAG: &[u8; 16] = b"Familiar/peer/v1";
/// An explicit end marker distinguishes the record from a string literal.
pub const END: &[u8; 16] = b"Familiar/end/v1!";
/// A phone-only image carries a zeroed key.
pub type Record = [u8; 64];

const fn nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => panic!("FAMILIAR_PEER_ROOT must contain 64 hexadecimal digits"),
    }
}

/// Build the public policy once at compile time.
///
/// # Panics
///
/// An explicit malformed or all-zero root is a build error.
pub const fn record(hex: Option<&str>) -> Record {
    let mut bytes = [0; 64];
    bytes.last_chunk_mut::<16>().unwrap().copy_from_slice(END);
    bytes.first_chunk_mut::<16>().unwrap().copy_from_slice(TAG);
    if let Some(hex) = hex {
        let key = hex.as_bytes();
        assert!(
            key.len() == 64,
            "FAMILIAR_PEER_ROOT must contain 64 hexadecimal digits"
        );
        let mut i = 0;
        let mut nonzero = false;
        while i < 32 {
            let byte = (nibble(key[2 * i]) << 4) | nibble(key[2 * i + 1]);
            bytes[16 + i] = byte;
            nonzero |= byte != 0;
            i += 1;
        }
        assert!(nonzero, "omit FAMILIAR_PEER_ROOT for a phone-only build");
    }
    bytes
}

/// Read a non-weak issuer key from a tagged release policy.
pub fn issuer(record: &Record) -> Option<[u8; 32]> {
    if !record.starts_with(TAG) || !record.ends_with(END) {
        return None;
    }
    let key = record[16..48].try_into().ok()?;
    public(key)?;
    Some(*key)
}
