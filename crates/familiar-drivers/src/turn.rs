//! Brief low-power BMI270 gyroscope readings alongside the accelerometer.
//!
//! Bosch BST-BMI270-DS000-08 §§4.5, 4.6.12 and 5.2.43–44. Keep advanced
//! power save enabled. Leave ACC_CONF, ACC_RANGE and PWR_CONF untouched.

use embedded_hal::i2c::I2c;

use crate::{DriverError, acceleration::BusSpeed};

const BMI270: u8 = 0x68;
const STATUS: u8 = 0x03;
const GYRO_READY: u8 = 0x40;
const GYRO_X: u8 = 0x12;
const GYR_CONF: u8 = 0x42;
const PWR_CONF: u8 = 0x7c;
const PWR_CTRL: u8 = 0x7d;
const GYRO: u8 = 0x02;
const ACCEL: u8 = 0x04;
// Low-power filter and noise, normal bandwidth, 50 Hz, ±500 °/s.
const SETTINGS: [u8; 2] = [0x27, 0x02];

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Off,
    Configure,
    Range,
    Verify,
    Start,
    Running {
        last_sample: u64,
        sample_due: u64,
    },
    Stop,
}

/// Optional roll-rate assistance for an already running [accelerometer](crate::acceleration::Accelerometer).
#[derive(Default)]
pub struct TurnAssist {
    phase: Phase,
    next_ms: u64,
    retry_ms: u64,
}

impl TurnAssist {
    /// Return a fresh X turn rate in whole degrees per second when available.
    ///
    /// Poll after the accelerometer, leaving at least 450 µs until the next
    /// BMI270 access. Request assistance only after valid acceleration data.
    /// Keep polling with `enable = false` after play so shutdown can finish.
    /// Only shutdown can spend more than the remaining frame budget.
    ///
    /// # Errors
    ///
    /// Bus errors, inconsistent settings or 250 ms without a sample suspend
    /// assistance for two seconds. A failed power-down is retried separately.
    pub fn poll<I: I2c>(
        &mut self,
        bus: &mut I,
        now_ms: u64,
        enable: bool,
        available_us: u64,
        speed: BusSpeed,
    ) -> Result<Option<i16>, DriverError<I::Error>> {
        if !enable {
            self.phase = match self.phase {
                Phase::Running { .. } | Phase::Stop => Phase::Stop,
                _ => Phase::Off,
            };
        }
        if now_ms < self.next_ms
            || matches!(self.phase, Phase::Off) && (!enable || now_ms < self.retry_ms)
        {
            return Ok(None);
        }
        if let Phase::Running {
            last_sample,
            sample_due,
        } = self.phase
        {
            if now_ms.saturating_sub(last_sample) >= 250 {
                self.phase = Phase::Stop;
                self.retry_ms = now_ms.saturating_add(2000);
                return Err(DriverError::Timeout);
            }
            if now_ms < sample_due {
                return Ok(None);
            }
        }
        // At most two transactions (10 wire bytes) plus the display margin.
        let required_us = match speed {
            BusSpeed::Standard => 1650,
            BusSpeed::Fast => 950,
        };
        if !matches!(self.phase, Phase::Stop) && available_us < required_us {
            return Ok(None);
        }
        // Separate writes into different polls, including after a bus fault.
        self.next_ms = now_ms.saturating_add(3);
        let result = self.step(bus, now_ms);
        if result.is_err() {
            self.retry_ms = now_ms.saturating_add(2000);
            self.phase = match self.phase {
                Phase::Running { .. } => Phase::Stop,
                Phase::Stop => {
                    self.next_ms = now_ms.saturating_add(250);
                    Phase::Stop
                }
                _ => Phase::Off,
            };
        }
        result
    }

