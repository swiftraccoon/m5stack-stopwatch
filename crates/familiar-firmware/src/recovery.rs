//! The RTC watchdog is independent of the game clock and radio scheduler.
//! Only completed work in main can refresh it. A panic may happen on any task.

use crate::println;
use embedded_hal::i2c::I2c;
use esp_hal::{
    gpio::{Input, InputConfig},
    peripherals::{GPIO1, RTC_TIMER, TIMG1},
    rtc_cntl::{Rtc, Rwdt, RwdtStage, SocResetReason},
    system,
    time::{Duration, Instant},
};
use familiar_drivers::ioe;
use familiar_power::recovery::Failures;
use portable_atomic::{AtomicU32, Ordering::Relaxed};

use crate::{display_bringup::Panel, rest};

#[esp_hal::ram(unstable(rtc_fast, persistent))]
static HISTORY: AtomicU32 = AtomicU32::new(0);
#[esp_hal::ram(unstable(rtc_fast, persistent))]
static PANIC: AtomicU32 = AtomicU32::new(0);

const PANICKED: u32 = 0x5041_4e49;

// Match every ESP32-S3 reason explicitly. A timer-group or super watchdog
// can reset the board before the RTC watchdog expires.
const fn failed_start(reason: Option<SocResetReason>, panicked: bool) -> bool {
    use SocResetReason::*;
    match reason {
        Some(CoreSw | CpuSw) => panicked,
        Some(
            CoreMwdt0 | CoreMwdt1 | CpuMwdt0 | CpuMwdt1 | CoreRtcWdt | CpuRtcWdt | SysRtcWdt
            | SysSuperWdt,
        ) => true,
        Some(
            ChipPowerOn | CoreDeepSleep | SysBrownOut | SysClkGlitch | CoreEfuseCrc | CoreUsbUart
            | CoreUsbJtag | CorePwrGlitch,
        )
        | None => false,
    }
}

// Exercise the target HAL's actual reset reasons at compile time.
const _: () = {
    use SocResetReason::*;
    assert!(failed_start(Some(CoreMwdt0), false));
    assert!(failed_start(Some(CoreMwdt1), false));
    assert!(failed_start(Some(CpuMwdt0), false));
    assert!(failed_start(Some(CpuMwdt1), false));
    assert!(failed_start(Some(SysSuperWdt), false));
    assert!(failed_start(Some(CoreSw), true));
    assert!(!failed_start(Some(CoreSw), false));
    assert!(!failed_start(Some(ChipPowerOn), true));
};

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // Leave the watchdog running in case the console or reset path stalls.
    PANIC.store(PANICKED, Relaxed);
    println!("PANIC: {info}");
    system::software_reset()
}

pub struct Supervisor {
    timer: Rwdt,
    failures: Failures,
    fed: Instant,
}

impl Supervisor {
    pub fn start(rtc: RTC_TIMER<'static>) -> Self {
        let mut timer = Rtc::new(rtc).rwdt;
        timer.set_timeout(RwdtStage::Stage0, Duration::from_secs(8));
        timer.enable();
        let reason = system::reset_reason();
        let panic = PANIC.swap(0, Relaxed) == PANICKED;
        let fault = failed_start(reason, panic);
        let failures = Failures::after_reset(HISTORY.load(Relaxed), fault);
        HISTORY.store(failures.retained(), Relaxed);
        println!(
            "RTC watchdog armed, reset {reason:?}, faults {}",
            failures.count()
        );
        Self {
            timer,
            failures,
            fed: Instant::now(),
        }
    }

    pub fn failures(&self) -> Failures {
        self.failures
    }

    pub fn progress(&mut self, elapsed_ms: u64) {
        if self.fed.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.timer.feed();
        self.fed = Instant::now();
        if self.failures.needs_clear(elapsed_ms) {
            self.failures = Failures::after_reset(0, false);
            HISTORY.store(0, Relaxed);
        }
    }

    /// The isolated test must be selected on its own. Never interrupt a
    /// scripted run, enter a radio session, or open the user's save.
    #[cfg(feature = "watchdog-test")]
    pub fn exercise(&self) {
        if cfg!(any(
            feature = "motion-test",
            feature = "diagnostics",
            feature = "voice-test",
            feature = "rest-test",
            feature = "clock-sync",
            feature = "star-test",
            feature = "trail-test",
            feature = "friends-test",
            feature = "panel-capture",
            feature = "palette-test"
        )) || self.failures.recovery()
        {
            return;
        }
        if self.failures.count() == 1 {
            panic!("watchdog test");
        }
        println!("Watchdog test waiting for hardware reset");
        esp_hal::delay::Delay::new().delay_millis(12_000);
        panic!("watchdog did not reset within 12 seconds");
    }

    /// Keep the pet, PSRAM and radio untouched. Requiring a fresh
    /// button edge keeps a stuck key from re-entering a boot loop.
    pub fn pause(
        mut self,
        mut panel: Option<Panel>,
        bus: &mut impl I2c,
        blue: GPIO1<'static>,
        group: TIMG1<'static>,
    ) -> ! {
        println!("Recovery paused. Press blue to retry.");
        if let Some(p) = &mut panel
            && let Err(error) = p.initialize(64).and_then(|()| p.recovery_message())
        {
            println!("Recovery prompt unavailable: {error:?}");
            panel = None;
        }
        let mut outputs = ioe::M5Ioe::new(bus, ioe::ADDRESS);
        let key = Input::new(blue, InputConfig::default());
        rest::init(group);
        rest::screen_off();
        let start = Instant::now();
        let mut released = false;
        let mut next_check = 0;
        let mut retrying = false;
        loop {
            let now = start.elapsed().as_millis();
            if now >= 15_000
                && let Some(mut p) = panel.take()
            {
                if let Err(error) = p.display_on(false) {
                    println!("Recovery blanking failed: {error:?}");
                }
                next_check = now; // Drop the rail even if blanking failed.
            }
            if now >= next_check {
                match outputs.quiet_stopwatch(panel.is_some()) {
                    Ok(()) => {
                        if retrying {
                            println!("Recovery outputs verified");
                        }
                        retrying = false;
                        next_check = now + 1000;
                    }
                    Err(error) => {
                        if !retrying {
                            println!("Retrying recovery shutdown: {error:?}");
                        }
                        retrying = true;
                        next_check = now + 250;
                    }
                }
            }
            // A disconnected bus needs continued retries. A stalled
            // transaction still prevents the next watchdog refresh.
            self.progress(now);
            rest::wait();
            if key.is_high() {
                released = true;
            } else if released {
                HISTORY.store(0, Relaxed);
                system::software_reset();
            }
        }
    }
}
