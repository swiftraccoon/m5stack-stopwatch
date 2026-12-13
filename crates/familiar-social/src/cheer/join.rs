//! The access point, the manual join screen and the Wi-Fi QR code must agree.

/// A temporary WPA2 passphrase. Deliberately has no display or debug formatter.
#[derive(Clone, Copy)]
pub struct Passphrase([u8; 16]);

impl Passphrase {
    /// Use independent bytes from the radio-enabled hardware RNG. Five bits
    /// per character, with no ambiguous 0, 1, I or O and no QR delimiters.
    pub fn from_random(random: [u8; 16]) -> Self {
        const SYMBOLS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        Self(random.map(|byte| SYMBOLS[usize::from(byte & 31)]))
    }

    /// Only for configuring the radio and showing the local join screen.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.0).expect("ASCII passphrase")
    }
}

/// The public suffix is independent of the passphrase.
pub fn ssid(mut suffix: u16) -> [u8; 13] {
    let mut name = *b"FAMILIAR-0000";
    for byte in name[9..].iter_mut().rev() {
        *byte = b'0' + (suffix % 10) as u8;
        suffix /= 10;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_symbol_has_eight_preimages_per_position() {
        let mut counts = [0; 256];
        for byte in 0..=u8::MAX {
            let key = Passphrase::from_random([byte; 16]);
            let value = key.as_str().as_bytes()[0];
            assert_eq!(key.as_str().as_bytes(), &[value; 16]);
            assert!(value.is_ascii_alphanumeric() && !b"01IO".contains(&value));
            counts[usize::from(value)] += 1;
        }
        assert_eq!(counts.iter().filter(|&&n| n == 8).count(), 32);
        assert_eq!(&ssid(42), b"FAMILIAR-0042");
    }
}
