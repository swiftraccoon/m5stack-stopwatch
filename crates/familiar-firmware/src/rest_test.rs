//! Script the watch controls with a temporary pet. Gameplay replays take
//! precedence when a developer links several test features at once.

use crate::println;
use esp_hal::{Blocking, i2c::master::I2c};

pub const ENABLED: bool = !cfg!(any(
    feature = "motion-test",
    feature = "star-test",
    feature = "trail-test",
    feature = "friends-test",
    feature = "diagnostics",
));

// Never capture a real password in a GRAM dump.
pub const PHONE: bool = ENABLED
    && cfg!(all(
        feature = "wireless-test",
        not(feature = "panel-capture")
    ));

#[derive(Default)]
pub struct Replay {
    start: Option<u64>,
    rates: u32,
    checked_wake: bool,
    checked_phone: bool,
    finished: bool,
}

impl Replay {
    /// Time the script from the first scan after the boot readback. A full
    /// serial panel capture can otherwise skip the first several gestures.
    pub fn elapsed(&mut self, now: u64) -> u64 {
        if now == 0 {
            return 0;
        }
        now.saturating_sub(*self.start.get_or_insert(now))
    }

    pub fn contact(now: u64, live: Option<(u16, u16)>) -> Option<(u16, u16)> {
        if !ENABLED {
            return live;
        }
        match now {
            // A silent cuddle starts the speech cooldown. The second
            // cuddle then exercises the ordinary wake chirp.
            250..390 => Some((116, 116)),
            600..740 => Some((116, 205)),   // Details
            990..1130 => Some((116, 185)),  // Watch
            1350..1480 => Some((116, 96)),  // Sound
            1750..1890 => Some((116, 120)), // Pulse
            2950..3100 => Some((89, 185)),  // Rest now
            5200..5350 => Some((116, 116)), // Wake and pet
            26_000..26_140 if PHONE => Some((116, 205)),
            26_400..26_540 if PHONE => Some((116, 185)),
            26_800..26_940 if PHONE => Some((149, 145)),
            27_200..27_340 if PHONE => Some((116, 155)),
            30_000..30_140 if PHONE => Some((116, 180)),
            30_400..30_540 if PHONE => Some((154, 180)),
            _ => live,
        }
    }

    pub fn check_wake(&mut self, now: u64) -> bool {
        ENABLED && now >= 5700 && !core::mem::replace(&mut self.checked_wake, true)
    }

    pub fn check_phone(&mut self, now: u64) -> bool {
        PHONE && now >= 28_500 && !core::mem::replace(&mut self.checked_phone, true)
    }

    pub fn request_turn(now: u64) -> bool {
        ENABLED && (13_000..17_500).contains(&now)
    }

    pub fn sampled(&mut self) {
        self.rates += 1;
    }

    /// Report gyro activity and independently check that gyro power is off.
    pub fn finish(&mut self, now: u64, bus: &mut I2c<'_, Blocking>) -> bool {
        if !ENABLED || self.finished || now < 18_000 {
            return false;
        }
        self.finished = true;
        let mut power = [0u8; 2];
        let mut settings = [0u8; 4];
        if bus.write_read(0x68, &[0x7c], &mut power).is_ok()
            && bus.write_read(0x68, &[0x40], &mut settings).is_ok()
        {
            println!(
                "BMI270 gyro samples {}, power {power:02x?}, settings {settings:02x?}",
                self.rates
            );
        } else {
            println!("BMI270 gyro readback unavailable");
        }
        true
    }
}

#[cfg(feature = "sleep-test")]
fn sleep_marker(value: Option<u32>) -> u32 {
    use portable_atomic::{AtomicU32, Ordering::Relaxed};
    #[esp_hal::ram(unstable(rtc_fast, persistent))]
    static STATUS: AtomicU32 = AtomicU32::new(0);
    if let Some(value) = value {
        STATUS.store(value, Relaxed);
    }
    STATUS.load(Relaxed)
}

// USB serial can go quiet during sleep. Keep the total time and panel
// comparison in RTC memory so a manual reset can report the result.
#[cfg(feature = "sleep-test")]
pub struct SleepProbe {
    count: u8,
    total: u32,
}

#[cfg(feature = "sleep-test")]
impl SleepProbe {
    pub fn new() -> Self {
        let value = sleep_marker(None);
        let previous = value >> 24;
        let done = matches!(previous, 0x81..=0x83);
        if done {
            println!("Sleep measurement finished {}", previous != 0x81);
            println!(
                "Last sleep probe {} us, wake readback {}",
                value & 0xffffff,
                previous == 0x82
            );
            sleep_marker(Some(0));
        } else {
            println!("Sleep probe armed, reset after 10 s to read result");
        }
        Self {
            count: if done { 16 } else { 0 },
            total: 0,
        }
    }

    pub fn active(&self) -> bool {
        self.count < 16
    }

    pub fn record(&mut self, elapsed: u64) {
        if self.active() {
            self.total += elapsed.min(100_000) as u32;
            self.count += 1;
            sleep_marker(Some(0x8100_0000 | self.total));
        }
    }

    pub fn report(&self, matched: bool) {
        if self.total > 0 {
            let status = if matched && self.count == 16 {
                0x8200_0000
            } else {
                0x8300_0000
            };
            sleep_marker(Some(status | self.total));
        }
    }
}
