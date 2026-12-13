//! BMI270 acceleration in chip coordinates. Cold starts load Bosch's image
//! between frames. A processor reset can leave the sensor initialized.

use bmi2::Bmi2;
use bmi2::config::BMI270_CONFIG_FILE;
use bmi2::interface::I2cAddr;
use bmi2::types::{
    AccBwp, AccConf, AccRange, BMI270_CHIP_ID, Burst, Cmd, Error, InternalStatus, Message, Odr,
    PerfMode, PwrConf, PwrCtrl,
};
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

// Two transactions, 30 bytes including slave and register addresses, take
// about 2.7 ms on the shared 100 kHz bus. INIT_ADDR counts 16-bit words.
const CHUNK: usize = 24;
const INIT_DATA: u8 = 0x5e;
const ACC_CONF: u8 = 0x40;

// The poll timestamp precedes the command. Add the full 3 ms transaction
// budget and one tick for timestamps rounded down to whole milliseconds.
const COMMAND_MARGIN_MS: u64 = 4;

#[derive(Clone, Copy, Default)]
enum Stage {
    #[default]
    Probe,
    Reset,
    Upload(usize),
    Commit,
    Starting,
    Configure,
    Verify,
    Sampling(u8),
}

/// Scheduling budget for the configured I²C clock. Changing this value
/// leaves the bus hardware and the accelerometer registers untouched.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum BusSpeed {
    /// Standard mode at 100 kHz.
    #[default]
    Standard,
    /// Fast mode at 400 kHz.
    Fast,
}

/// A low-power 50 Hz BMI270 accelerometer sharing the system bus.
/// By default a warm device reuses its configuration image.
#[derive(Default)]
pub struct Accelerometer {
    stage: Stage,
    next_ms: u64,
    last_service_ms: u64,
    force_upload: bool,
    speed: BusSpeed,
}

impl Accelerometer {
    /// Exercise the full reset and image upload even on a warm device.
    pub const fn cold_start() -> Self {
        Self {
            stage: Stage::Probe,
            next_ms: 0,
            last_service_ms: 0,
            force_upload: true,
            speed: BusSpeed::Standard,
        }
    }

    /// Match the transfer budgets to the bus clock, including after a
    /// fallback to standard mode. Defaults to 100 kHz.
    pub fn set_bus_speed(&mut self, speed: BusSpeed) {
        self.speed = speed;
    }

    /// Prefer spare scan time, but allow one transaction group after 50 ms
    /// without progress. A busy scene must not starve setup or leave holes
    /// in a pickup gesture. The normal readiness and retry timers still apply.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::poll`].
    pub fn poll_for_frame<I: I2c>(
        &mut self,
        bus: &mut I,
        delay: impl DelayNs,
        now_ms: u64,
        spare_us: u64,
    ) -> Result<Option<[i16; 3]>, Error<I::Error>> {
        let budget = if now_ms.saturating_sub(self.last_service_ms) >= 50 {
            // At most one 24-byte upload or one setup/sampling step.
            3600
        } else {
            spare_us
        };
        self.poll(bus, delay, now_ms, budget)
    }

    /// Advance setup or return one fresh `[X, Y, Z]` sample in milli-g.
    ///
    /// Pass a monotonic millisecond timestamp and the spare time before the
    /// next frame. The budget estimates bus time under normal conditions.
    /// Missed polls never trigger catch-up bursts.
    ///
    /// # Errors
    ///
    /// Returns chip identification, configuration or bus failures. Keep
    /// polling to retry after a two-second pause.
    pub fn poll<I: I2c>(
        &mut self,
        bus: &mut I,
        delay: impl DelayNs,
        now_ms: u64,
        available_us: u64,
    ) -> Result<Option<[i16; 3]>, Error<I::Error>> {
        if now_ms < self.next_ms {
            return Ok(None);
        }
        // Reserve 600 µs for setup and polling the display edge regardless
        // of clock speed. Allow six address bytes per upload and transfer
        // complete words. Verification includes four transactions.
        let (byte_us, sample_us, setup_us) = match self.speed {
            BusSpeed::Standard => (100, 1850, 3000),
            BusSpeed::Fast => (30, 1050, 1500),
        };
        let chunk = match self.stage {
            Stage::Upload(_) => {
                let bytes = (available_us.saturating_sub(600 + 6 * byte_us) / byte_us)
                    .min(CHUNK as u64) as usize
                    & !1;
                if bytes == 0 {
                    return Ok(None);
                }
                bytes
            }
            Stage::Sampling(_) if available_us >= sample_us => 0,
            Stage::Sampling(_) => return Ok(None),
            _ if available_us >= setup_us => 0,
            _ => return Ok(None),
        };
        self.last_service_ms = now_ms;
        let result = self.step(bus, delay, now_ms, chunk);
        if result.is_err() {
            self.stage = Stage::Probe;
            self.next_ms = now_ms.saturating_add(2_000);
        }
        result
    }

