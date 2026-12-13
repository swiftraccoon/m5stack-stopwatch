//! Encode the network details once per visit. The renderer only unpacks rows.

use crate::hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, block, pill, text};
use familiar_render::{Framebuffer, Rgb565};
use familiar_social::cheer::{Passphrase, ROUND_MS, ssid};
use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};

const VERSION: Version = Version::new(4);
const SIDE: usize = 33;
type Modules = [u64; SIDE];

pub(super) struct Join {
    name: [u8; 13],
    passphrase: Passphrase,
    modules: Option<Modules>,
    manual: bool,
}

impl Join {
    pub fn new(suffix: u16, passphrase: Passphrase) -> Self {
        let name = ssid(suffix);
        let modules = encode(&name, &passphrase);
        Self {
            name,
            passphrase,
            modules,
            manual: modules.is_none(),
        }
    }

    pub fn toggle(&mut self) {
        if self.modules.is_some() {
            self.manual = !self.manual;
        }
    }

    pub fn draw(&self, fb: &mut Framebuffer<'_>, age: u64) {
        if let Some(rows) = &self.modules
            && !self.manual
        {
            // Four white modules on every edge. Each module covers 6x6
            // physical pixels after the watch's integer upscale.
            for y in 0..SIDE + 8 {
                let row = y
                    .checked_sub(4)
                    .and_then(|y| rows.get(y))
                    .copied()
                    .unwrap_or(0);
                for x in 0..SIDE + 8 {
                    let ink = if (row << 4) & (1 << x) == 0 {
                        Rgb565(0xffff)
                    } else {
                        NIGHT
                    };
                    block(fb, 19 + 3 * x, 3 * y, 3, ink);
                }
            }
            text(fb, "192.168.4.1", 80, 126, 1, COLORS[2]);
        } else {
            text(fb, "JOIN WI-FI", 80, 14, 2, GOLD);
            text(
                fb,
                core::str::from_utf8(&self.name).expect("ASCII SSID"),
                80,
                34,
                1,
                COLORS[2],
            );
            text(fb, "KEY IN TWO LINES", 80, 52, 1, LABEL);
            let (first, last) = self.passphrase.as_str().split_at(8);
            text(fb, first, 80, 65, 2, GOLD);
            text(fb, last, 80, 83, 2, GOLD);
            text(fb, "OPEN IN BROWSER", 80, 107, 1, LABEL);
            text(fb, "192.168.4.1", 80, 121, 1, COLORS[2]);
        }
        if self.modules.is_some() {
            pill(fb, 46, 145, 52, 8, TRACK);
            text(fb, if self.manual { "QR" } else { "KEY" }, 46, 142, 1, GOLD);
        }
        text(fb, "BACK", 115, 142, 1, LABEL);
        let width = (ROUND_MS.saturating_sub(age) * 96 / ROUND_MS) as usize;
        if width >= 4 {
            pill(fb, 32 + width / 2, 157, width, 2, GOLD);
        }
    }
}

fn encode(name: &[u8; 13], key: &Passphrase) -> Option<Modules> {
    let mut payload = *b"WIFI:T:WPA;S:FAMILIAR-0000;P:0000000000000000;;";
    payload[13..26].copy_from_slice(name);
    payload[29..45].copy_from_slice(key.as_str().as_bytes());
    let mut scratch = [0; VERSION.buffer_len()];
    let mut encoded = [0; VERSION.buffer_len()];
    scratch[..payload.len()].copy_from_slice(&payload);
    let qr = QrCode::encode_binary(
        &mut scratch,
        payload.len(),
        &mut encoded,
        QrCodeEcc::Medium,
        VERSION,
        VERSION,
        None,
        false,
    )
    .ok()?;
    let mut rows = [0; SIDE];
    for (y, row) in rows.iter_mut().enumerate() {
        for x in 0..SIDE {
            *row |= u64::from(qr.get_module(x as i32, y as i32)) << x;
        }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_join_starts_with_a_scannable_symbol_and_has_a_manual_fallback() {
        let mut join = Join::new(42, Passphrase::from_random([0xff; 16]));
        let rows = join.modules.unwrap();
        assert_eq!(rows[0] & 127, 127);
        assert_eq!(rows[SIDE - 1] & 127, 127);
        assert_eq!(rows[0] >> (SIDE - 7), 127);
        assert!(!join.manual);
        join.toggle();
        assert!(join.manual);
    }
}
