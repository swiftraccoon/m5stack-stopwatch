#![no_std]
#![no_main]

//! Familiar for the M5Stack StopWatch. The HAL owns reset and memory setup.

#[cfg(not(familiar_production))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(familiar_production)]
mod production;

use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, Pull};
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::main;
use esp_hal::rng::Rng;
use esp_hal::time::{Instant, Rate};
#[cfg(feature = "console")]
pub(crate) use esp_println::println;

// Keep format checking without touching the disabled USB controller.
#[cfg(not(feature = "console"))]
macro_rules! silent_println {
    ($($arg:tt)*) => {{ let _ = core::format_args!($($arg)*); }};
}
#[cfg(not(feature = "console"))]
pub(crate) use silent_println as println;
#[cfg(feature = "nearby")]
mod memory;
#[cfg(not(feature = "nearby"))]
use familiar_app::Screen;
use familiar_drivers::acceleration::BusSpeed;
use familiar_drivers::touch::{Cst820, TouchEvent};
#[cfg(feature = "nearby")]
use memory::Screen;
#[cfg(not(feature = "nearby"))]
use static_cell::ConstStaticCell;

mod audio_bringup;
#[cfg(feature = "bluetooth")]
mod bluetooth;
mod bringup;
#[cfg(feature = "clock-sync")]
mod clock;
mod display_bringup;
#[cfg(not(feature = "diagnostics"))]
mod feedback;
mod imu_bringup;
#[cfg(feature = "lan")]
mod lan;
#[cfg(feature = "nearby")]
mod nearby;
mod pacing;
mod recovery;
#[cfg(all(
    any(
        feature = "star-test",
        feature = "trail-test",
        feature = "friends-test"
    ),
    not(feature = "motion-test")
))]
mod replay;
mod rest;
#[cfg(feature = "rest-test")]
mod rest_test;
mod storage;
#[cfg(feature = "voice-test")]
mod voice_test;

