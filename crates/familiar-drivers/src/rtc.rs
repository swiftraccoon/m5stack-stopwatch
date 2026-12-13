//! Epson RX8130CE real-time-clock driver.
//!
//! The RX8130CE supplies wall-clock time, daily alarms, wake timers, and
//! oscillator-stop detection. Time registers use BCD and the weekday register is a
//! one-hot bit mask. Register addresses and bit layouts follow the RX8130CE
//! application manual.

use embedded_hal::{delay::DelayNs, i2c::I2c};

use crate::DriverError;

/// Fixed 7-bit I²C address.
pub const ADDRESS: u8 = 0x32;

pub const SEC: u8 = 0x10;
pub const MIN: u8 = 0x11;
pub const HOUR: u8 = 0x12;
pub const WEEK: u8 = 0x13;
pub const DAY: u8 = 0x14;
pub const MONTH: u8 = 0x15;
pub const YEAR: u8 = 0x16;
pub const MIN_ALARM: u8 = 0x17;
pub const HOUR_ALARM: u8 = 0x18;
pub const WEEK_ALARM: u8 = 0x19;
pub const TIMER_0: u8 = 0x1A;
pub const TIMER_1: u8 = 0x1B;
pub const EXTENSION: u8 = 0x1C;
pub const FLAG: u8 = 0x1D;
pub const CONTROL_0: u8 = 0x1E;
pub const CONTROL_1: u8 = 0x1F;
pub const DIGITAL_OFFSET: u8 = 0x30;
pub const EXTENSION_1: u8 = 0x31;

// Writing one preserves a latched flag. Bit 6 is reserved and VBFF is read-only.
const VBLF: u8 = 0x80;
const UF: u8 = 0x20;
const TF: u8 = 0x10;
const AF: u8 = 0x08;
const RSF: u8 = 0x04;
const VLF: u8 = 0x02;
const VBFF: u8 = 0x01;
const POWER_FLAGS: u8 = VBLF | RSF | VLF;

const TEST: u8 = 0x80;
const STOP: u8 = 0x40;
const FOUT_SELECTION: u8 = 0xc0;

/// Weekday register is one-hot.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weekday {
    Sunday = 0x01,
    Monday = 0x02,
    Tuesday = 0x04,
    Wednesday = 0x08,
    Thursday = 0x10,
    Friday = 0x20,
    Saturday = 0x40,
}

impl Weekday {
    pub const fn register_value(self) -> u8 {
        self as u8
    }

    pub const fn from_register(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Self::Sunday),
            0x02 => Some(Self::Monday),
            0x04 => Some(Self::Tuesday),
            0x08 => Some(Self::Wednesday),
            0x10 => Some(Self::Thursday),
            0x20 => Some(Self::Friday),
            0x40 => Some(Self::Saturday),
            _ => None,
        }
    }
}

/// Calendar time with a two-digit year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub second: u8,
    pub minute: u8,
    pub hour: u8,
    pub weekday: Weekday,
    pub day: u8,
    pub month: u8,
    pub year: u8,
}

impl DateTime {
    /// Parses local time from `date +%y%m%d%w%H%M%S` (Sunday is 0).
    pub fn from_local_timestamp(value: &str) -> Option<Self> {
        let digits = value.as_bytes();
        if digits.len() != 13 || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let pair = |i: usize| (digits[i] - b'0') * 10 + (digits[i + 1] - b'0');
        let weekday = Weekday::from_register(1_u8.checked_shl(u32::from(digits[6] - b'0'))?)?;
        Self::new(
            pair(11),
            pair(9),
            pair(7),
            weekday,
            pair(4),
            pair(2),
            pair(0),
        )
    }

