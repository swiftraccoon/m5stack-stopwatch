//! StopWatch board power-up. Keep the USB mux, PMIC charge settings and
//! calendar untouched. The display and touch controller share a reset cycle.

use crate::println;
use embedded_hal::i2c::I2c;
use esp_hal::delay::Delay;
use esp_hal::i2c::master::{Config, I2c as Master};
use esp_hal::time::{Instant, Rate};
use familiar_drivers::{DriverError, acceleration::BusSpeed, ioe, pmic, rtc, touch};

/// Use the 100 kHz boot speed for board controls, then restore the sensor
/// clock even if the operation returned an error. Skip work if switching fails.
pub fn with_standard_bus<T>(
    bus: &mut Master<'_, esp_hal::Blocking>,
    speed: BusSpeed,
    work: impl FnOnce(&mut Master<'_, esp_hal::Blocking>) -> T,
) -> Option<T> {
    if speed == BusSpeed::Standard {
        return Some(work(bus));
    }
    let config = |khz| Config::default().with_frequency(Rate::from_khz(khz));
    if let Err(error) = bus.apply_config(&config(100)) {
        println!("Standard bus unavailable: {error:?}");
        return None;
    }
    let result = work(bus);
    if let Err(error) = bus.apply_config(&config(400)) {
        println!("Sensor clock restore failed: {error:?}");
    }
    Some(result)
}

/// Hold panel CS high throughout this sequence. Both I²C endpoints use 100 kHz.
pub fn power_up<I: I2c>(bus: &mut I) -> Result<(), DriverError<I::Error>> {
    const SUPPLY_RAILS: u8 = (1 << 2) | (1 << 1);
    let delay = Delay::new();
    let mut state = [0u8; 1];
    bus.write_read(pmic::ADDRESS, &[pmic::PWR_CFG], &mut state)?;
    // Enable L1/L2 without changing the charge, boost or LED bits.
    if state[0] & SUPPLY_RAILS != SUPPLY_RAILS {
        bus.write(pmic::ADDRESS, &[pmic::PWR_CFG, state[0] | SUPPLY_RAILS])?;
        delay.delay_millis(10);
    }
    let mut io = ioe::M5Ioe::new(&mut *bus, ioe::ADDRESS);
    // The expander can start later than the CPU on battery power.
    let start = Instant::now();
    loop {
        match io.read_uid() {
            Ok(uid) => {
                println!("M5IOE1 ID {uid:#06x}");
                break;
            }
            Err(e) if start.elapsed().as_millis() >= 500 => return Err(e),
            Err(_) => delay.delay_millis(5),
        }
    }
    io.reset_stopwatch_display(&mut Delay::new())
}

pub fn report<I: I2c>(bus: &mut I) {
    let mut power = pmic::M5Pmic::new(&mut *bus);
    println!(
        "M5PM1 source {:?}, battery mV {:?}",
        power.read_power_source(),
        power.read_battery_mv()
    );
    let mut clock = rtc::Rx8130::new(&mut *bus);
    println!(
        "RX8130CE flags {:?}, calendar {:?}",
        clock.read_flags(),
        clock.read_time()
    );
    let mut panel = touch::Cst820::new(bus);
    for retry in 0..8 {
        match panel
            .read_identity()
            .and_then(|id| panel.disable_auto_sleep().map(|()| id))
        {
            Ok(id) => {
                println!("CST820B identity {id:02x?}, polling enabled");
                return;
            }
            Err(e) if retry == 7 => println!("CST820B not ready: {e:?}, keys remain active"),
            Err(_) => Delay::new().delay_millis(10),
        }
    }
}

#[cfg(feature = "diagnostics")]
pub fn test_motor<I: I2c>(bus: &mut I) -> Result<(), DriverError<I::Error>> {
    let mut io = ioe::M5Ioe::new(bus, ioe::ADDRESS);
    io.set_pwm_frequency(1000)?;
    let started = io.set_pwm(ioe::PwmChannel::One, 0x0600, true, false);
    if started.is_ok() {
        Delay::new().delay_millis(150);
    }
    let stop = io.set_pwm(ioe::PwmChannel::One, 0, false, false);
    started.and(stop)
}