const ACTIVE_BRIGHTNESS: u8 = 144;

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let mut p = esp_hal::init(config);
    let mut supervisor = recovery::Supervisor::start(p.RTC_TIMER);
    println!("Familiar | StopWatch");
    let mut bus = I2c::new(
        p.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(100)),
    )
    .expect("valid StopWatch bus frequency")
    .with_sda(p.GPIO47)
    .with_scl(p.GPIO48);
    #[cfg(familiar_production)]
    if !production::provisioned() {
        supervisor.pause(None, &mut bus, p.GPIO1, p.TIMG1);
    }
    let delay = Delay::new();
    {
        let _cs = Output::new(p.GPIO39.reborrow(), Level::High, Default::default());
        if supervisor.failures().skip_panel() {
            supervisor.pause(None, &mut bus, p.GPIO1, p.TIMG1);
        }
        while let Err(error) = bringup::power_up(&mut bus) {
            if supervisor.failures().recovery() {
                supervisor.pause(None, &mut bus, p.GPIO1, p.TIMG1);
            }
            println!("Power-up failed, retrying: {error:?}");
            delay.delay_millis(1000);
        }
    }
    #[cfg(feature = "watchdog-test")]
    supervisor.exercise();
    let te = Input::new(p.GPIO38, InputConfig::default().with_pull(Pull::Up));
    let mut panel = display_bringup::bring_up(
        p.SPI2,
        p.GPIO40,
        p.GPIO39,
        (p.GPIO41, p.GPIO42, p.GPIO46, p.GPIO45),
        p.DMA_CH1,
    )
    .expect("valid SPI2 configuration");
    if supervisor.failures().recovery() {
        supervisor.pause(Some(panel), &mut bus, p.GPIO1, p.TIMG1);
    }
    let touch_irq = Input::new(p.GPIO13, InputConfig::default().with_pull(Pull::Up));
    rest::listen(p.IO_MUX, touch_irq);
    #[cfg(feature = "clock-sync")]
    clock::sync(&mut bus);
    let mut retry = false;
    let period = loop {
        if retry && let Err(error) = bringup::power_up(&mut bus) {
            println!("Panel reset failed: {error:?}");
            delay.delay_millis(1000);
            continue;
        }
        bringup::report(&mut bus);
        match panel.initialize(ACTIVE_BRIGHTNESS) {
            Ok(()) => {
                if let Some(period) = panel.verify_scanout(&te, ACTIVE_BRIGHTNESS) {
                    break Some(period);
                }
                // A missing TE signal alone shouldn't prevent a working
                // display from showing the pet. Try one hardware reset.
                println!("CO5300 scanout not confirmed");
                if retry {
                    break None;
                }
            }
            Err(error) => {
                println!("Panel setup failed: {error:?}");
                delay.delay_millis(1000);
            }
        }
        retry = true;
    };

    #[cfg(feature = "palette-test")]
    println!("CO5300 palette sweep {:?}", panel.sweep_palette());

    #[cfg(feature = "diagnostics")]
    {
        println!("CO5300 test pattern {:?}", panel.draw_test_pattern());
        println!("BMI270 diagnostic {:?}", imu_bringup::bring_up(&mut bus));
        println!("Motor diagnostic {:?}", bringup::test_motor(&mut bus));
        if let Err(e) = audio_bringup::bring_up(
            &mut bus, p.I2S0, p.DMA_CH0, p.GPIO18, p.GPIO17, p.GPIO15, p.GPIO21,
        ) {
            println!("Audio diagnostic failed: {e}");
        }
        delay.delay_millis(1500);
    }

    #[cfg(not(feature = "nearby"))]
    let screen = {
        static SCREEN: ConstStaticCell<Screen> = ConstStaticCell::new(Screen::BLANK);
        SCREEN.take()
    };
    #[cfg(feature = "nearby")]
    let screen = memory::screen(p.PSRAM);
    // Keep scripted care, captures and diagnostics isolated from the real pet.
    let testing = cfg!(any(
        feature = "watchdog-test",
        feature = "motion-test",
        feature = "star-test",
        feature = "trail-test",
        feature = "friends-test",
        feature = "panel-capture",
        feature = "palette-test",
        feature = "rest-test",
        feature = "voice-test",
        feature = "clock-sync",
        feature = "diagnostics"
    ));
    let seed = if testing { 7 } else { Rng::new().random() };
    let mut flash = esp_storage::FlashStorage::new(p.FLASH);
    #[cfg(familiar_production)]
    let enrollment = nearby::enrollment::Enrollment::load(&mut flash, p.HMAC);
    let mut region = if testing {
        println!("Test session, pet saves disabled");
        None
    } else {
        storage::pet_region(&mut flash)
            .map_err(|error| println!("Pet partition unavailable: {error:?}"))
            .ok()
    };
    let (mut session, mut saves) = storage::start(region.as_mut(), seed);
    screen.set_save_warning(!testing && saves.is_none());
    // Touch and motion use fast mode. Board controls and clock readings
    // briefly restore the 100 kHz boot speed.
    let speed = match bus.apply_config(&I2cConfig::default().with_frequency(Rate::from_khz(400))) {
        Ok(()) => BusSpeed::Fast,
        Err(error) => {
            println!("Fast sensor bus unavailable: {error:?}");
            BusSpeed::Standard
        }
    };
    let mut accelerometer = imu_bringup::MotionSensor::new(speed);
    let mut acceleration = None;
    let key_a = Input::new(p.GPIO2, InputConfig::default());
    let key_b = Input::new(p.GPIO1, InputConfig::default());
    let clock = Instant::now();
    let mut scans = pacing::ScanClock::new(te, period);
    let mut sample_us = 0u64;
    let mut skipped = 0;
    let mut level = ACTIVE_BRIGHTNESS;
    let mut dark = false;
    rest::init(p.TIMG1);
    let mut sleep = esp_hal::rtc_cntl::sleep::LowPower::new(p.LPWR);
    let mut battery_only = false;
    let mut allow_sleep = !testing;
    #[cfg(feature = "sleep-test")]
    let mut sleep_probe = rest_test::SleepProbe::new();
    let mut turn = familiar_drivers::turn::TurnAssist::default();
    #[cfg(feature = "nearby")]
    let mut nearby = {
        #[cfg(feature = "rest-test")]
        if rest_test::PHONE {
            session.enable_links(false, true);
        }
        if !testing {
            #[cfg(familiar_production)]
            if enrollment.is_some() {
                session.enable_certified_visits();
            } else {
                session.enable_phone_only();
            }
            #[cfg(not(familiar_production))]
            session.enable_links(cfg!(feature = "bluetooth"), cfg!(feature = "lan"));
        }
        nearby::Nearby::new(
            p.WIFI,
            p.TIMG0,
            p.FROM_CPU_INTR0,
            #[cfg(familiar_production)]
            enrollment,
            #[cfg(feature = "bluetooth")]
            p.BT,
        )
    };
    let mut next_observation = 0;
    #[cfg(feature = "rest-test")]
    let observe = rest_test::ENABLED;
    #[cfg(not(feature = "rest-test"))]
    let observe = !testing;
    #[cfg(not(feature = "diagnostics"))]
    let mut feedback = feedback::Feedback::new(
        p.I2S0,
        p.DMA_CH0,
        p.GPIO18,
        p.GPIO17,
        p.GPIO15,
        (p.GPIO21, p.GPIO16),
        speed,
    );
    let mut contact = None;
    let mut next_touch = 0;
    let mut failures = 0u8;
    let mut frames = 0u64;
    #[cfg(feature = "rest-test")]
    let mut rest_replay = rest_test::Replay::default();
    #[cfg(feature = "voice-test")]
    let mut voice = voice_test::Replay::default();
    let mut next_log = 0;
    #[cfg(feature = "motion-test")]
    let mut replaying = true;
    #[cfg(all(
        any(
            feature = "star-test",
            feature = "trail-test",
            feature = "friends-test"
        ),
        not(feature = "motion-test")
    ))]
    let mut replay = replay::Replay::default();
    #[cfg(all(feature = "motion-test", feature = "panel-capture"))]
    let mut inspect_at = None;
    loop {
        // Use the previous scan timestamp, independent of how long its
        // transfers took. Time spent in the renderer never accumulates drift.
        let now = sample_us / 1000;
        if rest::touch_pending() || now >= next_touch || contact.is_some() {
            next_touch = now + if dark { 120 } else { 48 };
            let mut touch = Cst820::new(&mut bus);
            match touch.read_touch() {
                Ok(report) => {
                    if failures >= 3 {
                        println!("Touch recovered");
                        if let Err(e) = touch.disable_auto_sleep() {
                            println!("Touch standby configuration failed: {e:?}");
                        }
                    }
                    failures = 0;
                    // M5GFX's 0x15 touch profile reports 0..=233 on both axes.
                    contact = report
                        .filter(|t| {
                            matches!(t.event, TouchEvent::Down | TouchEvent::Contact)
                                && t.x <= 233
                                && t.y <= 233
                        })
                        .map(|t| (t.x.min(232), t.y.min(232)));
                }
                Err(e) => {
                    // A transient NACK is not a finger lift. If the controller
                    // disappears, cancel the gesture so keys remain usable.
                    failures = failures.saturating_add(1);
                    if failures == 3 {
                        println!("Touch unavailable: {e:?}");
                        contact = None;
                        session.cancel_touch();
                    }
                    if failures >= 3 {
                        next_touch = now + 40;
                    }
                }
            }
        }
        let (a, b) = (key_a.is_low(), key_b.is_low());
        #[cfg(all(
            any(
                feature = "star-test",
                feature = "trail-test",
                feature = "friends-test"
            ),
            not(feature = "motion-test")
        ))]
        let (a, b, contact) = replay.inputs(&session, now, (a, b, contact));
        #[cfg(feature = "motion-test")]
        let (a, b, contact) = match now {
            3000..3150 => {
                // Swipe up for a jump. A short B press opens Starcatch.
                let rise = now.saturating_sub(3025).min(100) as u16 * 65 / 100;
                (false, false, Some((116, 145 - rise)))
            }
            4500..5500 => (
                false,
                false,
                Some((46 + (now - 4500) as u16 * 14 / 100, 116)),
            ),
            6800..6950 => (true, false, None),
            8200..9000 => (true, false, None),
            10000..10800 | 12500..13300 => (false, true, None),
            _ => (a, b, contact),
        };
        #[cfg(all(feature = "motion-test", feature = "panel-capture"))]
        let contact = match inspect_at {
            Some(at) if now >= at && now < at + 150 => Some((121, 205)),
            _ => contact,
        };
        // A short self-test traverses the same power path with an isolated pet.
        #[cfg(feature = "rest-test")]
        let replay_ms = rest_replay.elapsed(now);
        #[cfg(feature = "rest-test")]
        let contact = rest_test::Replay::contact(replay_ms, contact);
        #[cfg(feature = "voice-test")]
        let (a, b, contact) = voice.inputs(now, (a, b, contact));
        #[cfg(not(feature = "diagnostics"))]
        let before = (session.pet().progress.stars, session.pet().asleep, dark);
        #[cfg(feature = "voice-test")]
        let update = Instant::now();
        let action = session.update(now, a, b, contact);
        #[cfg(feature = "voice-test")]
        voice.updated(&session, now, update.elapsed().as_micros());
        #[cfg(feature = "nearby")]
        nearby.update(now, &mut session);
        // The motion test still runs the real sensor and measures its bus
        // cost. Only the gesture input is replaced for a repeatable wave.
        #[cfg(feature = "motion-test")]
        let movement = match now {
            0..2000 => Some([0, 0, 1000]),
            2000..2150 | 14_220..14_320 => Some([500, 0, 865]),
            2150..14_220 => Some([800, 0, 600]),
            14_320..15_000 => Some([0, 0, 1000]),
            _ => acceleration,
        };
        #[cfg(not(feature = "motion-test"))]
        let movement = acceleration;
        #[cfg(feature = "voice-test")]
        let movement = movement.filter(|_| !voice_test::ENABLED);
        let pickup = !(testing && session.playing())
            && movement.is_some_and(|mg| session.sample_acceleration(mg));
        if pickup {
            println!(
                "Pickup at {now} ms, asleep {}, bond {}",
                session.pet().asleep,
                session.pet().bond
            );
        }
        if let Some(action) = action {
            println!(
                "Care {action:?}, bond {}, mood {:?}",
                session.pet().bond,
                session.pet().mood
            );
        }
        #[cfg(not(feature = "diagnostics"))]
        let busy = feedback.service(&mut bus, &mut session, action, pickup, before);
        #[cfg(feature = "diagnostics")]
        let busy = false;
        let waking = dark && session.display().0 != familiar_app::Display::Off;
        if observe && (waking || now >= next_observation && !busy && !session.playing()) {
            battery_only = rest::observe(&mut bus, speed, &mut session);
            next_observation = now + 30_000;
        }
        let (display, brightness) = session.display();
        let off = display == familiar_app::Display::Off;
        if off {
            if !dark && panel.display_on(false).is_ok() {
                dark = true;
                session.screen_off(true);
                rest::screen_off();
                println!("Screen off at {now} ms");
            }
            if dark {
                if let Some(saves) = &mut saves {
                    storage::checkpoint(saves, &session, screen);
                }
                // Keep retrying gyro shutdown even when rendering has stopped.
                if let Err(error) = turn.poll(&mut bus, now, false, 0, speed) {
                    println!("Gyro shutdown unavailable: {error:?}");
                }
                // The scheduler owns timer deadlines after the first radio use.
                #[cfg(feature = "nearby")]
                let allow_timer_sleep = !nearby.scheduler_started();
                #[cfg(not(feature = "nearby"))]
                let allow_timer_sleep = true;
                let use_sleep = battery_only
                    && allow_sleep
                    && allow_timer_sleep
                    && !busy
                    && session.extended_rest();
                #[cfg(feature = "sleep-test")]
                let use_sleep = use_sleep || sleep_probe.active();
                if use_sleep {
                    let elapsed = rest::nap(&mut sleep);
                    #[cfg(feature = "sleep-test")]
                    sleep_probe.record(elapsed);
                    // Fall back to the interrupt timer after a rejected wake.
                    if !(30_000..=60_000).contains(&elapsed) {
                        allow_sleep = false;
                    }
                } else {
                    rest::wait();
                }
                sample_us = clock.elapsed().as_micros();
                acceleration = accelerometer.sample(&mut bus, sample_us / 1000, 10_000);
                supervisor.progress(now);
                continue;
            }
        }
        if dark {
            if let Err(e) = panel.display_on(true) {
                println!("Display wake failed: {e:?}");
                delay.delay_millis(50);
                sample_us = clock.elapsed().as_micros();
                continue;
            }
            dark = false;
            rest::stop();
            session.screen_off(false);
            screen.invalidate();
            scans.reacquire();
            next_touch = 0;
            println!("Screen on at {now} ms");
        }
        if level != brightness {
            match panel.set_brightness(brightness) {
                Ok(()) => {
                    level = brightness;
                    println!("Brightness {level} at frame {frames}, {now} ms uptime");
                    next_log = now + 5_000;
                }
                Err(e) => println!("Brightness failed: {e:?}"),
            }
        }
        let skip = skipped + 1 < session.scans_per_frame();
        if skip {
            // No draw separates sensor transactions on a skipped scan.
            // Read acceleration before any gyro write, then wait for TE.
            acceleration = accelerometer.sample_between_frames(&mut bus, clock, &scans);
        }
        // A busy render can leave room for only one IMU transaction. Poll
        // a due gyro sample before drawing. The accelerometer uses spare
        // time after drawing, well past the BMI270 register write gap.
        #[cfg(not(feature = "rest-test"))]
        let assist = !testing && session.wants_turn_assist();
        #[cfg(feature = "rest-test")]
        let assist = rest_test::Replay::request_turn(replay_ms) && accelerometer.samples > 0;
        match turn.poll(&mut bus, now, assist, scans.remaining_us(clock), speed) {
            Ok(Some(rate)) => {
                #[cfg(feature = "rest-test")]
                rest_replay.sampled();
                session.turn(rate);
            }
            Err(error) => println!("Turn assist unavailable: {error:?}"),
            Ok(None) => {}
        }
        if skip {
            skipped += 1;
            rest::between_scans(&scans, clock);
            sample_us = scans.wait(clock);
            continue;
        }
        skipped = 0;

        let start = Instant::now();
        let windows = screen.render(&session);
        let render_us = start.elapsed().as_micros();
        acceleration = accelerometer.sample_between_frames(&mut bus, clock, &scans);
        #[cfg(feature = "rest-test")]
        if rest_replay.finish(replay_ms, &mut bus) {
            #[cfg(feature = "nearby")]
            nearby.probe(now, session.pet());
            scans.reacquire();
        }
        let presented_us = if frames == 0 { 0 } else { scans.wait(clock) };
        let transfer = Instant::now();
        let pixels = match panel.draw(windows, screen) {
            Ok(pixels) => pixels,
            Err(error) => {
                println!("Display transfer failed: {error:?}");
                screen.invalidate();
                delay.delay_millis(50);
                sample_us = clock.elapsed().as_micros();
                continue;
            }
        };
        if pixels == 0 && frames == 0 {
            delay.delay_millis(100);
            continue;
        }
        let transfer_us = transfer.elapsed().as_micros();
        #[cfg(feature = "voice-test")]
        if voice.presented(now, presented_us, render_us, transfer_us, pixels, busy) {
            println!("Voice readback after cuddle");
            println!("Voice readback {:?}", panel.check_frame(screen));
            scans.reacquire();
            voice.recall_after(clock.elapsed().as_millis());
        }
        #[cfg(feature = "rest-test")]
        if rest_replay.check_wake(replay_ms) {
            let check = panel.check_frame(screen);
            #[cfg(feature = "sleep-test")]
            sleep_probe.report(check.is_ok());
            println!("Wake readback {check:?}");
            scans.reacquire();
        } else if rest_replay.check_phone(replay_ms) {
            let hosting = session.link() == Some(familiar_app::Link::Phone);
            println!(
                "Phone screen hosting {hosting}, readback {:?}",
                panel.check_frame(screen)
            );
            scans.reacquire();
        }
        #[cfg(all(
            any(
                feature = "star-test",
                feature = "trail-test",
                feature = "friends-test"
            ),
            not(feature = "motion-test")
        ))]
        replay.presented(
            &session,
            replay::Frame {
                now,
                presented_us,
                render_us,
                work_us: render_us + transfer_us,
                pixels,
                misses: scans.misses,
            },
            |view| {
                println!("{} readback {view}", replay::NAME);
                if let Err(e) = panel.check_frame(screen) {
                    println!("CO5300 {view} readback failed: {e:?}");
                }
                scans.reacquire();
                clock.elapsed().as_millis()
            },
        );
        #[cfg(feature = "motion-test")]
        if now < 15_000 {
            println!(
                "MOTION {} {} {} {} {}",
                now,
                presented_us,
                render_us,
                render_us + transfer_us,
                pixels
            );
        }
        if now >= next_log {
            println!(
                "Frame {frames}: {render_us} us render, {transfer_us} us transfer, {pixels} pixels, {now} ms uptime, {} sync misses, {} acceleration samples",
                scans.misses, accelerometer.samples
            );
            next_log = now + if frames == 0 { 5_000 } else { 60_000 };
        }
        #[cfg(feature = "motion-test")]
        if replaying && now >= 15_000 {
            replaying = false;
            println!(
                "Motion test complete: {frames} frames, {} sync misses",
                scans.misses
            );
            if let Err(e) = panel.check_frame(screen) {
                println!("CO5300 animation readback failed: {e:?}");
            }
            scans.reacquire();
            #[cfg(feature = "panel-capture")]
            {
                // Let the scan clock recover from the blocking serial dump
                // before starting the next gesture.
                inspect_at = Some(clock.elapsed().as_millis() + 250);
            }
        }
        #[cfg(all(feature = "motion-test", feature = "panel-capture"))]
        if inspect_at.is_some() && session.showing_details() {
            inspect_at = None;
            println!("Inspecting pet details, bond {}", session.pet().bond);
            if let Err(e) = panel.check_frame(screen) {
                println!("CO5300 details readback failed: {e:?}");
            }
            scans.reacquire();
        }
        if frames == 0
            && let Err(e) = panel.check_frame(screen)
        {
            println!("CO5300 readback failed: {e:?}");
        }
        if let Some(saves) = &mut saves {
            storage::checkpoint(saves, &session, screen);
        }
        sample_us = if frames == 0 {
            scans.wait(clock)
        } else {
            presented_us
        };
        frames += 1;
        supervisor.progress(now);
    }
}