    fn step<I: I2c>(
        &mut self,
        bus: &mut I,
        delay: impl DelayNs,
        now_ms: u64,
        chunk: usize,
    ) -> Result<Option<[i16; 3]>, Error<I::Error>> {
        let address = I2cAddr::Default;
        let mut imu = Bmi2::<_, _, 32>::new_i2c(bus, delay, address, Burst::new(32));
        self.stage = match self.stage {
            Stage::Probe => {
                if imu.get_chip_id()? != BMI270_CHIP_ID {
                    return Err(Error::InvalidChipId);
                }
                if !self.force_upload && initialized(&imu.get_internal_status()?) {
                    imu.disable_power_save()?;
                    Stage::Configure
                } else {
                    // INIT_CTRL=1 is permitted only once per sensor reset.
                    imu.send_cmd(Cmd::SoftReset)?;
                    self.next_ms = now_ms.saturating_add(2 + COMMAND_MARGIN_MS);
                    Stage::Reset
                }
            }
            Stage::Reset => {
                imu.disable_power_save()?;
                imu.set_init_ctrl(0)?;
                Stage::Upload(0)
            }
            Stage::Upload(offset) => {
                let end = (offset + chunk).min(BMI270_CONFIG_FILE.len());
                let chunk = &BMI270_CONFIG_FILE[offset..end];
                let mut packet = [0; CHUNK + 1];
                packet[0] = INIT_DATA;
                packet[1..=chunk.len()].copy_from_slice(chunk);
                imu.set_init_addr((offset / 2) as u16)?;
                // bmi2 only exposes a single-byte setter or a blocking full upload.
                imu.release()
                    .write(address.addr(), &packet[..=chunk.len()])
                    .map_err(Error::Comm)?;
                if end == BMI270_CONFIG_FILE.len() {
                    Stage::Commit
                } else {
                    Stage::Upload(end)
                }
            }
            Stage::Commit => {
                imu.set_init_ctrl(1)?;
                self.next_ms = now_ms.saturating_add(20 + COMMAND_MARGIN_MS);
                Stage::Starting
            }
            Stage::Starting => {
                if !initialized(&imu.get_internal_status()?) {
                    return Err(Error::InitFailed);
                }
                Stage::Configure
            }
            Stage::Configure => {
                // Bosch BST-BMI270-DS000-08, p. 20, low-power 50 Hz recipe.
                imu.set_pwr_ctrl(PwrCtrl::from_reg(0x04))?;
                imu.set_acc_conf(AccConf {
                    odr: Odr::Odr50,
                    bwp: AccBwp::Osr2Avg2,
                    filter_perf: PerfMode::Power,
                })?;
                imu.set_acc_range(AccRange::Range4g)?;
                imu.set_pwr_conf(PwrConf::from_reg(0x03))?;
                self.next_ms = now_ms.saturating_add(20);
                Stage::Verify
            }
            Stage::Verify => {
                // bmi2's ACC_CONF and ACC_RANGE decoders panic on reserved
                // values. Verify the raw bytes before relying on the scale.
                if imu.get_pwr_ctrl()?.to_reg() != 0x04 || !imu.get_pwr_conf()?.power_save {
                    return Err(Error::InitFailed);
                }
                // Clear any ready sample left over from a different range.
                imu.get_acc_data()?;
                let mut settings = [0; 2];
                imu.release()
                    .write_read(address.addr(), &[ACC_CONF], &mut settings)
                    .map_err(Error::Comm)?;
                if settings != [0x17, 0x01] {
                    return Err(Error::InitFailed);
                }
                self.next_ms = now_ms.saturating_add(20);
                Stage::Sampling(0)
            }
            Stage::Sampling(misses) => {
                self.next_ms = now_ms.saturating_add(20);
                if imu.get_status()?.acc_data_ready {
                    let raw = imu.get_acc_data()?;
                    self.stage = Stage::Sampling(0);
                    return Ok(Some([raw.x, raw.y, raw.z].map(milli_g)));
                }
                // A sensor-only power loss clears DRDY and requires a new upload.
                if misses >= 7 {
                    return Err(Error::InitFailed);
                }
                Stage::Sampling(misses + 1)
            }
        };
        Ok(None)
    }
}