    /// Builds a valid date/time, or `None` when a field is outside the calendar.
    pub const fn new(
        second: u8,
        minute: u8,
        hour: u8,
        weekday: Weekday,
        day: u8,
        month: u8,
        year: u8,
    ) -> Option<Self> {
        if second > 59
            || minute > 59
            || hour > 23
            || day == 0
            || month == 0
            || month > 12
            || year > 99
        {
            return None;
        }
        if day > days_in_month(year, month) {
            return None;
        }
        Some(Self {
            second,
            minute,
            hour,
            weekday,
            day,
            month,
            year,
        })
    }

    pub const fn is_valid(self) -> bool {
        Self::new(
            self.second,
            self.minute,
            self.hour,
            self.weekday,
            self.day,
            self.month,
            self.year,
        )
        .is_some()
    }

    /// Encodes the seven calendar registers in order: SEC, MIN, HOUR, WEEK, DAY, MONTH, YEAR.
    pub const fn to_rtc_bytes(self) -> [u8; 7] {
        [
            encode_bcd(self.second),
            encode_bcd(self.minute),
            encode_bcd(self.hour),
            self.weekday.register_value(),
            encode_bcd(self.day),
            encode_bcd(self.month),
            encode_bcd(self.year),
        ]
    }

    /// Decodes the seven calendar registers, validating the weekday mask and calendar.
    pub fn from_rtc_bytes(bytes: &[u8; 7]) -> Option<Self> {
        // Range checks alone would accept e.g. 0x1A as 20 seconds.
        if bytes.iter().any(|byte| byte >> 4 > 9 || byte & 0x0f > 9) {
            return None;
        }
        let weekday = Weekday::from_register(bytes[3])?;
        Self::new(
            decode_bcd(bytes[0]),
            decode_bcd(bytes[1]),
            decode_bcd(bytes[2]),
            weekday,
            decode_bcd(bytes[4]),
            decode_bcd(bytes[5]),
            decode_bcd(bytes[6]),
        )
    }
}

/// RX8130CE flag register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    /// VBLF records a low backup supply voltage.
    pub backup_voltage_low: bool,
    pub update: bool,
    pub timer: bool,
    pub alarm: bool,
    /// RSF records a drop in VDD below the reset detection threshold.
    pub supply_voltage_dropped: bool,
    /// VLF invalidates the calendar even after oscillation resumes.
    pub oscillator_stop_detected: bool,
    /// VBFF reports that VBAT reached the configured full-charge threshold.
    pub backup_fully_charged: bool,
}

impl Flags {
    pub const fn decode(value: u8) -> Self {
        Self {
            backup_voltage_low: value & VBLF != 0,
            update: value & UF != 0,
            timer: value & TF != 0,
            alarm: value & AF != 0,
            supply_voltage_dropped: value & RSF != 0,
            oscillator_stop_detected: value & VLF != 0,
            backup_fully_charged: value & VBFF != 0,
        }
    }
}

/// Encodes a value as packed BCD.
pub const fn encode_bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

/// Decodes packed BCD.
pub const fn decode_bcd(value: u8) -> u8 {
    ((value >> 4) * 10) + (value & 0x0F)
}

