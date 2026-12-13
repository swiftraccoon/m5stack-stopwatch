//! Schedule accelerometer work around scanout and isolate the optional
//! six-axis diagnostic from normal low-power readings.

use embedded_hal::i2c::I2c;
use esp_hal::delay::Delay;
use esp_hal::i2c::master::Error as BusError;
use esp_hal::time::Instant;
use familiar_drivers::acceleration::{Accelerometer, BusSpeed};

pub struct MotionSensor {
    sensor: Accelerometer,
    pub samples: u32,
}

impl MotionSensor {
    pub fn new(speed: BusSpeed) -> Self {
        // Exercise a cold upload in the standalone benchmark. The capture
        // benchmark also covers reusing an already running sensor.
        let mut sensor = if cfg!(any(
            feature = "rest-test",
            all(feature = "motion-test", not(feature = "panel-capture"))
        )) {
            Accelerometer::cold_start()
        } else {
            Accelerometer::default()
        };
        sensor.set_bus_speed(speed);
        Self { sensor, samples: 0 }
    }

    /// Prefer spare time after rendering. Hand the sample to the next input
    /// pass so that a pickup and a touch share the same timestamp.
    pub fn sample_between_frames(
        &mut self,
        bus: &mut impl I2c<Error = BusError>,
        clock: Instant,
        scans: &crate::pacing::ScanClock,
    ) -> Option<[i16; 3]> {
        let now = clock.elapsed().as_millis();
        self.sample(bus, now, scans.remaining_us(clock))
    }

    pub fn sample(
        &mut self,
        bus: &mut impl I2c<Error = BusError>,
        now: u64,
        budget: u64,
    ) -> Option<[i16; 3]> {
        match self.sensor.poll_for_frame(bus, Delay::new(), now, budget) {
            Ok(Some(mg)) => {
                if self.samples == 0 {
                    crate::println!("BMI270 ready at {now} ms, acceleration {mg:?} mg");
                }
                self.samples = self.samples.saturating_add(1);
                Some(mg)
            }
            Ok(None) => None,
            Err(error) => {
                crate::println!("BMI270 unavailable at {now} ms, retrying: {error:?}");
                self.samples = 0;
                None
            }
        }
    }
}

#[cfg(feature = "diagnostics")]
use bmi2::{
    Bmi2,
    config::BMI270_CONFIG_FILE,
    interface::I2cAddr,
    types::{
        AccBwp, AccConf, AccRange, BMI270_CHIP_ID, Burst, Error, GyrBwp, GyrConf, GyrRange,
        GyrRangeVal, Odr, OisRange, PerfMode, PwrCtrl,
    },
};

/// A failed probe, configuration, sample, or shutdown fails the diagnostic.
#[cfg(feature = "diagnostics")]
pub fn bring_up(i2c: &mut impl I2c<Error = BusError>) -> Result<(), Error<BusError>> {
    let mut imu = Bmi2::<_, _, 32>::new_i2c(i2c, Delay::new(), I2cAddr::Default, Burst::new(32));

    // The generic driver also accepts other Bosch parts. Never send a BMI270
    // configuration image to a different chip.
    let chip_id = imu.get_chip_id()?;
    if chip_id != BMI270_CHIP_ID {
        crate::println!("Expected BMI270 chip ID 0x24, got 0x{:02X}", chip_id);
        return Err(Error::InvalidChipId);
    }

    let result = (|| {
        imu.init(&BMI270_CONFIG_FILE)?;
        // bmi2 0.1.2 checks just bit 0, also set for several error codes.
        let status = imu.get_internal_status()?;
        if !familiar_drivers::acceleration::initialized(&status) {
            crate::println!(
                "BMI270 initialization failed (message {}, remap error {}, ODR error {})",
                status.message as u8,
                status.axes_remap_error,
                status.odr_50hz_error
            );
            return Err(Error::InitFailed);
        }

        imu.disable_power_save()?;
        imu.set_acc_conf(AccConf {
            odr: Odr::Odr100,
            bwp: AccBwp::NormAvg4,
            filter_perf: PerfMode::Perf,
        })?;
        imu.set_acc_range(AccRange::Range8g)?;
        imu.set_gyr_conf(GyrConf {
            odr: Odr::Odr200,
            bwp: GyrBwp::Norm,
            noise_perf: PerfMode::Power,
            filter_perf: PerfMode::Perf,
        })?;
        imu.set_gyr_range(GyrRange {
            range: GyrRangeVal::Range2000,
            ois_range: OisRange::Range250,
        })?;
        imu.set_pwr_ctrl(PwrCtrl {
            aux_en: false,
            gyr_en: true,
            acc_en: true,
            temp_en: false,
        })?;

        for sample in 1..=3 {
            Delay::new().delay_millis(100);
            let status = imu.get_status()?;
            if !status.acc_data_ready || !status.gyr_data_ready {
                crate::println!("BMI270 sample {} was not ready", sample);
                return Err(Error::InitFailed);
            }
            let data = imu.get_data()?;
            crate::println!(
                "BMI270 sample {} at {} ticks, raw acc ±8g ({}, {}, {}), gyro ±2000 dps ({}, {}, {})",
                sample,
                data.time,
                data.acc.x,
                data.acc.y,
                data.acc.z,
                data.gyr.x,
                data.gyr.y,
                data.gyr.z
            );
        }
        Ok(())
    })();

    // Attempt both writes even after a failed sample or configuration.
    let suspend = imu.set_pwr_ctrl(PwrCtrl::from_reg(0));
    let power_save = imu.enable_power_save();
    if let Err(error) = suspend.as_ref().and(power_save.as_ref()) {
        crate::println!("BMI270 shutdown failed ({:?})", error);
    }
    result.and(suspend).and(power_save)
}