    fn step<I: I2c>(
        &mut self,
        bus: &mut I,
        now_ms: u64,
    ) -> Result<Option<i16>, DriverError<I::Error>> {
        let mut pair = [0; 2];
        self.phase = match self.phase {
            Phase::Off | Phase::Verify => {
                bus.write_read(BMI270, &[GYR_CONF], &mut pair)?;
                if pair == SETTINGS {
                    // Clear stale data from an earlier game.
                    bus.write_read(BMI270, &[GYRO_X], &mut pair)?;
                    Phase::Start
                } else if matches!(self.phase, Phase::Verify) {
                    return Err(DriverError::InvalidData);
                } else {
                    Phase::Configure
                }
            }
            Phase::Configure => {
                check_accelerometer(bus)?;
                // In advanced power save the second byte of a burst can
                // be missed. Give each register its own write and idle gap.
                bus.write(BMI270, &[GYR_CONF, SETTINGS[0]])?;
                Phase::Range
            }
            Phase::Range => {
                bus.write(BMI270, &[GYR_CONF + 1, SETTINGS[1]])?;
                Phase::Verify
            }
            Phase::Start => {
                check_accelerometer(bus)?;
                // A failed write may still have powered up the gyro, so
                // arm cleanup before sending the command.
                self.phase = Phase::Running {
                    last_sample: now_ms,
                    sample_due: now_ms.saturating_add(60),
                };
                bus.write(BMI270, &[PWR_CTRL, ACCEL | GYRO])?;
                self.phase
            }
            Phase::Running {
                ref mut sample_due,
                ref mut last_sample,
            } => {
                *sample_due = now_ms.saturating_add(20);
                bus.write_read(BMI270, &[STATUS], &mut pair[..1])?;
                if pair[0] & GYRO_READY == 0 {
                    return Ok(None);
                }
                bus.write_read(BMI270, &[GYRO_X], &mut pair)?;
                *last_sample = now_ms;
                return Ok(Some(
                    (i32::from(i16::from_le_bytes(pair)) * 500 / 32768) as i16,
                ));
            }
            Phase::Stop => {
                // A sensor reset may already have switched the gyro off.
                // Never re-enable another sensor while recovering.
                bus.write_read(BMI270, &[PWR_CTRL], &mut pair[..1])?;
                if pair[0] & GYRO != 0 {
                    bus.write(BMI270, &[PWR_CTRL, pair[0] & !GYRO])?;
                }
                Phase::Off
            }
        };
        Ok(None)
    }
}