const fn days_in_month(year: u8, month: u8) -> u8 {
    match month {
        2 => {
            if year.is_multiple_of(4) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// RX8130CE driver.
pub struct Rx8130<I2C> {
    i2c: I2C,
}

struct ClockSample {
    time: Option<DateTime>,
    flags: Flags,
    control: u8,
    extension: u8,
}

impl<I2C> Rx8130<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C) -> Self {
        Self { i2c }
    }

    /// Reads the calendar and status in one transaction, leaving all flags intact.
    ///
    /// Returns [`DriverError::InvalidData`] for a malformed calendar, a recorded
    /// oscillator stop, or a clock in STOP or TEST mode.
    pub fn read_time(&mut self) -> Result<DateTime, DriverError<I2C::Error>> {
        self.sample()?.time.ok_or(DriverError::InvalidData)
    }

    fn sample(&mut self) -> Result<ClockSample, DriverError<I2C::Error>> {
        let mut bytes = [0u8; (CONTROL_0 - SEC + 1) as usize];
        self.read_bytes(SEC, &mut bytes)?;
        let flags = Flags::decode(bytes[(FLAG - SEC) as usize]);
        let control = bytes[(CONTROL_0 - SEC) as usize];
        let time = if flags.oscillator_stop_detected || control & (STOP | TEST) != 0 {
            None
        } else {
            bytes.first_chunk().and_then(DateTime::from_rtc_bytes)
        };
        Ok(ClockSample {
            time,
            flags,
            control,
            extension: bytes[(EXTENSION - SEC) as usize],
        })
    }

    /// Sets and verifies a missing calendar. Returns `false` without writing
    /// if the clock is already valid, even after a VDD dip (RSF).
    ///
    /// An oscillator failure (VLF) requires clock-only initialization. This
    /// disables stale interrupts, timers and offset correction. CONTROL_1 is
    /// left alone because even a pulse on INIEN changes backup switching.
    pub fn set_time_if_invalid(
        &mut self,
        time: DateTime,
        delay: &mut impl DelayNs,
    ) -> Result<bool, DriverError<I2C::Error>> {
        if !time.is_valid() {
            return Err(DriverError::InvalidInput);
        }
        let sample = self.sample()?;
        if sample.time.is_some() {
            return Ok(false);
        }
        if sample.flags.oscillator_stop_detected {
            // Epson §§10.1 and 18.4. Allow the full crystal start time, keep
            // FOUT as wired and leave VLF latched through any failed write.
            delay.delay_ms(1_000);
            self.write_byte(DIGITAL_OFFSET, 0)?;
            self.write_byte(EXTENSION, (sample.extension & FOUT_SELECTION) | 0x04)?;
            self.write_calendar(time, 0)?;
            let mut calendar = [0; 7];
            self.read_bytes(SEC, &mut calendar)?;
            if calendar != time.to_rtc_bytes() {
                return Err(DriverError::InvalidData);
            }
            self.write_byte(FLAG, VBLF | UF | TF | AF | RSF)?;
        } else {
            self.write_calendar(time, sample.control)?;
        }
        if self.read_time()? != time {
            return Err(DriverError::InvalidData);
        }
        Ok(true)
    }

    /// Writes the calendar registers as one contiguous transaction.
    ///
    /// CONTROL_0 STOP (bit 6) is asserted before the seven-byte write and
    /// released afterward so the calendar updates atomically.
    pub fn set_time(&mut self, time: DateTime) -> Result<(), DriverError<I2C::Error>> {
        if !time.is_valid() {
            return Err(DriverError::InvalidInput);
        }
        let control = self.read_byte(CONTROL_0)?;
        self.write_calendar(time, control)
    }

    fn write_calendar(
        &mut self,
        time: DateTime,
        control: u8,
    ) -> Result<(), DriverError<I2C::Error>> {
        let running = control & !(TEST | STOP);
        let result = self
            .write_byte(CONTROL_0, running | STOP)
            .and_then(|()| self.write_bytes(SEC, &time.to_rtc_bytes()));
        // Even a failed STOP transaction may have reached the device.
        let resume = self.write_byte(CONTROL_0, running);
        result.and(resume)
    }

    /// Reads the flag register.
    pub fn read_flags(&mut self) -> Result<Flags, DriverError<I2C::Error>> {
        Ok(Flags::decode(self.read_byte(FLAG)?))
    }

    /// Clears all latched flags, including evidence of oscillator failure.
    /// Only clear VLF after reinitializing the clock with a known time.
    pub fn clear_flags(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(FLAG, 0)
    }

    /// Initializes control, alarm, timer, and offset registers without changing time.
    ///
    /// CONTROL_1 enables register initialization (INIEN bit 4) and backup
    /// charging (CHGEN bit 5), matching M5Unified's RX8130 begin sequence.
    pub fn init_control_registers(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(CONTROL_1, 0x30)?;
        self.write_byte(DIGITAL_OFFSET, 0x00)?;
        self.write_byte(CONTROL_0, 0x00)?;
        let mut extension = self.read_byte(EXTENSION)?;
        extension &= !0x10;
        self.write_byte(EXTENSION, extension)?;
        self.write_byte(MIN_ALARM, 0x00)?;
        self.write_byte(HOUR_ALARM, 0x00)?;
        self.write_byte(WEEK_ALARM, 0x00)?;
        self.write_bytes(TIMER_0, &[0x00, 0x00])?;
        self.write_byte(EXTENSION_1, 0x00)?;
        // Acknowledge pending events while preserving the clock's power history.
        self.write_byte(FLAG, POWER_FLAGS)
    }

    /// Enables a daily alarm at `hour:minute`; week/day comparison is ignored.
    pub fn set_daily_alarm(&mut self, hour: u8, minute: u8) -> Result<(), DriverError<I2C::Error>> {
        if hour > 23 || minute > 59 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(MIN_ALARM, encode_bcd(minute))?;
        self.write_byte(HOUR_ALARM, encode_bcd(hour))?;
        self.write_byte(WEEK_ALARM, 0x80)?;
        self.update_bit(CONTROL_0, 3, true)
    }

    /// Disables the alarm interrupt and acknowledges only the alarm event.
    pub fn disable_alarm(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.update_bit(CONTROL_0, 3, false)?;
        self.write_byte(FLAG, POWER_FLAGS | UF | TF)
    }

    /// Starts a wake timer in seconds using the 1 Hz source clock.
    pub fn set_wake_timer(&mut self, seconds: u16) -> Result<(), DriverError<I2C::Error>> {
        if seconds == 0 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(EXTENSION, 0x02)?;
        self.write_bytes(TIMER_0, &seconds.to_le_bytes())?;
        self.write_byte(EXTENSION, 0x12)?;
        self.update_bit(CONTROL_0, 4, true)
    }

    /// Starts a wake timer in minutes using the 1/60 Hz source clock.
    pub fn set_wake_timer_minutes(&mut self, minutes: u16) -> Result<(), DriverError<I2C::Error>> {
        if minutes == 0 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(EXTENSION, 0x03)?;
        self.write_bytes(TIMER_0, &minutes.to_le_bytes())?;
        self.write_byte(EXTENSION, 0x13)?;
        self.update_bit(CONTROL_0, 4, true)
    }

    /// Stops the wake timer and disables its interrupt output.
    pub fn cancel_wake_timer(&mut self) -> Result<(), DriverError<I2C::Error>> {
        let mut extension = self.read_byte(EXTENSION)?;
        extension &= !0x10;
        self.write_byte(EXTENSION, extension)?;
        self.update_bit(CONTROL_0, 4, false)
    }

    /// Enables or disables backup-battery charging.
    pub fn set_backup_charge_enabled(
        &mut self,
        enabled: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        self.update_bit(CONTROL_1, 5, enabled)
    }

    /// Executes the RX8130CE software-reset sequence from the datasheet
    /// (figure 43): write CONTROL_0 0x00 then 0x80, followed by the vendor
    /// register writes. The caller must wait 125 ms afterward.
    pub fn software_reset(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(CONTROL_0, 0x00)?;
        self.write_byte(CONTROL_0, 0x80)?;
        self.write_byte(0x50, 0x6C)?;
        self.write_byte(0x53, 0x01)?;
        self.write_byte(0x66, 0x03)?;
        self.write_byte(0x6B, 0x02)?;
        self.write_byte(0x6B, 0x01)
    }

    fn write_byte(&mut self, register: u8, value: u8) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write(ADDRESS, &[register, value])?;
        Ok(())
    }

    fn write_bytes(&mut self, register: u8, bytes: &[u8]) -> Result<(), DriverError<I2C::Error>> {
        let mut buffer = [0u8; 8];
        if bytes.len() + 1 > buffer.len() {
            return Err(DriverError::InvalidInput);
        }
        buffer[0] = register;
        buffer[1..1 + bytes.len()].copy_from_slice(bytes);
        self.i2c.write(ADDRESS, &buffer[..1 + bytes.len()])?;
        Ok(())
    }

    fn read_byte(&mut self, register: u8) -> Result<u8, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 1];
        self.read_bytes(register, &mut bytes)?;
        Ok(bytes[0])
    }

    fn read_bytes(
        &mut self,
        register: u8,
        bytes: &mut [u8],
    ) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write_read(ADDRESS, &[register], bytes)?;
        Ok(())
    }

    fn update_bit(
        &mut self,
        register: u8,
        bit: u8,
        set: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        let mut value = self.read_byte(register)?;
        let mask = 1u8 << bit;
        if set {
            value |= mask;
        } else {
            value &= !mask;
        }
        self.write_byte(register, value)
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use embedded_hal::i2c::{ErrorType, I2c};

    use super::*;

    struct MockI2c {
        fail_calendar: bool,
        fail_read: bool,
        writes: Vec<(u8, Vec<u8>)>,
        reads: Vec<(u8, Vec<u8>)>,
    }

    impl MockI2c {
        fn new() -> Self {
            Self {
                fail_calendar: false,
                fail_read: false,
                writes: Vec::new(),
                reads: Vec::new(),
            }
        }

        fn fill(&mut self, register: u8, bytes: &mut [u8]) {
            bytes.fill(0);
            if let Some(index) = self.reads.iter().position(|(reg, _)| *reg == register) {
                let (_, data) = self.reads.remove(index);
                bytes.copy_from_slice(&data);
            }
        }
    }

    impl ErrorType for MockI2c {
        type Error = embedded_hal::i2c::ErrorKind;
    }

    impl I2c for MockI2c {
        fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Self::Error> {
            self.writes.push((address, Vec::from(bytes)));
            if self.fail_calendar && bytes[0] == SEC {
                return Err(embedded_hal::i2c::ErrorKind::Bus);
            }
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
            if self.fail_read {
                return Err(embedded_hal::i2c::ErrorKind::Bus);
            }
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

    fn driver() -> Rx8130<MockI2c> {
        Rx8130::new(MockI2c::new())
    }

    #[derive(Default)]
    struct Delay(u64);

    impl DelayNs for Delay {
        fn delay_ns(&mut self, ns: u32) {
            self.0 += u64::from(ns);
        }
    }

    #[test]
    fn bcd_roundtrip() {
        for value in [0, 1, 9, 10, 42, 59, 99] {
            assert_eq!(decode_bcd(encode_bcd(value)), value);
        }
        assert_eq!(encode_bcd(59), 0x59);
        assert_eq!(decode_bcd(0x59), 59);
    }

    #[test]
    fn leap_day_validation() {
        assert!(DateTime::new(0, 0, 0, Weekday::Monday, 29, 2, 24).is_some());
        assert!(DateTime::new(0, 0, 0, Weekday::Monday, 29, 2, 25).is_none());
        assert!(DateTime::new(0, 0, 0, Weekday::Monday, 31, 4, 26).is_none());
    }

    #[test]
    fn weekday_mask_roundtrip() {
        assert_eq!(Weekday::from_register(0x02), Some(Weekday::Monday));
        assert_eq!(Weekday::from_register(0x03), None);
        assert_eq!(Weekday::Saturday.register_value(), 0x40);
    }

    #[test]
    fn local_timestamp_uses_sunday_zero_and_rejects_malformed_input() {
        assert_eq!(
            DateTime::from_local_timestamp("2612060235959"),
            DateTime::new(59, 59, 23, Weekday::Sunday, 6, 12, 26)
        );
        assert_eq!(
            DateTime::from_local_timestamp("2402294000000"),
            DateTime::new(0, 0, 0, Weekday::Thursday, 29, 2, 24)
        );
        for invalid in [
            "",
            "261206023595",
            "26120602359599",
            "261206023595x",
            "2612067235959",
            "2612069235959",
            "2602290235959",
            "2612060240000",
        ] {
            assert_eq!(DateTime::from_local_timestamp(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn calendar_bytes_roundtrip() {
        let time = DateTime::new(15, 30, 10, Weekday::Monday, 7, 12, 26).unwrap();
        assert_eq!(
            time.to_rtc_bytes(),
            [0x15, 0x30, 0x10, 0x02, 0x07, 0x12, 0x26]
        );
        assert_eq!(DateTime::from_rtc_bytes(&time.to_rtc_bytes()), Some(time));
        let mut invalid = time.to_rtc_bytes();
        invalid[0] = 0x1a;
        assert_eq!(DateTime::from_rtc_bytes(&invalid), None);
        invalid = time.to_rtc_bytes();
        invalid[6] = 0x0f;
        assert_eq!(DateTime::from_rtc_bytes(&invalid), None);
    }

    fn sample(flags: u8, control: u8) -> (u8, Vec<u8>) {
        let mut sample = [0; 15];
        sample[..7].copy_from_slice(&[0x15, 0x30, 0x10, 0x02, 0x07, 0x12, 0x26]);
        sample[12] = 0xd1;
        sample[13] = flags;
        sample[14] = control;
        (SEC, Vec::from(sample))
    }

    fn clock_with_status(flags: u8, control: u8) -> Rx8130<MockI2c> {
        let mut rtc = driver();
        rtc.i2c.reads.push(sample(flags, control));
        rtc
    }

    #[test]
    fn valid_calendar_survives_supply_and_charge_events() {
        for flags in [0x00, 0x01, 0x04, 0x80] {
            let mut rtc = clock_with_status(flags, 0x18);
            assert_eq!(
                rtc.read_time().unwrap(),
                DateTime::new(15, 30, 10, Weekday::Monday, 7, 12, 26).unwrap()
            );
            assert!(rtc.i2c.writes.is_empty());
        }
    }

    #[test]
    fn valid_bcd_cannot_override_oscillator_failure_stop_or_test_mode() {
        for (flags, control) in [(0x02, 0), (0x26, 0), (0, 0x40), (0, 0x80)] {
            let mut rtc = clock_with_status(flags, control);
            assert!(matches!(rtc.read_time(), Err(DriverError::InvalidData)));
            assert!(rtc.i2c.writes.is_empty());
        }
    }

    #[test]
    fn stale_timestamp_cannot_reset_a_valid_clock_or_hide_a_bus_fault() {
        let old = DateTime::from_local_timestamp("2402294000000").unwrap();
        let mut rtc = clock_with_status(RSF | VBLF, 0x18);
        let mut delay = Delay::default();
        assert!(!rtc.set_time_if_invalid(old, &mut delay).unwrap());
        rtc.i2c.fail_read = true;
        assert!(matches!(
            rtc.set_time_if_invalid(old, &mut delay),
            Err(DriverError::I2c(_))
        ));
        assert_eq!(delay.0, 0);
        assert!(rtc.i2c.writes.is_empty());
    }

    #[test]
    fn oscillator_recovery_preserves_backup_settings_and_clears_only_vlf() {
        let time = DateTime::from_local_timestamp("2612071103015").unwrap();
        let mut rtc = clock_with_status(VLF | RSF | UF, 0x38);
        rtc.i2c.reads.push((SEC, Vec::from(time.to_rtc_bytes())));
        rtc.i2c.reads.push(sample(RSF | UF, 0));
        let mut delay = Delay::default();
        assert!(rtc.set_time_if_invalid(time, &mut delay).unwrap());
        assert_eq!(delay.0, 1_000_000_000);
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([DIGITAL_OFFSET, 0])),
                (ADDRESS, Vec::from([EXTENSION, 0xc4])),
                (ADDRESS, Vec::from([CONTROL_0, STOP])),
                (
                    ADDRESS,
                    Vec::from([SEC, 0x15, 0x30, 0x10, 0x02, 0x07, 0x12, 0x26])
                ),
                (ADDRESS, Vec::from([CONTROL_0, 0])),
                (ADDRESS, Vec::from([FLAG, 0xbc])),
            ])
        );
    }

    #[test]
    fn failed_calendar_write_or_readback_leaves_oscillator_failure_latched() {
        let time = DateTime::from_local_timestamp("2612071103015").unwrap();
        for fail_write in [false, true] {
            let mut rtc = clock_with_status(VLF, 0);
            rtc.i2c.fail_calendar = fail_write;
            assert!(
                rtc.set_time_if_invalid(time, &mut Delay::default())
                    .is_err()
            );
            assert_eq!(
                rtc.i2c.writes.last(),
                Some(&(ADDRESS, Vec::from([CONTROL_0, 0])))
            );
            assert!(rtc.i2c.writes.iter().all(|(_, bytes)| bytes[0] != FLAG));
        }
    }

    #[test]
    fn oscillator_that_cannot_restart_fails_verification() {
        let time = DateTime::from_local_timestamp("2612071103015").unwrap();
        let mut rtc = clock_with_status(VLF, 0);
        rtc.i2c.reads.push((SEC, Vec::from(time.to_rtc_bytes())));
        rtc.i2c.reads.push(sample(VLF, 0));
        assert!(matches!(
            rtc.set_time_if_invalid(time, &mut Delay::default()),
            Err(DriverError::InvalidData)
        ));
    }

    #[test]
    fn stopped_clock_needs_only_a_calendar_write_and_restart() {
        let time = DateTime::from_local_timestamp("2612071103015").unwrap();
        let mut rtc = clock_with_status(RSF, TEST | STOP | 0x18);
        rtc.i2c.reads.push(sample(RSF, 0x18));
        let mut delay = Delay::default();
        assert!(rtc.set_time_if_invalid(time, &mut delay).unwrap());
        assert_eq!(delay.0, 0);
        assert_eq!(rtc.i2c.writes.len(), 3);
        assert_eq!(rtc.i2c.writes[0].1, [CONTROL_0, STOP | 0x18]);
        assert_eq!(rtc.i2c.writes[2].1, [CONTROL_0, 0x18]);
    }

    #[test]
    fn set_time_stops_the_counter_around_the_calendar_block() {
        let mut rtc = driver();
        let time = DateTime::new(15, 30, 10, Weekday::Monday, 7, 12, 26).unwrap();
        rtc.set_time(time).unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([CONTROL_0, 0x40])),
                (
                    ADDRESS,
                    Vec::from([SEC, 0x15, 0x30, 0x10, 0x02, 0x07, 0x12, 0x26])
                ),
                (ADDRESS, Vec::from([CONTROL_0, 0x00])),
            ])
        );
    }

    #[test]
    fn failed_calendar_burst_still_releases_stop() {
        let mut rtc = driver();
        rtc.i2c.fail_calendar = true;
        rtc.i2c.reads.push((CONTROL_0, Vec::from([0x18])));
        let time = DateTime::new(15, 30, 10, Weekday::Monday, 7, 12, 26).unwrap();
        assert!(matches!(rtc.set_time(time), Err(DriverError::I2c(_))));
        assert_eq!(
            rtc.i2c.writes.last(),
            Some(&(ADDRESS, Vec::from([CONTROL_0, 0x18])))
        );
    }

    #[test]
    fn flags_decode_individual_bits() {
        for bit in 0..8 {
            let flags = Flags::decode(1 << bit);
            assert_eq!(flags.backup_voltage_low, bit == 7);
            assert_eq!(flags.update, bit == 5);
            assert_eq!(flags.timer, bit == 4);
            assert_eq!(flags.alarm, bit == 3);
            assert_eq!(flags.supply_voltage_dropped, bit == 2);
            assert_eq!(flags.oscillator_stop_detected, bit == 1);
            assert_eq!(flags.backup_fully_charged, bit == 0);
        }
    }

    #[test]
    fn daily_alarm_sets_minute_hour_and_interrupt() {
        let mut rtc = driver();
        rtc.set_daily_alarm(7, 30).unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([MIN_ALARM, 0x30])),
                (ADDRESS, Vec::from([HOUR_ALARM, 0x07])),
                (ADDRESS, Vec::from([WEEK_ALARM, 0x80])),
                (ADDRESS, Vec::from([CONTROL_0, 0x08])),
            ])
        );
    }

    #[test]
    fn disabling_alarm_preserves_other_events_and_power_history() {
        let mut rtc = driver();
        rtc.i2c.reads.push((CONTROL_0, Vec::from([0x38])));
        rtc.disable_alarm().unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([CONTROL_0, 0x30])),
                (ADDRESS, Vec::from([FLAG, 0xb6])),
            ])
        );
    }

    #[test]
    fn wake_timer_uses_one_hz_source_and_arms() {
        let mut rtc = driver();
        rtc.set_wake_timer(3600).unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([EXTENSION, 0x02])),
                (ADDRESS, Vec::from([TIMER_0, 0x10, 0x0E])),
                (ADDRESS, Vec::from([EXTENSION, 0x12])),
                (ADDRESS, Vec::from([CONTROL_0, 0x10])),
            ])
        );
    }

    #[test]
    fn wake_timer_minutes_uses_one_sixtieth_source() {
        let mut rtc = driver();
        rtc.set_wake_timer_minutes(60).unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([EXTENSION, 0x03])),
                (ADDRESS, Vec::from([TIMER_0, 0x3C, 0x00])),
                (ADDRESS, Vec::from([EXTENSION, 0x13])),
                (ADDRESS, Vec::from([CONTROL_0, 0x10])),
            ])
        );
    }

    #[test]
    fn cancel_wake_timer_clears_enable_bits() {
        let mut rtc = driver();
        rtc.i2c.reads.push((EXTENSION, Vec::from([0x12])));
        rtc.cancel_wake_timer().unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([EXTENSION, 0x02])),
                (ADDRESS, Vec::from([CONTROL_0, 0x00])),
            ])
        );
    }

    #[test]
    fn init_enables_backup_charge_and_clears_timer_enable() {
        let mut rtc = driver();
        rtc.i2c.reads.push((EXTENSION, Vec::from([0x10])));
        rtc.init_control_registers().unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([CONTROL_1, 0x30])),
                (ADDRESS, Vec::from([DIGITAL_OFFSET, 0x00])),
                (ADDRESS, Vec::from([CONTROL_0, 0x00])),
                (ADDRESS, Vec::from([EXTENSION, 0x00])),
                (ADDRESS, Vec::from([MIN_ALARM, 0x00])),
                (ADDRESS, Vec::from([HOUR_ALARM, 0x00])),
                (ADDRESS, Vec::from([WEEK_ALARM, 0x00])),
                (ADDRESS, Vec::from([TIMER_0, 0x00, 0x00])),
                (ADDRESS, Vec::from([EXTENSION_1, 0x00])),
                (ADDRESS, Vec::from([FLAG, 0x86])),
            ])
        );
    }

    #[test]
    fn backup_charge_uses_control_bit_five() {
        let mut rtc = driver();
        rtc.set_backup_charge_enabled(true).unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([CONTROL_1, 0x20]))])
        );
    }

    #[test]
    fn software_reset_writes_manufacturer_sequence() {
        let mut rtc = driver();
        rtc.software_reset().unwrap();
        assert_eq!(
            rtc.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([CONTROL_0, 0x00])),
                (ADDRESS, Vec::from([CONTROL_0, 0x80])),
                (ADDRESS, Vec::from([0x50, 0x6C])),
                (ADDRESS, Vec::from([0x53, 0x01])),
                (ADDRESS, Vec::from([0x66, 0x03])),
                (ADDRESS, Vec::from([0x6B, 0x02])),
                (ADDRESS, Vec::from([0x6B, 0x01])),
            ])
        );
    }
}
