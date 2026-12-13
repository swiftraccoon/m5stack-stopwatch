//! M5PM1 power-management driver.
//!
//! The M5PM1 owns the 3.3 V rails, charging, 5 V boost, wake timers, GPIO
//! interrupts, and the AW8737A pulse output. Register addresses and bit layouts
//! follow the M5PM1 chip user manual.

use embedded_hal::i2c::I2c;

use crate::{DriverError, wait_for_register};

/// Fixed 7-bit I²C address.
pub const ADDRESS: u8 = 0x6E;

pub const DEVICE_ID: u8 = 0x00;
pub const DEVICE_MODEL: u8 = 0x01;
pub const HW_REV: u8 = 0x02;
pub const SW_REV: u8 = 0x03;
pub const PWR_SRC: u8 = 0x04;
/// Wake-source flags. The manual also refers to `0x2F` in prose; the register
/// table lists `0x05`, which is used here until hardware verification.
pub const WAKE_SRC: u8 = 0x05;
pub const PWR_CFG: u8 = 0x06;
pub const HOLD_CFG: u8 = 0x07;
pub const BATT_LVP: u8 = 0x08;
pub const I2C_CFG: u8 = 0x09;
pub const WDT_CNT: u8 = 0x0A;
pub const WDT_KEY: u8 = 0x0B;
pub const SYS_CMD: u8 = 0x0C;

pub const GPIO_MODE: u8 = 0x10;
pub const GPIO_OUT: u8 = 0x11;
pub const GPIO_IN: u8 = 0x12;
pub const GPIO_DRV: u8 = 0x13;
pub const GPIO_PU_PD_0: u8 = 0x14;
pub const GPIO_PU_PD_1: u8 = 0x15;
pub const GPIO_FUNC0: u8 = 0x16;
pub const GPIO_FUNC1: u8 = 0x17;
pub const GPIO_WAKE_EN: u8 = 0x18;
pub const GPIO_WAKE_CFG: u8 = 0x19;

pub const VREF_L: u8 = 0x20;
pub const VBAT_L: u8 = 0x22;
pub const VIN_L: u8 = 0x24;
pub const V5OUT_L: u8 = 0x26;
pub const ADC_RES_L: u8 = 0x28;
pub const ADC_CTRL: u8 = 0x2A;

pub const PWM0_L: u8 = 0x30;
pub const PWM1_L: u8 = 0x32;
pub const PWM_FREQ_L: u8 = 0x34;

pub const TIM_CNT_BYTE_0: u8 = 0x38;
pub const TIM_CFG: u8 = 0x3C;
pub const TIM_KEY: u8 = 0x3D;

pub const IRQ_STATUS_1: u8 = 0x40;
pub const IRQ_STATUS_2: u8 = 0x41;
pub const IRQ_STATUS_3: u8 = 0x42;
pub const BTN_STATUS: u8 = 0x48;
pub const BTN_CFG_1: u8 = 0x49;
pub const BTN_CFG_2: u8 = 0x4A;

pub const NEO_CFG: u8 = 0x50;
pub const AW8737A: u8 = 0x53;

/// Largest timer count accepted by the 31-bit counter.
pub const MAX_TIMER_SECONDS: u32 = 214_748_364;

/// Timer action codes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    Stop = 0,
    Wake = 1,
    Reboot = 2,
    PowerOn = 3,
    PowerOff = 4,
}

/// System command codes for [`SYS_CMD`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemCommand {
    PowerOff = 1,
    Restart = 2,
    Download = 3,
}

/// GPIO wake edge.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeEdge {
    Falling = 0,
    Rising = 1,
}

/// GPIO pull configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

/// One of the two PMIC PWM channels.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PwmChannel {
    Zero = 0,
    One = 1,
}

impl PwmChannel {
    pub const fn low_register(self) -> u8 {
        match self {
            Self::Zero => PWM0_L,
            Self::One => PWM1_L,
        }
    }
}

