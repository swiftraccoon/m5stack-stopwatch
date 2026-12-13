//! M5IOE1 GPIO expander driver.
//!
//! The M5IOE1 controls the StopWatch reset lines, AMOLED rail, audio power,
//! speaker enable, and vibration motor PWM. Register addresses and bit layouts
//! follow the M5IOE1 I²C control protocol.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::{DriverError, wait_for_register};

/// Default 7-bit I²C address used by the StopWatch.
pub const ADDRESS: u8 = 0x4F;

/// Device UID low byte.
pub const UID_L: u8 = 0x00;
/// Device UID high byte.
pub const UID_H: u8 = 0x01;
/// Firmware revision.
pub const REV: u8 = 0x02;
/// GPIO1–GPIO8 direction.
pub const GPIO_M_L: u8 = 0x03;
/// GPIO9–GPIO14 direction.
pub const GPIO_M_H: u8 = 0x04;
/// GPIO1–GPIO8 output level.
pub const GPIO_O_L: u8 = 0x05;
/// GPIO9–GPIO14 output level.
pub const GPIO_O_H: u8 = 0x06;
/// GPIO1–GPIO8 sampled level.
pub const GPIO_I_L: u8 = 0x07;
/// GPIO1–GPIO8 pull-up control.
pub const GPIO_PU_L: u8 = 0x09;
/// GPIO9–GPIO14 pull-up control.
pub const GPIO_PU_H: u8 = 0x0A;
/// GPIO1–GPIO8 pull-down control.
pub const GPIO_PD_L: u8 = 0x0B;
/// GPIO9–GPIO14 pull-down control.
pub const GPIO_PD_H: u8 = 0x0C;
/// GPIO1–GPIO8 drive mode.
pub const GPIO_DRV_L: u8 = 0x13;
/// GPIO9–GPIO14 drive mode.
pub const GPIO_DRV_H: u8 = 0x14;
/// ADC control.
pub const ADC_CTRL: u8 = 0x15;
/// ADC result low byte.
pub const ADC_D_L: u8 = 0x16;
/// ADC result high byte.
pub const ADC_D_H: u8 = 0x17;
/// Temperature control.
pub const TEMP_CTRL: u8 = 0x18;
/// Temperature result low byte.
pub const TEMP_D_L: u8 = 0x19;
/// Temperature result high byte.
pub const TEMP_D_H: u8 = 0x1A;
/// PWM1 duty low byte.
pub const PWM1_L: u8 = 0x1B;
/// PWM1 enable/polarity/duty high byte.
pub const PWM1_H: u8 = 0x1C;
/// PWM frequency low byte.
pub const PWM_FREQ_L: u8 = 0x25;
/// PWM frequency high byte.
pub const PWM_FREQ_H: u8 = 0x26;
/// ADC reference voltage low byte.
pub const REF_VOLTAGE_L: u8 = 0x27;
/// ADC reference voltage high byte.
pub const REF_VOLTAGE_H: u8 = 0x28;
/// Factory-reset command register.
pub const RESET: u8 = 0x29;
/// I²C speed, wake type, pull, and idle sleep.
pub const I2C_CFG: u8 = 0x23;
/// AW8737A pulse control.
pub const PULSE: u8 = 0x90;

/// StopWatch expander functions.
pub const PYB_MUX_CTR: u8 = 1;
pub const PYB_AU_EN: u8 = 3;
pub const PYB_TP_RST: u8 = 4;
pub const PYB_OLED_RST: u8 = 5;
pub const PYB_L3B_EN: u8 = 8;
pub const PYB_MT_PWM: u8 = 9;
pub const PYB_SPK_EN: u8 = 10;

/// Maximum ADC/TEMP poll iterations before returning [`DriverError::Timeout`].
pub const CONVERSION_POLL_LIMIT: u16 = 256;

/// One of the four PWM channels.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PwmChannel {
    One = 1,
    Two = 2,
    Three = 3,
    Four = 4,
}

impl PwmChannel {
    /// Low-byte register for this channel.
    pub const fn low_register(self) -> u8 {
        PWM1_L + (self as u8 - 1) * 2
    }
}