fn milli_g(raw: i16) -> i16 {
    // ±4 g gives 8192 counts/g. Round symmetrically, including i16::MIN.
    let scaled = i32::from(raw) * 1000;
    ((scaled + scaled.signum() * 4096) / 8192) as i16
}

/// Require an exact initialization success and no remap or bandwidth errors.
/// Checking bit zero alone would also accept several error codes.
pub fn initialized(status: &InternalStatus) -> bool {
    matches!(status.message, Message::InitOk) && !status.axes_remap_error && !status.odr_50hz_error
}

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

    use super::*;

    struct Delay;

    impl DelayNs for Delay {
        fn delay_ns(&mut self, ns: u32) {
            // Only the advanced power save transition may block a poll.
            assert_eq!(ns, 450_000);
        }
    }

    struct Sensor {
        regs: [u8; 128],
        transfers: usize,
        uploaded: usize,
        fail: bool,
    }

    impl Sensor {
        fn warm() -> Self {
            let mut regs = [0; 128];
            regs[0x00] = 0x24;
            regs[0x21] = 1;
            regs[0x7c] = 3;
            Self {
                regs,
                transfers: 0,
                uploaded: 0,
                fail: false,
            }
        }
    }

    impl ErrorType for Sensor {
        type Error = ErrorKind;
    }

    impl I2c for Sensor {
        fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            assert_eq!(address, 0x68);
            self.transfers += 1;
            if core::mem::take(&mut self.fail) {
                return Err(ErrorKind::Bus);
            }
            match ops {
                [Operation::Write(addr), Operation::Read(out)] => {
                    let start = usize::from(addr[0]);
                    out.copy_from_slice(&self.regs[start..start + out.len()]);
                    if start == 0x0c {
                        self.regs[3] &= !0x80;
                    }
                }
                [Operation::Write(bytes)] => match *bytes {
                    [0x7e, 0xb6] => {
                        self.regs[0x21] = 0;
                        self.regs[0x7c] = 3;
                        self.uploaded = 0;
                    }
                    [0x5b, low, high] => {
                        let word = (usize::from(*high) << 4) | usize::from(*low);
                        assert_eq!(word * 2, self.uploaded);
                    }
                    [0x5e, data @ ..] => {
                        assert_eq!(self.regs[0x7c] & 1, 0);
                        assert!(data.len().is_multiple_of(2));
                        let end = self.uploaded + data.len();
                        assert_eq!(data, &BMI270_CONFIG_FILE[self.uploaded..end]);
                        self.uploaded = end;
                    }
                    [0x59, 1] => {
                        assert_eq!(self.uploaded, 8192);
                        assert_eq!(self.regs[0x21], 0);
                        self.regs[0x21] = 1;
                    }
                    [reg, value] => self.regs[usize::from(*reg)] = *value,
                    _ => panic!("unexpected write"),
                },
                _ => panic!("unexpected transaction"),
            }
            Ok(())
        }
    }

    #[test]
    fn cold_start_uploads_complete_words_within_each_budget_and_waits_for_startup() {
        for (mut imu, status) in [
            (Accelerometer::default(), 0),
            (Accelerometer::cold_start(), 1),
        ] {
            let mut bus = Sensor::warm();
            bus.regs[0x21] = status;
            imu.poll(&mut bus, Delay, 0, 2999).unwrap();
            assert_eq!(bus.transfers, 0);
            imu.poll(&mut bus, Delay, 1, 3000).unwrap();
            assert_eq!(bus.regs[0x21], 0);
            let reset = bus.transfers;
            imu.poll(&mut bus, Delay, 6, 3000).unwrap();
            assert_eq!(bus.transfers, reset);
            imu.poll(&mut bus, Delay, 7, 3000).unwrap();

            let mut now = 7;
            for (budget, bytes) in [(1399, 0), (1400, 2), (1799, 4), (3600, 24), (8000, 24)]
                .into_iter()
                .cycle()
            {
                now += 16;
                let start = bus.uploaded;
                let transfers = bus.transfers;
                imu.poll(&mut bus, Delay, now, budget).unwrap();
                assert_eq!(bus.uploaded, (start + bytes).min(8192));
                assert_eq!(bus.transfers - transfers, if bytes == 0 { 0 } else { 2 });
                if bus.uploaded == 8192 {
                    break;
                }
            }
            imu.poll(&mut bus, Delay, now + 16, 3000).unwrap();
            assert_eq!(bus.regs[0x21], 1);
            let committed = bus.transfers;
            imu.poll(&mut bus, Delay, now + 39, 3000).unwrap();
            assert_eq!(bus.transfers, committed);
            imu.poll(&mut bus, Delay, now + 40, 3000).unwrap();
            imu.poll(&mut bus, Delay, now + 56, 3000).unwrap();
            assert_eq!(bus.regs[0x7d], 4);
        }
    }

    #[test]
    fn fast_upload_reserves_overhead_and_resumes_on_a_slower_bus() {
        let mut imu = Accelerometer::cold_start();
        imu.set_bus_speed(BusSpeed::Fast);
        let mut bus = Sensor::warm();
        imu.poll(&mut bus, Delay, 0, 1499).unwrap();
        assert_eq!(bus.transfers, 0);
        imu.poll(&mut bus, Delay, 1, 1500).unwrap();
        imu.poll(&mut bus, Delay, 7, 1500).unwrap();
        let before = bus.transfers;
        for (budget, bytes) in [(839, 0), (840, 2), (1499, 22), (1500, 24)] {
            let start = bus.uploaded;
            imu.poll(&mut bus, Delay, 30 + budget, budget).unwrap();
            assert_eq!(bus.uploaded - start, bytes);
        }
        assert_eq!(bus.transfers - before, 6);
        imu.set_bus_speed(BusSpeed::Standard);
        imu.poll(&mut bus, Delay, 1600, 1500).unwrap();
        assert_eq!(bus.uploaded, 50);
    }

    #[test]
    fn fast_mode_uses_only_fresh_samples_with_time_for_both_reads() {
        let mut imu = Accelerometer::default();
        imu.set_bus_speed(BusSpeed::Fast);
        let mut bus = Sensor::warm();
        for now in [0, 16, 36] {
            imu.poll(&mut bus, Delay, now, 1500).unwrap();
        }
        let before = bus.transfers;
        bus.regs[3] = 0x80;
        imu.poll(&mut bus, Delay, 56, 1049).unwrap();
        assert_eq!(bus.transfers, before);
        assert!(imu.poll(&mut bus, Delay, 57, 1050).unwrap().is_some());
        assert_eq!(bus.transfers, before + 2);
        assert!(imu.poll(&mut bus, Delay, 77, 1050).unwrap().is_none());
    }

    #[test]
    fn busy_frames_cannot_starve_setup_or_motion_readings() {
        for speed in [BusSpeed::Fast, BusSpeed::Standard] {
            let mut imu = Accelerometer::default();
            imu.set_bus_speed(speed);
            let mut bus = Sensor::warm();
            let mut samples = 0;
            for now in (0..=510).step_by(17) {
                bus.regs[3] = 0x80;
                let before = bus.transfers;
                let sample = imu.poll_for_frame(&mut bus, Delay, now, 0).unwrap();
                if now == 0 || now % 51 != 0 {
                    assert_eq!(bus.transfers, before);
                }
                samples += usize::from(sample.is_some());
            }
            assert_eq!(samples, 7);
        }
    }

    #[test]
    fn warm_start_discards_stale_data_then_reads_only_fresh_acceleration() {
        let mut imu = Accelerometer::default();
        let mut bus = Sensor::warm();
        bus.regs[3] = 0x80;
        for now in [0, 16, 36] {
            assert!(imu.poll(&mut bus, Delay, now, 3000).unwrap().is_none());
        }
        assert_eq!(bus.uploaded, 0);
        assert_eq!(&bus.regs[0x7c..=0x7d], &[3, 4]);
        assert_eq!(&bus.regs[0x40..=0x41], &[0x17, 1]);
        assert_eq!(bus.regs[3], 0);
        bus.regs[3] = 0x80;
        bus.regs[0x0c..0x12].copy_from_slice(&[0, 0xe0, 0, 0x20, 0, 0x80]);
        let transfers = bus.transfers;
        imu.poll(&mut bus, Delay, 55, 3000).unwrap();
        imu.poll(&mut bus, Delay, 56, 1849).unwrap();
        assert_eq!(bus.transfers, transfers);
        assert_eq!(
            imu.poll(&mut bus, Delay, 57, 1850).unwrap(),
            Some([-1000, 1000, -4000])
        );
        assert!(imu.poll(&mut bus, Delay, 77, 1850).unwrap().is_none());
    }

    #[test]
    fn milli_g_rounds_symmetrically_at_zero_and_full_scale() {
        assert_eq!(
            [i16::MIN, -5, -4, 4, 5, i16::MAX].map(milli_g),
            [-4000, -1, 0, 0, 1, 4000]
        );
    }

    #[test]
    fn sensor_power_loss_triggers_a_fresh_probe_and_upload() {
        let mut imu = Accelerometer::default();
        let mut bus = Sensor::warm();
        for now in [0, 16, 36] {
            imu.poll(&mut bus, Delay, now, 3000).unwrap();
        }
        bus.regs[0x21] = 0;
        bus.regs[0x7d] = 0;
        for now in (56..196).step_by(20) {
            assert!(imu.poll(&mut bus, Delay, now, 3000).unwrap().is_none());
        }
        assert!(matches!(
            imu.poll(&mut bus, Delay, 196, 3000),
            Err(Error::InitFailed)
        ));
        for now in [2196, 2212, 2228] {
            imu.poll(&mut bus, Delay, now, 3600).unwrap();
        }
        assert_eq!(bus.uploaded, 24);
    }

    #[test]
    fn wrong_chip_and_bus_faults_pause_before_another_probe() {
        let mut imu = Accelerometer::default();
        let mut bus = Sensor::warm();
        bus.regs[0] = 0x27;
        assert!(matches!(
            imu.poll(&mut bus, Delay, 0, 3000),
            Err(Error::InvalidChipId)
        ));
        imu.poll(&mut bus, Delay, 1999, 3000).unwrap();
        assert_eq!(bus.transfers, 1);
        bus.fail = true;
        assert!(matches!(
            imu.poll(&mut bus, Delay, 2000, 3000),
            Err(Error::Comm(ErrorKind::Bus))
        ));
        bus.regs[0] = 0x24;
        imu.poll(&mut bus, Delay, 3999, 3000).unwrap();
        assert_eq!(bus.transfers, 2);
        imu.poll(&mut bus, Delay, 4000, 3000).unwrap();
        assert_eq!(bus.regs[0x7c] & 1, 0);
    }

    #[test]
    fn bad_range_readback_is_an_error_instead_of_a_decoder_panic() {
        let mut imu = Accelerometer::default();
        let mut bus = Sensor::warm();
        imu.poll(&mut bus, Delay, 0, 3000).unwrap();
        imu.poll(&mut bus, Delay, 16, 3000).unwrap();
        bus.regs[0x41] = 0xff;
        assert!(matches!(
            imu.poll(&mut bus, Delay, 36, 3000),
            Err(Error::InitFailed)
        ));
    }
}
