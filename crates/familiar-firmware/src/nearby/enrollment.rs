//! Optional production credential. Missing or invalid enrollment leaves
//! phone play available. This code never writes a key, certificate or fuse.

use esp_bootloader_esp_idf::partitions::{PARTITION_TABLE_MAX_LEN, read_partition_table};
use esp_hal::{
    efuse,
    hmac::{Hmac, HmacPurpose, KeyId},
    peripherals::HMAC,
};
use esp_storage::FlashStorage;
use familiar_social::verification::{Certificate, Identity, policy};
use zeroize::Zeroizing;

static POLICY: policy::Record = policy::record(option_env!("FAMILIAR_PEER_ROOT"));

const START: u32 = 0xfc_0000;
const END: u32 = START + 4096;
const LABEL: &[u8; 16] = b"peers\0\0\0\0\0\0\0\0\0\0\0";

pub(crate) struct Enrollment {
    hmac: HMAC<'static>,
    root: [u8; 32],
    certificate: Certificate,
}

impl Enrollment {
    pub(crate) fn load(flash: &mut FlashStorage<'static>, hmac: HMAC<'static>) -> Option<Self> {
        let root = policy::issuer(core::hint::black_box(&POLICY))?;
        if !familiar_drivers::esp32s3::peer_key_protected(
            efuse::read_field_le(efuse::WR_DIS),
            efuse::read_field_le(efuse::RD_DIS),
            efuse::read_field_le(efuse::KEY_PURPOSE_5),
        ) || !esp_storage::flash_encryption()
            || flash.capacity() < END as usize
        {
            return None;
        }
        let mut buffer = [0; PARTITION_TABLE_MAX_LEN];
        let table = read_partition_table(flash, &mut buffer).ok()?;
        let mut found = false;
        for part in table.iter() {
            if part.label() == LABEL {
                if found
                    || (
                        part.raw_type(),
                        part.raw_subtype(),
                        part.flags(),
                        part.offset(),
                        part.len(),
                    ) != (1, 6, 1, START, END - START)
                {
                    return None;
                }
                found = true;
            } else if part.offset() < END && part.offset().checked_add(part.len())? > START {
                return None;
            }
        }
        if !found {
            return None;
        }
        let mut certificate = [0; 136];
        flash.read_encrypted(START, &mut certificate).ok()?;
        let mut enrollment = Self {
            hmac,
            root,
            certificate,
        };
        // Verify once before exposing the menu. Retain only public data.
        enrollment.identity()?;
        Some(enrollment)
    }

    pub(super) fn identity(&mut self) -> Option<Identity> {
        let mut hmac = Hmac::new(self.hmac.reborrow());
        hmac.init();
        nb::block!(hmac.configure(HmacPurpose::ToUser, KeyId::Key5)).ok()?;
        let mut message = b"Familiar/v4/device-key".as_slice();
        while !message.is_empty() {
            message = nb::block!(hmac.update(message)).ok()?;
        }
        let mut seed = Zeroizing::new([0; 32]);
        nb::block!(hmac.finalize(&mut *seed)).ok()?;
        Identity::production(&self.root, super::build_digest(), &seed, self.certificate)
    }
}
