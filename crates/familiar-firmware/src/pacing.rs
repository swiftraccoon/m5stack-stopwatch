//! Synchronize the start of a group of window writes to panel scanout.

use esp_hal::delay::Delay;
use esp_hal::gpio::Input;
use esp_hal::time::Instant;

/// Poll near the expected rising edge. A disconnected or stuck TE line
/// falls back to elapsed time, without hanging or queuing stale frames.
pub struct ScanClock {
    input: Input<'static>,
    period: Option<u64>,
    deadline: Option<u64>,
    pub misses: u32,
}

impl ScanClock {
    pub fn new(input: Input<'static>, period: Option<u64>) -> Self {
        Self {
            input,
            period,
            deadline: None,
            misses: 0,
        }
    }

    /// Discard the old phase after a controller capture or display wake.
    pub fn reacquire(&mut self) {
        self.deadline = None;
    }

    /// Time available for optional bus work before the next predicted edge.
    /// Skip optional work while acquiring the initial scan phase.
    pub fn remaining_us(&self, clock: Instant) -> u64 {
        self.deadline
            .unwrap_or(0)
            .saturating_sub(clock.elapsed().as_micros())
    }

    /// Return the presentation timestamp in microseconds since session start.
    pub fn wait(&mut self, clock: Instant) -> u64 {
        const MARGIN: u64 = 1000;
        let period = self.period.unwrap_or(16_667);
        let now = clock.elapsed().as_micros();
        let target = self.deadline.unwrap_or(now + period);
        let until = |time: u64| {
            let wait = time.saturating_sub(clock.elapsed().as_micros());
            if wait != 0 {
                Delay::new().delay_micros(wait as u32);
            }
        };
        if self.period.is_some() {
            if self.deadline.is_some() {
                until(target.saturating_sub(MARGIN));
            }
            // A line already high before the expected pulse might be stuck.
            // Accept a late frame immediately if the pulse has already begun.
            if self.deadline.is_none() {
                while self.input.is_high() && clock.elapsed().as_micros() < target {}
            }
            if !self.input.is_high() {
                while clock.elapsed().as_micros() < target + MARGIN {
                    if self.input.is_high() {
                        let edge = clock.elapsed().as_micros();
                        self.deadline = Some(edge + period);
                        return edge;
                    }
                }
            }
            self.misses = self.misses.saturating_add(1);
        }
        until(target);
        let actual = clock.elapsed().as_micros();
        // Preserve the original phase across an overrun shorter than a scan.
        self.deadline = Some(if actual >= target + period {
            actual + period
        } else {
            target + period
        });
        actual
    }
}