/// Power-switch configuration byte for [`PWR_CFG`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerConfig {
    pub led_enabled: bool,
    pub boost_5v_enabled: bool,
    pub ldo_3v3_enabled: bool,
    pub dcdc_3v3_enabled: bool,
    pub charge_enabled: bool,
}

impl PowerConfig {
    pub const fn encode(self) -> u8 {
        let mut value = 0;
        if self.led_enabled {
            value |= 0x10;
        }
        if self.boost_5v_enabled {
            value |= 0x08;
        }
        if self.ldo_3v3_enabled {
            value |= 0x04;
        }
        if self.dcdc_3v3_enabled {
            value |= 0x02;
        }
        if self.charge_enabled {
            value |= 0x01;
        }
        value
    }

    pub const fn decode(value: u8) -> Self {
        Self {
            led_enabled: value & 0x10 != 0,
            boost_5v_enabled: value & 0x08 != 0,
            ldo_3v3_enabled: value & 0x04 != 0,
            dcdc_3v3_enabled: value & 0x02 != 0,
            charge_enabled: value & 0x01 != 0,
        }
    }
}

/// Power-source bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerSource {
    pub battery: bool,
    pub vin_out: bool,
    pub vin: bool,
}

impl PowerSource {
    pub const fn decode(value: u8) -> Self {
        Self {
            battery: value & 0x04 != 0,
            vin_out: value & 0x02 != 0,
            vin: value & 0x01 != 0,
        }
    }
}

/// Wake-source flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeSource {
    pub vin_out: bool,
    pub external: bool,
    pub command_reset: bool,
    pub reset_button: bool,
    pub power_button: bool,
    pub vin: bool,
    pub timer: bool,
}

impl WakeSource {
    pub const fn decode(value: u8) -> Self {
        Self {
            vin_out: value & 0x40 != 0,
            external: value & 0x20 != 0,
            command_reset: value & 0x10 != 0,
            reset_button: value & 0x08 != 0,
            power_button: value & 0x04 != 0,
            vin: value & 0x02 != 0,
            timer: value & 0x01 != 0,
        }
    }
}

/// Button status byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonStatus {
    pub event: bool,
    pub pressed: bool,
}

impl ButtonStatus {
    pub const fn decode(value: u8) -> Self {
        Self {
            event: value & 0x80 != 0,
            pressed: value & 0x01 != 0,
        }
    }
}

/// Three IRQ status registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrqStatus {
    pub gpio: u8,
    pub power: u8,
    pub button: u8,
}

/// M5PM1 driver.
pub struct M5Pmic<I2C> {
    i2c: I2C,
}

