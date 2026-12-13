//! Hynitron CST820B touch-controller driver.
//!
//! The CST820B reports gesture IDs, finger count, touch event, and coordinates
//! through CST816S-compatible registers. The StopWatch shares this controller
//! on the system I²C bus at address `0x15`.

use embedded_hal::i2c::I2c;

use crate::DriverError;

/// Default 7-bit I²C address.
pub const ADDRESS: u8 = 0x15;

pub const GESTURE_ID: u8 = 0x01;
pub const FINGER_NUM: u8 = 0x02;
pub const XPOS_H: u8 = 0x03;
pub const XPOS_L: u8 = 0x04;
pub const YPOS_H: u8 = 0x05;
pub const YPOS_L: u8 = 0x06;
pub const CHIP_ID: u8 = 0xA7;
pub const PROJ_ID: u8 = 0xA8;
pub const FW_VERSION: u8 = 0xA9;
pub const SLEEP_MODE: u8 = 0xE5;
pub const MOTION_MASK: u8 = 0xEC;
pub const IRQ_PULSE_WIDTH: u8 = 0xED;
pub const AUTO_SLEEP_TIME: u8 = 0xF9;
pub const IRQ_CTL: u8 = 0xFA;
pub const LONG_PRESS_TIME: u8 = 0xFC;
pub const DIS_AUTO_SLEEP: u8 = 0xFE;

/// Value that enters deep sleep; only reset wakes the controller.
pub const DEEP_SLEEP: u8 = 0x03;

/// Gesture reported by the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    None,
    SlideUp,
    SlideDown,
    SlideLeft,
    SlideRight,
    SingleClick,
    DoubleClick,
    LongPress,
    Unknown,
}

impl Gesture {
    pub const fn from_bits(value: u8) -> Self {
        match value {
            0x00 => Self::None,
            0x01 => Self::SlideUp,
            0x02 => Self::SlideDown,
            0x03 => Self::SlideLeft,
            0x04 => Self::SlideRight,
            0x05 => Self::SingleClick,
            0x0B => Self::DoubleClick,
            0x0C => Self::LongPress,
            _ => Self::Unknown,
        }
    }
}

/// Touch event encoded in the upper bits of [`XPOS_H`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchEvent {
    Down,
    Up,
    Contact,
    None,
}

impl TouchEvent {
    pub const fn from_bits(value: u8) -> Self {
        match value & 0b11 {
            0b00 => Self::Down,
            0b01 => Self::Up,
            0b10 => Self::Contact,
            _ => Self::None,
        }
    }
}

/// One decoded touch report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Touch {
    pub gesture: Gesture,
    pub event: TouchEvent,
    pub fingers: u8,
    pub x: u16,
    pub y: u16,
}

/// CST820B driver.
pub struct Cst820<I2C> {
    i2c: I2C,
}

