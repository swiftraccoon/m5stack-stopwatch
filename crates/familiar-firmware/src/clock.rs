//! Opt-in recovery of a lost clock using the build host's local time.
//! Flash the normal image afterward so a later loss cannot reuse this date.

use crate::println;
use esp_hal::{Blocking, delay::Delay, i2c::master::I2c};
use familiar_drivers::rtc::{DateTime, Rx8130};

/// Run once on the 100 kHz boot bus after board power-up.
pub fn sync(bus: &mut I2c<'_, Blocking>) {
    let Some(time) = option_env!("FAMILIAR_LOCAL_CLOCK").and_then(DateTime::from_local_timestamp)
    else {
        println!("RX8130CE unchanged, expected FAMILIAR_LOCAL_CLOCK=$(date +%y%m%d%w%H%M%S)");
        return;
    };
    let mut clock = Rx8130::new(bus);
    match clock.set_time_if_invalid(time, &mut Delay::new()) {
        Ok(true) => println!("RX8130CE set and verified {time:?}"),
        Ok(false) => println!("RX8130CE valid, retained existing calendar"),
        Err(error) => println!("RX8130CE clock sync failed {error:?}"),
    }
}
