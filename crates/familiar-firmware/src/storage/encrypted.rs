//! ESP-IDF marks encrypted data with bit 0. esp-bootloader-esp-idf 0.6.0
//! interprets that bit as read-only. Use the validated bounds and the explicit
//! encrypted driver methods until those flag helpers match the IDF format.

use super::{FlashStorage, PARTITION_SIZE, START};
use esp_storage::FlashStorageError;
use familiar_app::{
    Session,
    save::{EncryptedJournal, EncryptedSectors, Error},
};

const SECTOR: usize = FlashStorage::SECTOR_SIZE as usize;

pub(super) fn valid_layout(flags: u32, len: u32) -> bool {
    flags == 1 && len as usize == PARTITION_SIZE
}

pub struct Region<'a>(&'a mut FlashStorage<'static>);

impl<'a> Region<'a> {
    pub(super) fn new(flash: &'a mut FlashStorage<'static>) -> Self {
        Self(flash)
    }
}

fn address(index: usize) -> Result<u32, FlashStorageError> {
    if index >= PARTITION_SIZE / SECTOR {
        return Err(FlashStorageError::OutOfBounds);
    }
    Ok(START + (index * SECTOR) as u32)
}

impl EncryptedSectors for &mut Region<'_> {
    type Error = FlashStorageError;

    fn read(&mut self, index: usize, data: &mut [u8; SECTOR]) -> Result<(), Self::Error> {
        self.0.read_encrypted(address(index)?, data)
    }

    fn replace(&mut self, index: usize, data: &[u8; SECTOR]) -> Result<(), Self::Error> {
        self.0.write_encrypted(address(index)?, data)
    }
}

pub type Saves<'r, 'a> = EncryptedJournal<&'r mut Region<'a>>;

pub(super) fn open<'r, 'a>(
    region: &'r mut Region<'a>,
    seed: u32,
) -> Result<(Saves<'r, 'a>, Session), Error<FlashStorageError>> {
    EncryptedJournal::open(region, seed)
}
