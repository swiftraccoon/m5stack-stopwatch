//! Limit all writes to the pet partition described by partitions.csv.

use crate::Screen;
use crate::println;
use esp_bootloader_esp_idf::partitions::{
    Error, FlashStorage, PARTITION_TABLE_MAX_LEN, read_partition_table,
};
use familiar_app::{Session, save::PARTITION_SIZE};

#[cfg(not(familiar_production))]
use esp_bootloader_esp_idf::partitions::{FlashRegion, NorFlashRegion};
#[cfg(not(familiar_production))]
use familiar_app::save::{Journal, LEGACY_PARTITION_SIZE};
#[cfg(familiar_production)]
mod encrypted;
#[cfg(familiar_production)]
use encrypted::{Region, Saves};

#[cfg(not(familiar_production))]
type Region<'a> = FlashRegion<'a, 'static>;

const START: u32 = 0xfb_0000;
const LABEL: &[u8; 16] = b"familiar\0\0\0\0\0\0\0\0";

pub fn pet_region<'a>(flash: &'a mut FlashStorage<'static>) -> Result<Region<'a>, Error> {
    if esp_storage::flash_encryption() != cfg!(familiar_production) {
        return Err(Error::NotSupported);
    }

    let mut buffer = [0; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut buffer)?;
    let mut matches = table.iter().filter(|part| part.label() == LABEL);
    let pet = matches.next().ok_or(Error::Invalid)?;
    #[cfg(not(familiar_production))]
    let valid =
        pet.flags() == 0 && matches!(pet.len() as usize, LEGACY_PARTITION_SIZE | PARTITION_SIZE);
    #[cfg(familiar_production)]
    let valid = encrypted::valid_layout(pet.flags(), pet.len());
    if !valid
        || matches.next().is_some()
        || (pet.raw_type(), pet.raw_subtype()) != (1, 6)
        || pet.offset() != START
    {
        return Err(Error::Invalid);
    }
    // A firmware-only upgrade can leave the original table installed.
    // Never access the extra sectors until the table assigns them to us.
    let pet_end = START + pet.len();
    if flash.capacity() < pet_end as usize {
        return Err(Error::OutOfBounds);
    }
    for part in table.iter() {
        if part.label() == LABEL {
            continue;
        }
        let end = part
            .offset()
            .checked_add(part.len())
            .ok_or(Error::OutOfBounds)?;
        if part.offset() < pet_end && end > START {
            return Err(Error::Invalid);
        }
    }
    #[cfg(not(familiar_production))]
    return Ok(pet.as_flash_region(flash));
    #[cfg(familiar_production)]
    Ok(Region::new(flash))
}

#[cfg(not(familiar_production))]
type Saves<'r, 'a> = Journal<NorFlashRegion<'r, 'a, 'static>>;

pub fn start<'r, 'a>(
    region: Option<&'r mut Region<'a>>,
    seed: u32,
) -> (Session, Option<Saves<'r, 'a>>) {
    if let Some(region) = region {
        // The NOR interface programs just the specified words. The generic
        // Storage interface would erase the sector on every write.
        #[cfg(not(familiar_production))]
        let opened = region
            .as_nor_flash()
            .map_err(familiar_app::save::Error::Flash)
            .and_then(|flash| Journal::open(flash, seed));
        #[cfg(familiar_production)]
        let opened = encrypted::open(region, seed);

        match opened {
            Ok((journal, session)) => {
                if let Some(last) = journal.latest() {
                    println!(
                        "Resumed generation {}, age {} ticks + {} ms, bond {}, asleep {}, temperament {:?}, stars {}, best {}, outfit {}, medals {:?}, species {:?}",
                        last.generation,
                        last.pet.age_ticks,
                        last.elapsed_ms,
                        last.pet.bond,
                        last.pet.asleep,
                        last.pet.temperament,
                        last.pet.progress.stars,
                        last.pet.progress.best,
                        last.pet.progress.outfit,
                        last.pet.progress.medals,
                        last.pet.species
                    );
                } else {
                    println!("New fox on blank save partition");
                }
                if !journal.writable() {
                    return (session, None);
                }
                return (session, Some(journal));
            }
            Err(error) => println!("Pet saves unavailable: {error:?}"),
        }
    }
    (Session::new(seed), None)
}

pub fn checkpoint(saves: &mut Saves<'_, '_>, session: &Session, screen: &mut Screen) {
    let start = esp_hal::time::Instant::now();
    match saves.update(session) {
        Ok(true) => {
            screen.set_save_warning(false);
            if let Some(last) = saves.latest() {
                println!(
                    "Saved generation {}, age {} ticks + {} ms, bond {}, {} us, species {:?}",
                    last.generation,
                    last.pet.age_ticks,
                    last.elapsed_ms,
                    last.pet.bond,
                    start.elapsed().as_micros(),
                    last.pet.species
                );
            }
        }
        Ok(false) => {}
        Err(error) => {
            screen.set_save_warning(true);
            println!("Pet save failed: {error:?}");
        }
    }
}