fn check_accelerometer<I: I2c>(bus: &mut I) -> Result<(), DriverError<I::Error>> {
    let mut power = [0; 2];
    bus.write_read(BMI270, &[PWR_CONF], &mut power)?;
    if power != [0x03, ACCEL] {
        return Err(DriverError::InvalidData);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};
    use std::vec::Vec;

    struct Sensor {
        registers: [u8; 128],
        transfers: usize,
        writes: Vec<Vec<u8>>,
        fail_write: bool,
    }

    impl Sensor {
        fn new() -> Self {
            let mut registers = [0; 128];
            registers[0x40..0x44].copy_from_slice(&[0x17, 1, 0xa9, 0]);
            registers[0x7c..=0x7d].copy_from_slice(&[3, 4]);
            Self {
                registers,
                transfers: 0,
                writes: Vec::new(),
                fail_write: false,
            }
        }

        fn sample(&mut self, raw: i16) {
            self.registers[3] |= 0x40;
            self.registers[0x12..=0x13].copy_from_slice(&raw.to_le_bytes());
        }
    }

    impl ErrorType for Sensor {
        type Error = ErrorKind;
    }

    impl I2c for Sensor {
        fn transaction(&mut self, addr: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            self.transfers += 1;
            assert_eq!(addr, 0x68);
            match ops {
                [Operation::Write(reg), Operation::Read(out)] => {
                    let start = usize::from(reg[0]);
                    out.copy_from_slice(&self.registers[start..start + out.len()]);
                    if start == 0x12 {
                        self.registers[3] &= !0x40;
                    }
                }
                [Operation::Write(bytes)] => {
                    if core::mem::take(&mut self.fail_write) {
                        return Err(ErrorKind::Bus);
                    }
                    self.writes.push(bytes.to_vec());
                    let start = usize::from(bytes[0]);
                    self.registers[start..start + bytes.len() - 1].copy_from_slice(&bytes[1..]);
                }
                _ => panic!("unexpected transaction"),
            }
            Ok(())
        }
    }

    fn start(bus: &mut Sensor) -> TurnAssist {
        let mut turn = TurnAssist::default();
        for ms in [0, 12, 24, 36, 48] {
            assert_eq!(turn.poll(bus, ms, true, 950, BusSpeed::Fast).unwrap(), None);
        }
        assert_eq!(bus.registers[0x7d], 6);
        turn
    }

    #[test]
    fn motion_uses_fresh_data_and_only_toggles_gyro_power_in_subsequent_bursts() {
        let mut bus = Sensor::new();
        bus.sample(1000);
        let mut turn = start(&mut bus);
        assert_eq!(bus.registers[3], 0);
        assert_eq!(bus.writes[..2], [[0x42, 0x27], [0x43, 2]]);
        let before = bus.transfers;
        for (ms, speed, budget) in [
            (107, BusSpeed::Fast, 950),
            (108, BusSpeed::Fast, 949),
            (114, BusSpeed::Standard, 1649),
        ] {
            turn.poll(&mut bus, ms, true, budget, speed).unwrap();
        }
        assert_eq!(before, bus.transfers);
        bus.sample(-16384);
        for (ms, expected) in [(120, Some(-250)), (140, None)] {
            assert_eq!(
                turn.poll(&mut bus, ms, true, 1650, BusSpeed::Standard)
                    .unwrap(),
                expected
            );
        }
        bus.sample(i16::MAX);
        assert_eq!(
            turn.poll(&mut bus, 160, true, 950, BusSpeed::Fast).unwrap(),
            Some(499)
        );
        turn.poll(&mut bus, 165, false, 0, BusSpeed::Fast).unwrap();
        assert_eq!(bus.registers[0x7d], 4);
        let off = bus.transfers;
        turn.poll(&mut bus, 600, false, 5000, BusSpeed::Fast)
            .unwrap();
        assert_eq!(off, bus.transfers);
        for ms in [700, 716, 732] {
            turn.poll(&mut bus, ms, ms < 732, 950, BusSpeed::Fast)
                .unwrap();
        }
        assert_eq!(
            bus.writes[2..],
            [[0x7d, 6], [0x7d, 4], [0x7d, 6], [0x7d, 4]]
        );
        assert_eq!(bus.registers[0x40..=0x41], [0x17, 1]);
        assert_eq!(bus.registers[0x7c..=0x7d], [3, 4]);
    }

    #[test]
    fn missing_samples_trigger_cleanup_even_without_spare_frame_time() {
        let mut bus = Sensor::new();
        let mut turn = start(&mut bus);
        assert!(matches!(
            turn.poll(&mut bus, 298, true, 0, BusSpeed::Fast),
            Err(DriverError::Timeout)
        ));
        turn.poll(&mut bus, 314, true, 0, BusSpeed::Fast).unwrap();
        assert_eq!(bus.registers[0x7d], 4);
        let before = bus.transfers;
        turn.poll(&mut bus, 2297, true, 4000, BusSpeed::Standard)
            .unwrap();
        assert_eq!(bus.transfers, before);
        turn.poll(&mut bus, 2298, true, 4000, BusSpeed::Standard)
            .unwrap();
        assert!(bus.transfers > before);
    }

    #[test]
    fn failed_shutdown_is_retried_without_reenabling_a_reset_accelerometer() {
        for reset in [true, false] {
            let mut bus = Sensor::new();
            let mut turn = start(&mut bus);
            bus.fail_write = true;
            assert!(matches!(
                turn.poll(&mut bus, 64, false, 0, BusSpeed::Fast),
                Err(DriverError::I2c(ErrorKind::Bus))
            ));
            let before = bus.transfers;
            turn.poll(&mut bus, 313, false, 0, BusSpeed::Fast).unwrap();
            assert_eq!(before, bus.transfers);
            if reset {
                bus.registers[0x7d] = 0;
            }
            turn.poll(&mut bus, 314, false, 0, BusSpeed::Fast).unwrap();
            assert_eq!(bus.registers[0x7d], if reset { 0 } else { 4 });
        }
    }

    #[test]
    fn invalid_power_or_range_prevents_gyro_startup() {
        for (ms, reg) in [(16, 0x7c), (48, 0x43), (64, 0x7d)] {
            let mut turn = TurnAssist::default();
            let mut bus = Sensor::new();
            for now in (0..ms).step_by(16) {
                turn.poll(&mut bus, now, true, 950, BusSpeed::Fast).unwrap();
            }
            bus.registers[reg] = 0;
            assert!(matches!(
                turn.poll(&mut bus, ms, true, 950, BusSpeed::Fast),
                Err(DriverError::InvalidData)
            ));
            assert!(
                bus.writes
                    .iter()
                    .all(|write| matches!(write[0], 0x42 | 0x43))
            );
        }
    }
}
