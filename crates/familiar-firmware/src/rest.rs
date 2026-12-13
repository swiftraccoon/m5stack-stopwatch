//! Power down the display between visits. A short timer retains pickup sampling
//! and is also a fallback when a touch controller doesn't assert its IRQ.
use core::sync::atomic::{AtomicBool, Ordering};
use esp_hal::Blocking;
use esp_hal::i2c::master::I2c;
use esp_hal::peripherals::TIMG1;
use esp_hal::time::{Duration, Instant};
use esp_hal::timer::{PeriodicTimer, timg::TimerGroup};
use esp_sync::NonReentrantMutex;
use familiar_app::{Session, Supply};
use familiar_drivers::{acceleration::BusSpeed, pmic::M5Pmic, rtc::Rx8130};

pub fn observe(bus: &mut I2c<'_, Blocking>, speed: BusSpeed, session: &mut Session) -> bool {
    let (power, time) = crate::bringup::with_standard_bus(bus, speed, |bus| {
        let mut power = M5Pmic::new(&mut *bus);
        let supply = power.read_power_source().ok().map(|source| {
            let mv = if source.battery {
                power.read_battery_mv().ok()
            } else {
                None
            };
            let external = source.vin || source.vin_out;
            let charging = if source.battery && external {
                power.read_charging().ok()
            } else {
                None
            };
            Supply::new(external, mv).with_charging(charging)
        });
        (supply, Rx8130::new(bus).read_time().ok())
    })
    .unwrap_or_default();
    #[cfg(feature = "rest-test")]
    crate::println!("Power reading {power:?}");
    session.observe_watch(
        power,
        time.map(|t| u16::from(t.hour) * 60 + u16::from(t.minute)),
    );
    session.set_calendar(time.map(|t| (t.year, t.month, t.day)));
    power.is_some_and(|s| !s.external && s.battery_mv.is_some())
}

// Keep the USB console and system time running during screen-off. The
// periodic interrupt bounds the wait even if another interrupt arrives
// between checking the time and executing WAITI.
static TIMER: NonReentrantMutex<Option<PeriodicTimer<'static, Blocking>>> =
    NonReentrantMutex::new(None);

#[esp_hal::handler]
fn tick() {
    TIMER.with(|timer| {
        if let Some(timer) = timer {
            timer.clear_interrupt();
        }
    });
}

pub fn init(group: TIMG1<'static>) {
    let mut timer = PeriodicTimer::new(TimerGroup::new(group).timer0);
    timer.set_interrupt_handler(tick);
    timer.listen();
    TIMER.with(|slot| *slot = Some(timer));
}

/// Save the spin at the start of a skipped scan. A periodic source also
/// wakes us after a missed interrupt. Leave room for timer cleanup and TE.
pub fn between_scans(scans: &crate::pacing::ScanClock, clock: Instant) {
    if scans.remaining_us(clock) > 2_250 {
        start(Duration::from_millis(1));
        while scans.remaining_us(clock) > 2_250 {
            esp_hal::interrupt::wait_for_interrupt();
        }
        stop();
    }
}

pub fn screen_off() {
    start(Duration::from_millis(40));
}

fn start(interval: Duration) {
    TIMER.with(|slot| {
        slot.as_mut()
            .unwrap()
            .start(interval)
            .expect("valid idle timer")
    });
}

pub fn stop() {
    TIMER.with(|slot| {
        let timer = slot.as_mut().unwrap();
        let _ = timer.cancel();
        timer.clear_interrupt();
    });
}

pub fn wait() {
    let deadline = Instant::now() + Duration::from_millis(25);
    while Instant::now() < deadline && !PENDING.load(Ordering::Relaxed) {
        esp_hal::interrupt::wait_for_interrupt();
    }
}

// Latch short pulses even when a panel transfer occupies the whole scan.
// The ISR never touches I²C. Service and acknowledge the contact in main.
static TOUCH: NonReentrantMutex<Option<esp_hal::gpio::Input<'static>>> =
    NonReentrantMutex::new(None);
static PENDING: AtomicBool = AtomicBool::new(false);

#[esp_hal::handler]
fn touched() {
    TOUCH.with(|pin| {
        if let Some(pin) = pin
            && pin.is_interrupt_set()
        {
            pin.clear_interrupt();
            PENDING.store(true, Ordering::Relaxed);
        }
    });
}

pub fn listen(mux: esp_hal::peripherals::IO_MUX<'static>, mut pin: esp_hal::gpio::Input<'static>) {
    let mut io = esp_hal::gpio::Io::new(mux);
    io.set_interrupt_handler(touched);
    TOUCH.with(|slot| {
        pin.listen(esp_hal::gpio::Event::FallingEdge);
        *slot = Some(pin);
    });
}

pub fn touch_pending() -> bool {
    PENDING.swap(false, Ordering::Relaxed)
}

/// Sleep for one pickup sample. Restore the interrupt timer on return.
pub fn nap(sleep: &mut esp_hal::rtc_cntl::sleep::LowPower<'_>) -> u64 {
    stop();
    let start = Instant::now();
    sleep.set_wakeup_deadline(start + Duration::from_millis(40));
    sleep.sleep_light(esp_hal::rtc_cntl::sleep::RtcSleepConfig::default());
    sleep.clear_wakeup_deadline();
    screen_off();
    start.elapsed().as_micros()
}