impl<I2C> M5Pmic<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C) -> Self {
        Self { i2c }
    }

    pub fn read_device_id(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        self.read_byte(DEVICE_ID)
    }

    pub fn read_model(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        self.read_byte(DEVICE_MODEL)
    }

    pub fn read_hw_revision(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        self.read_byte(HW_REV)
    }

    pub fn read_sw_revision(&mut self) -> Result<u8, DriverError<I2C::Error>> {
        self.read_byte(SW_REV)
    }

    /// Reads the current power-source bitmap.
    pub fn read_power_source(&mut self) -> Result<PowerSource, DriverError<I2C::Error>> {
        Ok(PowerSource::decode(self.read_byte(PWR_SRC)?))
    }

    /// Read the StopWatch charger's active-low `CHG_STAT` signal on PMG2.
    /// A high level means the charger is idle. It cannot confirm a full cell.
    /// Reject other pin configurations without changing the pin or charger.
    pub fn read_charging(&mut self) -> Result<bool, DriverError<I2C::Error>> {
        const PMG2: u8 = 1 << 2;
        const PMG2_FUNCTION: u8 = 0b11 << 4;
        if self.read_byte(GPIO_FUNC0)? & PMG2_FUNCTION != 0
            || self.read_byte(GPIO_MODE)? & PMG2 != 0
        {
            return Err(DriverError::InvalidData);
        }
        Ok(self.read_byte(GPIO_IN)? & PMG2 == 0)
    }

    /// Reads wake-source flags.
    pub fn read_wake_source(&mut self) -> Result<WakeSource, DriverError<I2C::Error>> {
        Ok(WakeSource::decode(self.read_byte(WAKE_SRC)?))
    }

    /// Clears all wake-source flags by writing zero to [`WAKE_SRC`].
    pub fn clear_wake_source(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(WAKE_SRC, 0)
    }

    pub fn read_power_config(&mut self) -> Result<PowerConfig, DriverError<I2C::Error>> {
        Ok(PowerConfig::decode(self.read_byte(PWR_CFG)?))
    }

    pub fn set_power_config(&mut self, config: PowerConfig) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(PWR_CFG, config.encode())
    }

    /// Enables or disables charging while preserving the other power bits.
    pub fn set_charge_enabled(&mut self, enabled: bool) -> Result<(), DriverError<I2C::Error>> {
        let mut config = self.read_power_config()?;
        config.charge_enabled = enabled;
        self.set_power_config(config)
    }

    /// Enables or disables the Grove 5 V boost.
    pub fn set_5v_boost_enabled(&mut self, enabled: bool) -> Result<(), DriverError<I2C::Error>> {
        let mut config = self.read_power_config()?;
        config.boost_5v_enabled = enabled;
        self.set_power_config(config)
    }

    /// Enables or disables the 3.3 V LDO rail.
    pub fn set_ldo_3v3_enabled(&mut self, enabled: bool) -> Result<(), DriverError<I2C::Error>> {
        let mut config = self.read_power_config()?;
        config.ldo_3v3_enabled = enabled;
        self.set_power_config(config)
    }

    /// Enables or disables the 3.3 V DC/DC rail.
    pub fn set_dcdc_3v3_enabled(&mut self, enabled: bool) -> Result<(), DriverError<I2C::Error>> {
        let mut config = self.read_power_config()?;
        config.dcdc_3v3_enabled = enabled;
        self.set_power_config(config)
    }

    /// Battery voltage in mV.
    pub fn read_battery_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        self.read_u16_le(VBAT_L)
    }

    /// 5 V input voltage in mV.
    pub fn read_vin_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        self.read_u16_le(VIN_L)
    }

    /// 5 V output voltage in mV.
    pub fn read_5vout_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        self.read_u16_le(V5OUT_L)
    }

    /// Internal ADC reference voltage in mV.
    pub fn read_vref_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        self.read_u16_le(VREF_L)
    }

    /// Low-voltage threshold in mV.
    pub fn read_low_voltage_threshold_mv(&mut self) -> Result<u16, DriverError<I2C::Error>> {
        let register = self.read_byte(BATT_LVP)?;
        Ok((2000 + (u32::from(register) * 7810 + 500) / 1000) as u16)
    }

    /// Sets the low-voltage threshold, quantized to the register's 7.81 mV step.
    pub fn set_low_voltage_threshold_mv(
        &mut self,
        millivolts: u16,
    ) -> Result<(), DriverError<I2C::Error>> {
        if millivolts < 2000 {
            return Err(DriverError::InvalidInput);
        }
        let register = (u32::from(millivolts) - 2000) * 1000 / 7810;
        if register > 255 {
            return Err(DriverError::InvalidInput);
        }
        self.write_byte(BATT_LVP, register as u8)
    }

    /// Reads the 31-bit timer countdown in seconds.
    pub fn read_timer_count(&mut self) -> Result<u32, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 4];
        self.read_bytes(TIM_CNT_BYTE_0, &mut bytes)?;
        Ok(u32::from_le_bytes(bytes) & 0x7FFF_FFFF)
    }

    /// Writes a timer count and action, arming it when `arm` is true.
    pub fn set_timer(
        &mut self,
        seconds: u32,
        action: TimerAction,
        arm: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        if seconds > MAX_TIMER_SECONDS {
            return Err(DriverError::InvalidInput);
        }
        self.write_bytes(TIM_CNT_BYTE_0, &seconds.to_le_bytes())?;
        let mut config = action as u8;
        if arm {
            config |= 0x08;
        }
        self.write_byte(TIM_CFG, config)
    }

    /// Arms a wake-up timer.
    pub fn set_timer_wake(&mut self, seconds: u32) -> Result<(), DriverError<I2C::Error>> {
        self.set_timer(seconds, TimerAction::Wake, true)
    }

    /// Stops the timer.
    pub fn cancel_timer(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(TIM_CFG, 0)
    }

    /// Reloads the timer with the key byte `0xA5`.
    pub fn reload_timer(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(TIM_KEY, 0xA5)
    }

    /// Executes a system command.
    pub fn system_command(
        &mut self,
        command: SystemCommand,
    ) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(SYS_CMD, 0xA0 | command as u8)
    }

    /// Configures a GPIO as an input IRQ wake source.
    pub fn configure_gpio_wake(
        &mut self,
        pin: u8,
        edge: WakeEdge,
        pull: Pull,
    ) -> Result<(), DriverError<I2C::Error>> {
        let bit = gpio_bit(pin).ok_or(DriverError::InvalidInput)?;
        let (func_register, func_shift) = gpio_func(pin).ok_or(DriverError::InvalidInput)?;
        let (pull_register, pull_shift) = gpio_pull(pin).ok_or(DriverError::InvalidInput)?;

        self.update_bit(GPIO_MODE, bit, false)?;

        let mut func = self.read_byte(func_register)?;
        let mask = 0b11 << func_shift;
        func = (func & !mask) | (0b01 << func_shift);
        self.write_byte(func_register, func)?;

        self.update_bit(GPIO_WAKE_EN, bit, true)?;
        self.update_bit(GPIO_WAKE_CFG, bit, edge == WakeEdge::Rising)?;

        let mut pull_value = self.read_byte(pull_register)?;
        let pull_mask = 0b11 << pull_shift;
        let pull_bits = match pull {
            Pull::None => 0,
            Pull::Up => 1,
            Pull::Down => 2,
        };
        pull_value = (pull_value & !pull_mask) | (pull_bits << pull_shift);
        self.write_byte(pull_register, pull_value)
    }

    /// Sets the level on PMG0–PMG4 and checks the latch even on an active output.
    ///
    /// # Errors
    ///
    /// Rejects invalid pins, propagates bus errors and returns
    /// [`DriverError::InvalidData`] for an alternate function or
    /// [`DriverError::Timeout`] if the latch or direction fails to settle.
    pub fn set_gpio_output(&mut self, pin: u8, high: bool) -> Result<(), DriverError<I2C::Error>> {
        let (function, shift) = gpio_func(pin).ok_or(DriverError::InvalidInput)?;
        if self.read_byte(function)? & (0b11 << shift) != 0 {
            return Err(DriverError::InvalidData);
        }

        self.update_bit(GPIO_OUT, pin, high)?;
        let direction = self.read_byte(GPIO_MODE)?;
        let mask = 1 << pin;
        let level = if high { mask } else { 0 };
        wait_for_register(|| Ok(self.read_byte(GPIO_OUT)? & mask == level))?;
        if direction & mask == 0 {
            self.write_byte(GPIO_MODE, direction | mask)?;
            wait_for_register(|| Ok(self.read_byte(GPIO_MODE)? & mask != 0))?;
        }
        Ok(())
    }

    /// Sets push-pull (`true`) or open-drain (`false`) drive mode.
    pub fn set_gpio_drive(
        &mut self,
        pin: u8,
        push_pull: bool,
    ) -> Result<(), DriverError<I2C::Error>> {
        let bit = gpio_bit(pin).ok_or(DriverError::InvalidInput)?;
        self.update_bit(GPIO_DRV, bit, !push_pull)
    }

    /// Writes a PWM channel's duty, enable, and polarity in one transaction.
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
            high |= 0x10;
        }
        if active_low {
            high |= 0x20;
        }
        self.write_bytes(channel.low_register(), &[low, high])
    }

    /// Writes the shared PWM frequency in Hz.
    pub fn set_pwm_frequency(&mut self, hz: u16) -> Result<(), DriverError<I2C::Error>> {
        if hz == 0 {
            return Err(DriverError::InvalidInput);
        }
        self.write_bytes(PWM_FREQ_L, &hz.to_le_bytes())
    }

    /// Pulses the AW8737A amplifier signal on a PMIC GPIO.
    pub fn pulse_aw8737a(&mut self, gpio: u8, pulses: u8) -> Result<(), DriverError<I2C::Error>> {
        if gpio > 4 || pulses > 3 {
            return Err(DriverError::InvalidInput);
        }
        let value = 0x80 | ((pulses & 0x03) << 5) | (gpio & 0x1F);
        self.write_byte(AW8737A, value)
    }

    /// Reads all three IRQ status registers.
    pub fn read_irq_status(&mut self) -> Result<IrqStatus, DriverError<I2C::Error>> {
        Ok(IrqStatus {
            gpio: self.read_byte(IRQ_STATUS_1)?,
            power: self.read_byte(IRQ_STATUS_2)?,
            button: self.read_byte(IRQ_STATUS_3)?,
        })
    }

    /// Clears all three IRQ status registers.
    pub fn clear_irq_status(&mut self) -> Result<(), DriverError<I2C::Error>> {
        self.write_byte(IRQ_STATUS_1, 0)?;
        self.write_byte(IRQ_STATUS_2, 0)?;
        self.write_byte(IRQ_STATUS_3, 0)
    }

    /// Reads the power-button status.
    pub fn read_button_status(&mut self) -> Result<ButtonStatus, DriverError<I2C::Error>> {
        Ok(ButtonStatus::decode(self.read_byte(BTN_STATUS)?))
    }

    fn read_u16_le(&mut self, register: u8) -> Result<u16, DriverError<I2C::Error>> {
        let mut bytes = [0u8; 2];
        self.read_bytes(register, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn write_byte(&mut self, register: u8, value: u8) -> Result<(), DriverError<I2C::Error>> {
        self.i2c.write(ADDRESS, &[register, value])?;
        Ok(())
    }

    fn write_bytes(&mut self, register: u8, bytes: &[u8]) -> Result<(), DriverError<I2C::Error>> {
        let mut buffer = [0u8; 5];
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

fn gpio_bit(pin: u8) -> Option<u8> {
    if pin <= 4 { Some(pin) } else { None }
}

fn gpio_func(pin: u8) -> Option<(u8, u8)> {
    match pin {
        0..=3 => Some((GPIO_FUNC0, pin * 2)),
        4 => Some((GPIO_FUNC1, 0)),
        _ => None,
    }
}

fn gpio_pull(pin: u8) -> Option<(u8, u8)> {
    match pin {
        0..=3 => Some((GPIO_PU_PD_0, pin * 2)),
        4 => Some((GPIO_PU_PD_1, 0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use embedded_hal::i2c::ErrorKind;

    use super::*;
    use crate::mock_i2c::MockI2c;

    fn driver() -> M5Pmic<MockI2c> {
        M5Pmic::new(MockI2c::new(ADDRESS))
    }

    #[test]
    fn power_config_decodes_default() {
        let config = PowerConfig::decode(0x17);
        assert!(config.led_enabled);
        assert!(!config.boost_5v_enabled);
        assert!(config.ldo_3v3_enabled);
        assert!(config.dcdc_3v3_enabled);
        assert!(config.charge_enabled);
        assert_eq!(config.encode(), 0x17);
    }

    #[test]
    fn charge_status_is_active_low_and_read_only() {
        for (levels, charging) in [(0b1_1011, true), (0b0_0100, false)] {
            let mut pmic = driver();
            pmic.i2c.reads.extend([
                (GPIO_FUNC0, Vec::from([0b1100_1111])),
                (GPIO_MODE, Vec::from([0b1_1011])),
                (GPIO_IN, Vec::from([levels])),
            ]);
            assert_eq!(pmic.read_charging().unwrap(), charging);
            assert!(pmic.i2c.writes.is_empty());
        }
    }

    #[test]
    fn charge_status_needs_a_readable_pmg2_input() {
        for (register, value) in [(GPIO_FUNC0, 1 << 4), (GPIO_MODE, 1 << 2)] {
            let mut pmic = driver();
            pmic.i2c.reads.push((register, Vec::from([value])));
            assert!(matches!(
                pmic.read_charging(),
                Err(DriverError::InvalidData)
            ));
            assert!(pmic.i2c.writes.is_empty());
        }
        let mut pmic = driver();
        pmic.i2c.fail_at = Some(3); // GPIO_IN, after GPIO_FUNC0 and GPIO_MODE.
        assert!(matches!(
            pmic.read_charging(),
            Err(DriverError::I2c(ErrorKind::Bus))
        ));
        assert!(pmic.i2c.writes.is_empty());
    }

    #[test]
    fn battery_voltage_is_little_endian() {
        let mut pmic = driver();
        pmic.i2c.reads.push((VBAT_L, Vec::from([0x7B, 0x0C])));
        assert_eq!(pmic.read_battery_mv().unwrap(), 0x0C7B);
    }

    #[test]
    fn low_voltage_threshold_quantizes_to_781_mv_steps() {
        let mut pmic = driver();
        pmic.set_low_voltage_threshold_mv(2500).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([BATT_LVP, 0x40]))])
        );

        let mut pmic = driver();
        pmic.i2c.reads.push((BATT_LVP, Vec::from([0x40])));
        assert_eq!(pmic.read_low_voltage_threshold_mv().unwrap(), 2500);
    }

    #[test]
    fn timer_wake_writes_count_and_arm_bit() {
        let mut pmic = driver();
        pmic.set_timer_wake(3600).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([TIM_CNT_BYTE_0, 0x10, 0x0E, 0x00, 0x00])),
                (ADDRESS, Vec::from([TIM_CFG, 0x09])),
            ])
        );
    }

    #[test]
    fn system_command_encodes_key_and_code() {
        let mut pmic = driver();
        pmic.system_command(SystemCommand::Restart).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([SYS_CMD, 0xA2]))])
        );
    }

    #[test]
    fn wake_source_decodes_and_clears() {
        let mut pmic = driver();
        pmic.i2c.reads.push((WAKE_SRC, Vec::from([0x45])));
        let source = pmic.read_wake_source().unwrap();
        assert!(source.vin_out);
        assert!(source.power_button);
        assert!(source.timer);
        assert!(!source.external);
        pmic.clear_wake_source().unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([WAKE_SRC, 0x00]))])
        );
    }

    #[test]
    fn gpio_output_latches_the_level_before_enabling_the_pin() {
        let mut pmic = driver();
        pmic.i2c.reads.extend([
            (GPIO_OUT, Vec::from([0x1f])),
            (GPIO_MODE, Vec::from([0x08])),
        ]);
        pmic.set_gpio_output(4, false).unwrap();
        pmic.set_gpio_output(4, true).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            [
                (ADDRESS, Vec::from([GPIO_OUT, 0x0f])),
                (ADDRESS, Vec::from([GPIO_MODE, 0x18])),
                (ADDRESS, Vec::from([GPIO_OUT, 0x1f])),
            ]
        );
    }

    #[test]
    fn gpio_output_stops_on_each_bus_error() {
        // Check function, read and write the latch, read direction, verify, enable and verify.
        for fail_at in 1..=7 {
            let mut pmic = driver();
            pmic.i2c.reads.push((GPIO_OUT, Vec::from([0x10])));
            pmic.i2c.fail_at = Some(fail_at);
            assert!(matches!(
                pmic.set_gpio_output(4, false),
                Err(DriverError::I2c(ErrorKind::Bus))
            ));
            assert_eq!(pmic.i2c.transactions, fail_at);
            if fail_at <= 3 {
                assert!(pmic.i2c.writes.is_empty());
            } else if fail_at <= 6 {
                assert_eq!(pmic.i2c.writes, [(ADDRESS, Vec::from([GPIO_OUT, 0]))]);
            } else {
                assert_eq!(pmic.i2c.writes.len(), 2);
            }
        }
    }

    #[test]
    fn gpio_output_preserves_alternate_functions_and_rejects_a_stuck_latch() {
        let mut pmic = driver();
        pmic.i2c.reads.push((GPIO_FUNC0, Vec::from([1 << 2])));
        assert!(matches!(
            pmic.set_gpio_output(1, true),
            Err(DriverError::InvalidData)
        ));
        assert!(pmic.i2c.writes.is_empty());

        pmic.i2c.echo_writes = false;
        assert!(matches!(
            pmic.set_gpio_output(4, true),
            Err(DriverError::Timeout)
        ));
        assert_eq!(pmic.i2c.writes, [(ADDRESS, Vec::from([GPIO_OUT, 0x10]))]);
    }

    #[test]
    fn active_gpio_output_waits_for_the_latch_and_rejects_a_stuck_level() {
        let mut pmic = driver();
        pmic.i2c.reads.push((GPIO_MODE, Vec::from([0x10])));
        pmic.i2c.stale_reads = 2;
        pmic.set_gpio_output(4, true).unwrap();
        assert_eq!(pmic.i2c.stale_reads, 0);
        assert_eq!(pmic.i2c.writes, [(ADDRESS, Vec::from([GPIO_OUT, 0x10]))]);

        pmic.i2c.echo_writes = false;
        assert!(matches!(
            pmic.set_gpio_output(4, false),
            Err(DriverError::Timeout)
        ));
    }

    #[test]
    fn gpio_wake_sets_mode_function_enable_edge_and_pull() {
        let mut pmic = driver();
        pmic.configure_gpio_wake(0, WakeEdge::Rising, Pull::Down)
            .unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([GPIO_MODE, 0x00])),
                (ADDRESS, Vec::from([GPIO_FUNC0, 0x01])),
                (ADDRESS, Vec::from([GPIO_WAKE_EN, 0x01])),
                (ADDRESS, Vec::from([GPIO_WAKE_CFG, 0x01])),
                (ADDRESS, Vec::from([GPIO_PU_PD_0, 0x02])),
            ])
        );
    }

    #[test]
    fn pwm_encodes_pmic_control_bits() {
        let mut pmic = driver();
        pmic.set_pwm(PwmChannel::One, 0x123, true, false).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([PWM1_L, 0x23, 0x11]))])
        );
    }

    #[test]
    fn pulse_encodes_refresh_number_and_gpio() {
        let mut pmic = driver();
        pmic.pulse_aw8737a(0, 3).unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([(ADDRESS, Vec::from([AW8737A, 0xE0]))])
        );
    }

    #[test]
    fn button_status_decodes_event_and_level() {
        assert_eq!(
            ButtonStatus::decode(0x81),
            ButtonStatus {
                event: true,
                pressed: true
            }
        );
    }

    #[test]
    fn irq_status_reads_and_clears_all_registers() {
        let mut pmic = driver();
        pmic.i2c.reads.push((IRQ_STATUS_1, Vec::from([0x01])));
        pmic.i2c.reads.push((IRQ_STATUS_2, Vec::from([0x04])));
        pmic.i2c.reads.push((IRQ_STATUS_3, Vec::from([0x02])));
        assert_eq!(
            pmic.read_irq_status().unwrap(),
            IrqStatus {
                gpio: 0x01,
                power: 0x04,
                button: 0x02
            }
        );
        pmic.clear_irq_status().unwrap();
        assert_eq!(
            pmic.i2c.writes,
            Vec::from([
                (ADDRESS, Vec::from([IRQ_STATUS_1, 0x00])),
                (ADDRESS, Vec::from([IRQ_STATUS_2, 0x00])),
                (ADDRESS, Vec::from([IRQ_STATUS_3, 0x00])),
            ])
        );
    }
}
