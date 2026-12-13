//! ESP32-S3 boot policy. The firmware reads hardware, host tests supply fixtures.

/// Readback of production boot settings. No key material is needed.
#[derive(Clone, Copy, Debug)]
pub struct BootSettings {
    pub secure_boot: bool,
    pub direct_boot_disabled: bool,
    pub flash_encrypted: bool,
    pub encryption_count_locked: bool,
    pub manual_encryption_disabled: bool,
    pub download_icache_disabled: bool,
    pub download_dcache_disabled: bool,
    pub pad_jtag_disabled: bool,
    pub usb_jtag_disabled: bool,
    pub usb_serial_jtag_disabled: bool,
    pub download_disabled: bool,
    pub secure_download: bool,
}

impl BootSettings {
    /// Require every production restriction and either approved ROM download policy.
    pub fn allows_production(self) -> bool {
        self.secure_boot
            && self.direct_boot_disabled
            && self.flash_encrypted
            && self.encryption_count_locked
            && self.manual_encryption_disabled
            && self.download_icache_disabled
            && self.download_dcache_disabled
            && self.pad_jtag_disabled
            && self.usb_jtag_disabled
            && self.usb_serial_jtag_disabled
            && (self.download_disabled || self.secure_download)
    }
}

/// Validate the ESP32-S3 key slot reserved for watch visits. The HAL
/// exposes grouped locks. WR_DIS bits 28 and 13 cover BLOCK_KEY5 and
/// KEY_PURPOSE_5. RD_DIS bit 5 prevents reading back the secret.
pub fn peer_key_protected(write_locks: u32, read_locks: u8, purpose: u8) -> bool {
    const REQUIRED: u32 = (1 << 28) | (1 << 13);
    const HMAC_UP: u8 = 8;
    write_locks & REQUIRED == REQUIRED && read_locks & (1 << 5) != 0 && purpose == HMAC_UP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_protected_hmac_upstream_slot_allows_enrollment() {
        let both = 0x1000_2000;
        assert!(peer_key_protected(both, 0x20, 8));
        for absent in [1 << 13, 1 << 28] {
            assert!(!peer_key_protected(u32::MAX ^ absent, 0xff, 8));
        }
        assert!(!peer_key_protected(both, 0xdf, 8));
        for other in (0..16).filter(|&purpose| purpose != 8) {
            assert!(!peer_key_protected(both, 0x20, other));
        }
    }

    const COMPLETE: BootSettings = BootSettings {
        secure_boot: true,
        direct_boot_disabled: true,
        flash_encrypted: true,
        encryption_count_locked: true,
        manual_encryption_disabled: true,
        download_icache_disabled: true,
        download_dcache_disabled: true,
        pad_jtag_disabled: true,
        usb_jtag_disabled: true,
        usb_serial_jtag_disabled: true,
        download_disabled: false,
        secure_download: true,
    };

    #[test]
    fn direct_boot_must_be_disabled_for_both_download_policies() {
        for download_disabled in [true, false] {
            let mut settings = BootSettings {
                download_disabled,
                secure_download: !download_disabled,
                ..COMPLETE
            };
            assert!(settings.allows_production());
            settings.direct_boot_disabled = false;
            assert!(!settings.allows_production());
        }
    }

    #[test]
    fn missing_any_other_required_setting_blocks_play() {
        let omissions: [fn(&mut BootSettings); 10] = [
            |s| s.secure_boot = false,
            |s| s.flash_encrypted = false,
            |s| s.encryption_count_locked = false,
            |s| s.manual_encryption_disabled = false,
            |s| s.download_icache_disabled = false,
            |s| s.download_dcache_disabled = false,
            |s| s.pad_jtag_disabled = false,
            |s| s.usb_jtag_disabled = false,
            |s| s.usb_serial_jtag_disabled = false,
            |s| s.secure_download = false,
        ];
        for omit in omissions {
            let mut settings = COMPLETE;
            omit(&mut settings);
            assert!(!settings.allows_production(), "{settings:?}");
        }
    }
}
