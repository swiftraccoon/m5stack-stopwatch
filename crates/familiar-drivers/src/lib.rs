#![no_std]
#![forbid(unsafe_code)]

//! Host-testable drivers for the M5Stack StopWatch peripherals.
//!
//! Every driver is written against the portable `embedded-hal` 1.0 I²C trait,
//! so register-level behavior can be tested on the host with a mock bus and the
//! same code can run on the ESP32-S3. Register maps and initialization sequences
//! follow the datasheets linked in [`docs/driver-notes.md`](../../docs/driver-notes.md).

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod mock_i2c;

pub mod acceleration;
pub mod audio;
pub mod display;
pub mod esp32s3;
pub mod ioe;
pub mod pmic;
pub mod rtc;
pub mod touch;
pub mod turn;

/// A driver failure.
#[derive(Debug)]
pub enum DriverError<E> {
    /// The underlying I²C transaction failed.
    I2c(E),
    /// A caller supplied a value outside the device contract.
    InvalidInput,
    /// The device returned a value that cannot be decoded.
    InvalidData,
    /// A conversion or register change did not settle within the driver's bound.
    Timeout,
}

impl<E> From<E> for DriverError<E> {
    fn from(error: E) -> Self {
        Self::I2c(error)
    }
}

// A device can acknowledge a register write before the new value is
// readable. Bound the extra bus traffic and propagate the first bus error.
fn wait_for_register<E>(
    mut settled: impl FnMut() -> Result<bool, DriverError<E>>,
) -> Result<(), DriverError<E>> {
    for _ in 0..8 {
        if settled()? {
            return Ok(());
        }
    }
    Err(DriverError::Timeout)
}