impl<I2C> Cst820<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C) -> Self {
        Self { i2c }
    }

    /// Reads one touch report; returns `None` when no finger is present.
    pub fn read_touch(&mut self) -> Result<Option<Touch>, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 6];
        self.read_bytes(GESTURE_ID, &mut bytes)?;
        if bytes[1] == 0 {
            return Ok(None);
        }
        let x = ((bytes[2] & 0x0F) as u16) << 8 | u16::from(bytes[3]);
        let y = ((bytes[4] & 0x0F) as u16) << 8 | u16::from(bytes[5]);
        Ok(Some(Touch {
            gesture: Gesture::from_bits(bytes[0]),
            event: TouchEvent::from_bits(bytes[2] >> 6),
            fingers: bytes[1],
            x,
            y,
        }))
    }

    /// Reads the contiguous chip ID, project ID, and firmware version block.
    ///
    /// The controller only acknowledges a three-byte burst at CHIP_ID;
    /// single-byte reads at CHIP_ID, PROJ_ID, or FW_VERSION NACK.
    pub fn read_identity(&mut self) -> Result<(u8, u8, u8), DriverError<I2C::Error>> {
        let mut bytes = [0u8; 3];
        self.read_bytes(CHIP_ID, &mut bytes)?;
        Ok((bytes[0], bytes[1], bytes[2]))
    }

    pub fn read_chip_id(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        Ok(self.read_identity()?.0)
    }

    pub fn read_project_id(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        Ok(self.read_identity()?.1)
    }

    pub fn read_firmware_version(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        Ok(self.read_identity()?.2)
    }

    /// Disables automatic standby entry while the firmware polls touch.
    pub fn disable_auto_sleep(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(DIS_AUTO_SLEEP, 0x01)
    }

    /// Re-enables automatic standby entry.
    pub fn enable_auto_sleep(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(DIS_AUTO_SLEEP, 0x00)
    }

    /// Puts the controller into deep sleep.
    pub fn enter_deep_sleep(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(SLEEP_MODE, DEEP_SLEEP)
    }

    /// Enables continuous scrolling and double-click gesture detection.
    pub fn set_motion_mask(
        &mut self,
        continuous_lr: bool,
        continuous_ud: bool,
        double_click: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        let mut value = 0;
        if continuous_lr {
            value |= 0x04;
        }
        if continuous_ud {
            value |= 0x02;
        }
        if double_click {
            value |= 0x01;
        }
        self.write_byte(MOTION_MASK, value)
    }

    /// Sets the interrupt low-pulse width in 0.1 ms units.
    pub fn set_irq_pulse_width(&mut self, width: u8) -> Result<(), DriverError<I2C::Error>> {
        if width == 0 || width > 200 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(IRQ_PULSE_WIDTH, width)
    }

    /// Sets the automatic standby delay in seconds.
    pub fn set_auto_sleep_time(&mut self, seconds: u8) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(AUTO_SLEEP_TIME, seconds)
    }

    /// Sets the long-press threshold in seconds.
    pub fn set_long_press_time(&mut self, seconds: u8) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(LONG_PRESS_TIME, seconds)
    }

    fn write_byte(&mut self, register: u8, value: u8) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write(ADDRESS, &[register, value])?;
        Ok(())
    }

    fn read_bytes(
        &mut self,
        register: u8,
        bytes: &mut [u8],
    ) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write_read(ADDRESS, &[register], bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use embedded_hal::i2c::{ErrorType, I2c};

    use super::*;

    struct MockI2c {
        writes: Vec<(u8, Vec<u8>)>,
        reads: Vec<(u8, Vec<u8>)>,
    }

    impl MockI2c {
        fn new() -> Self {
            Self {
                writes: Vec::new(),
                reads: Vec::new(),
            }
        }

        fn fill(&self, register: u8, bytes: &mut [u8]) {
            bytes.fill(0);
            if let Some((_, data)) = self.reads.iter().find(|(reg, _)| *reg == register) {
                let len = bytes.len().min(data.len());
                bytes[..len].copy_from_slice(&data[..len]);
            }
        }
    }

    impl ErrorType for MockI2c {
        type Error = core::convert::Infallible;
    }

    impl I2c for MockI2c {
        fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Self::Error> {
            self.writes.push((address, Vec::from(bytes)));
            Ok(())
        }

        fn read(&mut self, address: u8, bytes: &mut [u8]) -> Result<(), Self::Error> {
            self.fill(address, bytes);
            Ok(())
        }

        fn write_read(
            &mut self,
            _address: u8,
            bytes: &[u8],
            buffer: &mut [u8],
        ) -> Result<(), Self::Error> {
            self.fill(bytes[0], buffer);
            Ok(())
        }

        fn transaction(
            &mut self,
            _address: u8,
            _operations: &mut [embedded_hal::i2c::Operation<'_>],
        ) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    fn driver() -> Cst820<MockI2c> {
        Cst820::new(MockI2c::new())
    }

    #[test]
    fn touch_report_decodes_gesture_event_and_coordinates() {
        let mut touch = driver();
        touch
            .i2c
            .reads
            .push((GESTURE_ID, Vec::from([0x05, 0x01, 0x95, 0x34, 0x00, 0x56])));
        assert_eq!(
            touch.read_touch().unwrap(),
            Some(Touch {
                gesture: Gesture::SingleClick,
                event: TouchEvent::Contact,
                fingers: 1,
                x: 0x0534,
                y: 0x0056,
            })
        );
    }

    #[test]
    fn no_finger_returns_none() {
        let mut touch = driver();
        touch
            .i2c
            .reads
            .push((GESTURE_ID, Vec::from([0x00, 0x00, 0x00, 0x00, 0x00, 0x00])));
        assert_eq!(touch.read_touch().unwrap(), None);
    }

    #[test]
    fn disable_auto_sleep_writes_nonzero() {
        let mut touch = driver();
        touch.disable_auto_sleep().unwrap();
        assert_eq!(
            touch.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([DIS_AUTO_SLEEP, 0x01]))])
        );
    }

    #[test]
    fn motion_mask_packs_three_low_bits() {
        let mut touch = driver();
        touch.set_motion_mask(true, false, true).unwrap();
        assert_eq!(
            touch.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([MOTION_MASK, 0x05]))])
        );
    }

    #[test]
    fn deep_sleep_uses_three() {
        let mut touch = driver();
        touch.enter_deep_sleep().unwrap();
        assert_eq!(
            touch.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([SLEEP_MODE, DEEP_SLEEP]))])
        );
    }

    #[test]
    fn chip_and_firmware_identity_reads() {
        let mut touch = driver();
        touch
            .i2c
            .reads
            .push((CHIP_ID, Vec::from([0xB6, 0x77, 0x02])));
        assert_eq!(touch.read_identity().unwrap(), (0xB6, 0x77, 0x02));
        assert_eq!(touch.read_chip_id().unwrap(), 0xB6);
        assert_eq!(touch.read_project_id().unwrap(), 0x77);
        assert_eq!(touch.read_firmware_version().unwrap(), 0x02);
    }

    #[test]
    fn irq_pulse_width_validates_range() {
        let mut touch = driver();
        assert!(matches!(
            touch.set_irq_pulse_width(0),
            Err(DriverError::InvalidInput)
        ));
        touch.set_irq_pulse_width(10).unwrap();
        assert_eq!(
            touch.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([IRQ_PULSE_WIDTH, 0x0A]))])
        );
    }
}