/// One of the four ADC channels.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdcChannel {
    Adc1 = 1,
    Adc2 = 2,
    Adc3 = 3,
    Adc4 = 4,
}

/// GPIO pull configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

/// I²C configuration byte for [`M5Ioe::set_i2c_config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cConfig {
    pub speed_400khz: bool,
    pub wake_rising: bool,
    pub disable_internal_pull: bool,
    pub sleep_seconds: u8,
}

impl I2cConfig {
    pub const fn new(
        speed_400khz: bool,
        wake_rising: bool,
        disable_internal_pull: bool,
        sleep_seconds: u8,
    ) -> Self {
        Self {
            speed_400khz,
            wake_rising,
            disable_internal_pull,
            sleep_seconds,
        }
    }

    /// Encodes the register byte.
    pub const fn encode(self) -> u8 {
        let mut value = self.sleep_seconds & 0x0F;
        if self.speed_400khz {
            value |= 0x10;
        }
        if self.wake_rising {
            value |= 0x20;
        }
        if self.disable_internal_pull {
            value |= 0x40;
        }
        value
    }
}

/// M5IOE1 driver.
pub struct M5Ioe<I2C> {
    i2c: I2C,
    address: u8,
}

impl<I2C> M5Ioe<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C, address: u8) -> Self {
        Self { i2c, address }
    }

    /// The configured 7-bit address.
    pub fn address(&self) -> u8 {
        self.address
    }

    /// Restores factory configuration by writing `0x3A` to [`RESET`].
    pub fn reset(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(RESET, 0x3A)
    }

    /// Reads the 16-bit factory UID.
    pub fn read_uid(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 2];
        self.read_bytes(UID_L, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    /// Reads the firmware revision byte.
    pub fn read_revision(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        self.read_byte(REV)
    }

    /// Powers the StopWatch panel and resets both the panel and touch controller.
    ///
    /// Set the host bus to 100 kHz and hold display CS high before calling.
    /// This leaves audio and motor outputs off and preserves the USB mux.
    ///
    /// # Errors
    ///
    /// Propagates bus faults. Returns [`DriverError::Timeout`] if an output
    /// does not settle and [`DriverError::InvalidData`] on a pin-level mismatch.
    pub fn reset_stopwatch_display(
        &mut self,
        delay: &mut impl DelayNs,
    ) -> Result<(), DriverError<I2C::Error>> {
        const RESET_LINES: u8 = (1 << (PYB_TP_RST - 1)) | (1 << (PYB_OLED_RST - 1));
        const RAIL: u8 = 1 << (PYB_L3B_EN - 1);
        const POWERED: u8 = RESET_LINES | RAIL;
        const OUTPUTS: u8 = POWERED | (1 << (PYB_AU_EN - 1));
        const AMP: u8 = 1 << (PYB_SPK_EN - 9);

        self.set_i2c_config(I2cConfig::new(false, false, false, 0))?;
        delay.delay_ms(5);
        self.set_pwm(PwmChannel::One, 0, false, false)?;

        // Acknowledgement can precede the register change. A second per-pin
        // read/modify/write would then clobber the first change. Drive both
        // resets together and wait for each write to become observable.
        for (reg, mask, level) in [
            (GPIO_DRV_H, AMP, 0),
            (GPIO_O_H, AMP, 0),
            (GPIO_M_H, AMP, AMP),
            (GPIO_DRV_L, OUTPUTS, 0),
            (GPIO_O_L, OUTPUTS, POWERED),
            (GPIO_M_L, OUTPUTS, OUTPUTS),
        ] {
            self.set_masked(reg, mask, level, delay)?;
        }
        delay.delay_ms(10);
        self.set_masked(GPIO_O_L, OUTPUTS, RAIL, delay)?;
        delay.delay_ms(8);
        self.set_masked(GPIO_O_L, OUTPUTS, POWERED, delay)?;
        delay.delay_ms(120);
        if self.read_byte(GPIO_I_L)? & POWERED != POWERED {
            return Err(DriverError::InvalidData);
        }
        Ok(())
    }

    fn set_masked(
        &mut self,
        reg: u8,
        mask: u8,
        level: u8,
        delay: &mut impl DelayNs,
    ) -> Result<(), DriverError<I2C::Error>> {
        let value = (self.read_byte(reg)? & !mask) | level;
        self.write_byte(reg, value)?;
        for _ in 0..5 {
            delay.delay_ms(2);
            if self.read_byte(reg)? & mask == level {
                return Ok(());
            }
        }
        Err(DriverError::Timeout)
    }

    /// Sets the level on IO1–IO14 and checks the latch even on an active output.
    ///
    /// # Errors
    ///
    /// Rejects invalid pins, propagates bus errors and returns
    /// [`DriverError::Timeout`] if the latch or direction fails to settle.
    pub fn set_pin_output(&mut self, pin: u8, high: bool) -> Result<(), DriverError<I2C::Error>> {
        let (is_high, bit) = pin_bit(pin).ok_or(DriverError::InvalidInput)?;
        let mode = if is_high { GPIO_M_H } else { GPIO_M_L };
        let output = if is_high { GPIO_O_H } else { GPIO_O_L };
        let mask = 1 << bit;
        self.set_outputs(mode, output, mask, if high { mask } else { 0 })
    }

    fn set_outputs(
        &mut self,
        mode: u8,
        output: u8,
        mask: u8,
        level: u8,
    ) -> Result<(), DriverError<I2C::Error>> {
        let latch = self.read_byte(output)?;
        if latch & mask != level {
            self.write_byte(output, (latch & !mask) | level)?;
        }
        let direction = self.read_byte(mode)?;
        wait_for_register(|| Ok(self.read_byte(output)? & mask == level))?;
        if direction & mask != mask {
            self.write_byte(mode, direction | mask)?;
            wait_for_register(|| Ok(self.read_byte(mode)? & mask == mask))?;
        }
        Ok(())
    }

    /// Shut down the motor and audio during recovery. Keep the panel supply
    /// unchanged while a retry prompt is visible. Recheck periodically.
    ///
    /// # Errors
    ///
    /// Attempts all three groups even after a fault. Returns the first bus
    /// error or [`DriverError::Timeout`] on a stuck register or pin level.
    pub fn quiet_stopwatch(&mut self, prompt_visible: bool) -> Result<(), DriverError<I2C::Error>> {
        const MOTOR_AND_AMP: u8 = (1 << (PYB_MT_PWM - 9)) | (1 << (PYB_SPK_EN - 9));
        let mut supplies = 1 << (PYB_AU_EN - 1);
        if !prompt_visible {
            supplies |= 1 << (PYB_L3B_EN - 1);
        }

        // Both supplies share one latch. A second read-modify-write could
        // otherwise resurrect the first rail while the write is settling.
        let motor = self.stop_motor();
        let high = self.set_outputs(GPIO_M_H, GPIO_O_H, MOTOR_AND_AMP, 0);
        let low = self.set_outputs(GPIO_M_L, GPIO_O_L, supplies, 0);
        motor.and(high).and(low)?;
        wait_for_register(|| {
            let mut levels = [0; 2];
            self.read_bytes(GPIO_I_L, &mut levels)?;
            Ok(levels[0] & supplies == 0 && levels[1] & MOTOR_AND_AMP == 0)
        })
    }

    fn stop_motor(&mut self) -> Result<(), DriverError<I2C::Error>> {
        let mut pwm = [0; 2];
        self.read_bytes(PWM1_L, &mut pwm)?;
        if pwm != [0, 0] {
            self.set_pwm(PwmChannel::One, 0, false, false)?;
        }
        Ok(())
    }

    /// Sets push-pull (`true`) or open-drain (`false`) drive mode.
    pub fn set_drive_mode(
        &mut self,
        pin: u8,
        push_pull: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        let (is_high, bit) = pin_bit(pin).ok_or(DriverError::InvalidInput)?;
        let register = if is_high { GPIO_DRV_H } else { GPIO_DRV_L };
        self.update_bit(register, bit, !push_pull)
    }

    /// Sets the pin pull-up/pull-down configuration.
    pub fn set_pull(&mut self, pin: u8, pull: Pull) -> Result<(), DriverError<I2C::Error>> {
        let (is_high, bit) = pin_bit(pin).ok_or(DriverError::InvalidInput)?;
        let pull_up = if is_high { GPIO_PU_H } else { GPIO_PU_L };
        let pull_down = if is_high { GPIO_PD_H } else { GPIO_PD_L };
        self.update_bit(pull_up, bit, pull == Pull::Up)?;
        self.update_bit(pull_down, bit, pull == Pull::Down)
    }

    /// Writes a PWM channel in one transaction and verifies shutdown on disable.
    pub fn set_pwm(
        &mut self,
        channel: PwmChannel,
        duty: u16,
        enabled: bool,
        active_low: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        if duty > 0x0FFF {
            return Err(DriverError::InvalidInput);
        }
        let low = (duty & 0xFF) as u8;
        let mut high = ((duty >> 8) & 0x0F) as u8;
        if enabled {
            high |= 0x80;
        }
        if active_low {
            high |= 0x40;
        }
        self.write_bytes(channel.low_register(), &[low, high])?;
        if !enabled {
            wait_for_register(|| {
                let mut readback = [0; 2];
                self.read_bytes(channel.low_register(), &mut readback)?;
                Ok(readback == [low, high])
            })?;
        }
        Ok(())
    }

    /// Writes the shared PWM frequency in Hz.
    pub fn set_pwm_frequency(&mut self, hz: u16) -> Result<(), DriverError<I2C::Error>> {
        if hz == 0 {
            return Err(DriverError::InvalidInput);
        }
        self.write_bytes(PWM_FREQ_L, &hz.to_le_bytes())
    }

    /// Writes [`I2C_CFG`].
    pub fn set_i2c_config(&mut self, config: I2cConfig) -> Result<(), DriverError<I2C::Error>> {
        if config.sleep_seconds > 15 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(I2C_CFG, config.encode())
    }

    /// Pulses the AW8737A amplifier signal on a GPIO.
    pub fn pulse_aw8737a(&mut self, gpio: u8, pulses: u8) -> Result<(), DriverError<I2C::Error>> {
        if gpio > 13 || pulses > 3 {
            return Err(DriverError::InvalidInput);
        }
        let value = 0x80 | ((pulses & 0x03) << 5) | (gpio & 0x1F);
        self.write_byte(PULSE, value)
    }

    /// Starts a 12-bit ADC conversion on the selected channel.
    pub fn start_adc(&mut self, channel: AdcChannel) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(ADC_CTRL, channel as u8 | 0x40)
    }

    /// Starts and reads a 12-bit ADC conversion, polling for completion.
    pub fn read_adc_raw(&mut self, channel: AdcChannel) -> Result<u16, DriverError<I2C::Error>> {
        self.start_adc(channel)?;
        let mut polls = 0;
        loop {
            if self.read_byte(ADC_CTRL)? & 0x80 == 0 {
                break;
            }
            polls += 1;
            if polls >= CONVERSION_POLL_LIMIT {
                return Err(DriverError::Timeout);
            }
        }
        let mut bytes = [0u8; 2];
        self.read_bytes(ADC_D_L, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes) & 0x0FFF)
    }

    /// Starts and reads the internal temperature conversion.
    pub fn read_temperature_raw(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        self.write_byte(TEMP_CTRL, 0x40)?;
        let mut polls = 0;
        loop {
            if self.read_byte(TEMP_CTRL)? & 0x80 == 0 {
                break;
            }
            polls += 1;
            if polls >= CONVERSION_POLL_LIMIT {
                return Err(DriverError::Timeout);
            }
        }
        let mut bytes = [0u8; 2];
        self.read_bytes(TEMP_D_L, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes) & 0x0FFF)
    }

    /// Reads the ADC reference voltage in mV.
    pub fn read_ref_voltage_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 2];
        self.read_bytes(REF_VOLTAGE_L, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn write_byte(&mut self, register: u8, value: u8) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write(self.address, &[register, value])?;
        Ok(())
    }

    fn write_bytes(&mut self, register: u8, bytes: &[u8]) -> Result<(), DriverError<I2C::Error>> {
        let mut buffer = [0u8; 5];
        if bytes.len() + 1 > buffer.len() {
            return Err(DriverError::InvalidInput);
        }
        buffer[0] = register;
        buffer[1..1 + bytes.len()].copy_from_slice(bytes);
        self.i2c.write(self.address, &buffer[..1 + bytes.len()])?;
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
        self.i2c.write_read(self.address, &[register], bytes)?;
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

fn pin_bit(pin: u8) -> Option<(bool, u8)> {
    match pin {
        1..=8 => Some((false, pin - 1)),
        9..=14 => Some((true, pin - 9)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use embedded_hal::i2c::ErrorKind;

    use super::*;
    use crate::mock_i2c::MockI2c;

    fn driver() -> M5Ioe<MockI2c> {
        M5Ioe::new(MockI2c::new(ADDRESS), ADDRESS)
    }

    #[derive(Default)]
    struct Delay(u32);

    impl DelayNs for Delay {
        fn delay_ns(&mut self, ns: u32) {
            self.0 += ns / 1_000_000;
        }
    }

    #[test]
    fn display_reset_groups_outputs_and_preserves_mux_and_rail() {
        let mut io = driver();
        io.i2c.reads.push((GPIO_O_L, Vec::from([0x07])));
        io.i2c.reads.push((GPIO_I_L, Vec::from([0x98])));
        let mut delay = Delay::default();
        io.reset_stopwatch_display(&mut delay).unwrap();
        let levels: Vec<_> = io
            .i2c
            .writes
            .iter()
            .filter(|(_, data)| data[0] == GPIO_O_L)
            .map(|(_, data)| data[1])
            .collect();
        assert_eq!(levels, [0x9b, 0x83, 0x9b]);
        assert!(delay.0 >= 138);
    }

    #[test]
    fn display_reset_rejects_stuck_register_and_missing_rail() {
        let mut io = driver();
        io.i2c.echo_writes = false;
        assert!(matches!(
            io.reset_stopwatch_display(&mut Delay::default()),
            Err(DriverError::Timeout)
        ));
        io.i2c.echo_writes = true;
        io.i2c.reads.push((GPIO_I_L, Vec::from([0x18])));
        assert!(matches!(
            io.reset_stopwatch_display(&mut Delay::default()),
            Err(DriverError::InvalidData)
        ));
    }

    #[test]
    fn reset_writes_factory_command() {
        let mut ioe = driver();
        ioe.reset().unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([RESET, 0x3A]))])
        );
    }

    #[test]
    fn output_latches_the_level_before_enabling_either_bank() {
        let mut ioe = driver();
        ioe.i2c.reads.extend([
            (GPIO_O_L, Vec::from([0x98])),
            (GPIO_M_L, Vec::from([0x98])),
            (GPIO_O_H, Vec::from([0x03])),
            (GPIO_M_H, Vec::from([0x01])),
        ]);
        ioe.set_pin_output(PYB_AU_EN, true).unwrap();
        ioe.set_pin_output(PYB_SPK_EN, false).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            [
                (ADDRESS, Vec::from([GPIO_O_L, 0x9c])),
                (ADDRESS, Vec::from([GPIO_M_L, 0x9c])),
                (ADDRESS, Vec::from([GPIO_O_H, 0x01])),
                (ADDRESS, Vec::from([GPIO_M_H, 0x03])),
            ]
        );
    }

    #[test]
    fn speaker_output_stops_on_each_bus_error() {
        // Read and write the latch, read direction, verify the latch, enable and verify.
        for fail_at in 1..=6 {
            let mut ioe = driver();
            ioe.i2c.reads.push((GPIO_O_H, Vec::from([0x02])));
            ioe.i2c.fail_at = Some(fail_at);
            assert!(matches!(
                ioe.set_pin_output(PYB_SPK_EN, false),
                Err(DriverError::I2c(ErrorKind::Bus))
            ));
            assert_eq!(ioe.i2c.transactions, fail_at);
            if fail_at <= 2 {
                assert!(ioe.i2c.writes.is_empty());
            } else if fail_at <= 5 {
                assert_eq!(ioe.i2c.writes, [(ADDRESS, Vec::from([GPIO_O_H, 0]))]);
            } else {
                assert_eq!(ioe.i2c.writes.len(), 2);
            }
        }
    }

    #[test]
    fn speaker_output_rejects_a_stuck_high_latch() {
        let mut ioe = driver();
        ioe.i2c.reads.push((GPIO_O_H, Vec::from([0x02])));
        ioe.i2c.echo_writes = false;
        assert!(matches!(
            ioe.set_pin_output(PYB_SPK_EN, false),
            Err(DriverError::Timeout)
        ));
        assert_eq!(ioe.i2c.writes, [(ADDRESS, Vec::from([GPIO_O_H, 0]))]);
    }

    #[test]
    fn changing_an_active_output_leaves_direction_alone() {
        let mut ioe = driver();
        ioe.i2c.reads.push((GPIO_M_L, Vec::from([0x9c])));
        ioe.i2c.stale_reads = 2;
        ioe.set_pin_output(PYB_AU_EN, true).unwrap();
        assert_eq!(ioe.i2c.stale_reads, 0);
        assert_eq!(ioe.i2c.writes, [(ADDRESS, Vec::from([GPIO_O_L, 0x04]))]);

        ioe.i2c.echo_writes = false;
        assert!(matches!(
            ioe.set_pin_output(PYB_AU_EN, false),
            Err(DriverError::Timeout)
        ));
    }

    fn active_watch() -> M5Ioe<MockI2c> {
        let mut io = driver();
        io.i2c.reads.extend([
            (GPIO_O_L, Vec::from([0x9d])), // Mux, audio, resets and OLED rail.
            (GPIO_O_H, Vec::from([0x23])), // IO14, amplifier and motor.
            (PWM1_L, Vec::from([0x00, 0x86])),
        ]);
        io
    }

    #[test]
    fn recovery_preserves_the_prompt_then_drops_the_rail_and_only_reads() {
        let mut io = active_watch();
        io.i2c.reads.push((GPIO_I_L, Vec::from([0x98, 0x20])));
        io.quiet_stopwatch(true).unwrap();
        assert_eq!(io.read_byte(GPIO_O_L).unwrap(), 0x99);
        assert_eq!(io.read_byte(GPIO_O_H).unwrap(), 0x20);
        assert_eq!(io.i2c.writes[0].1, [PWM1_L, 0, 0]);

        // A stuck sampled pin can disagree with a correctly written latch.
        assert!(matches!(
            io.quiet_stopwatch(false),
            Err(DriverError::Timeout)
        ));
        io.i2c.reads.insert(0, (GPIO_I_L, Vec::from([0x18, 0x20])));
        io.i2c.writes.clear();
        io.quiet_stopwatch(false).unwrap();
        assert_eq!(io.read_byte(GPIO_O_L).unwrap(), 0x19);
        assert!(io.i2c.writes.is_empty());
    }

    #[test]
    fn recovery_retries_after_each_bus_failure_and_preserves_other_pins() {
        let mut watch = active_watch();
        watch.quiet_stopwatch(false).unwrap();
        for fail_at in 1..=watch.i2c.transactions {
            let mut io = active_watch();
            io.i2c.fail_at = Some(fail_at);
            assert!(matches!(
                io.quiet_stopwatch(false),
                Err(DriverError::I2c(ErrorKind::Bus))
            ));
            if fail_at == 1 {
                // A PWM failure must still allow the GPIO groups to shut down.
                assert_eq!(io.read_byte(GPIO_O_H).unwrap(), 0x20);
                assert_eq!(io.read_byte(GPIO_O_L).unwrap(), 0x19);
            }
            io.quiet_stopwatch(false).unwrap();
            assert_eq!(io.read_byte(GPIO_O_H).unwrap(), 0x20);
            assert_eq!(io.read_byte(GPIO_O_L).unwrap(), 0x19);
            assert_eq!(io.read_byte(GPIO_M_H).unwrap(), 0x03);
            assert_eq!(io.read_byte(GPIO_M_L).unwrap(), 0x84);
            let mut pwm = [0xff; 2];
            io.read_bytes(PWM1_L, &mut pwm).unwrap();
            assert_eq!(pwm, [0, 0]);
        }
    }

    #[test]
    fn motor_shutdown_needs_a_confirmed_pwm_register_change() {
        let mut io = active_watch();
        io.i2c.echo_writes = false;
        assert!(matches!(io.stop_motor(), Err(DriverError::Timeout)));
        io.i2c.echo_writes = true;
        io.i2c.stale_reads = 3;
        io.stop_motor().unwrap();
        assert_eq!(io.i2c.stale_reads, 0);
    }

    #[test]
    fn set_drive_mode_uses_zero_for_push_pull() {
        let mut ioe = driver();
        ioe.i2c.reads.push((GPIO_DRV_H, Vec::from([0x3F])));
        ioe.set_drive_mode(10, true).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([GPIO_DRV_H, 0x3D]))])
        );
    }

    #[test]
    fn set_pull_updates_both_pull_registers() {
        let mut ioe = driver();
        ioe.set_pull(10, Pull::Up).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([GPIO_PU_H, 0x02])),
                (ADDRESS, Vec::from([GPIO_PD_H, 0x00])),
            ])
        );
    }

    #[test]
    fn set_pwm_encodes_duty_and_control_bits() {
        let mut ioe = driver();
        ioe.set_pwm(PwmChannel::One, 0x123, true, false).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([PWM1_L, 0x23, 0x81]))])
        );
    }

    #[test]
    fn set_pwm_frequency_writes_little_endian() {
        let mut ioe = driver();
        ioe.set_pwm_frequency(500).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([PWM_FREQ_L, 0xF4, 0x01]))])
        );
    }

    #[test]
    fn read_uid_and_revision() {
        let mut ioe = driver();
        ioe.i2c.reads.push((UID_L, Vec::from([0x34, 0x12])));
        ioe.i2c.reads.push((REV, Vec::from([0x41])));
        assert_eq!(ioe.read_uid().unwrap(), 0x1234);
        assert_eq!(ioe.read_revision().unwrap(), 0x41);
    }

    #[test]
    fn read_ref_voltage_is_little_endian() {
        let mut ioe = driver();
        ioe.i2c.reads.push((REF_VOLTAGE_L, Vec::from([0x7B, 0x0C])));
        assert_eq!(ioe.read_ref_voltage_mv().unwrap(), 0x0C7B);
    }

    #[test]
    fn adc_conversion_reads_12_bits() {
        let mut ioe = driver();
        ioe.i2c.reads.push((ADC_CTRL, Vec::from([0x00])));
        ioe.i2c.reads.push((ADC_D_L, Vec::from([0x34, 0x01])));
        assert_eq!(ioe.read_adc_raw(AdcChannel::Adc1).unwrap(), 0x0134);
    }

    #[test]
    fn temperature_conversion_reads_12_bits() {
        let mut ioe = driver();
        ioe.i2c.reads.push((TEMP_CTRL, Vec::from([0x00])));
        ioe.i2c.reads.push((TEMP_D_L, Vec::from([0x80, 0x00])));
        assert_eq!(ioe.read_temperature_raw().unwrap(), 0x0080);
    }

    #[test]
    fn pulse_encodes_refresh_number_and_gpio() {
        let mut ioe = driver();
        ioe.pulse_aw8737a(9, 2).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([PULSE, 0xC9]))])
        );
    }

    #[test]
    fn i2c_config_encodes_all_bits() {
        let mut ioe = driver();
        let config = I2cConfig::new(true, true, true, 3);
        assert_eq!(config.encode(), 0x73);
        ioe.set_i2c_config(config).unwrap();
        assert_eq!(
            ioe.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([I2C_CFG, 0x73]))])
        );
    }
}
