//! Run one game script when the motion test is off.

use crate::println;

#[cfg(feature = "star-test")]
#[path = "star_test.rs"]
mod script;
#[cfg(all(feature = "trail-test", not(feature = "star-test")))]
#[path = "trail_test.rs"]
mod script;
#[cfg(all(
    feature = "friends-test",
    not(any(feature = "star-test", feature = "trail-test"))
))]
#[path = "friends_test.rs"]
mod script;

pub use script::{NAME, Replay};

pub type Inputs = (bool, bool, Option<(u16, u16)>);

pub struct Frame {
    pub now: u64,
    pub presented_us: u64,
    pub render_us: u64,
    pub work_us: u64,
    pub pixels: u32,
    pub misses: u32,
}

#[derive(Default)]
struct Timings {
    frames: u32,
    initial_misses: u32,
    previous_us: Option<u64>,
    max_gap_us: u64,
}

impl Timings {
    fn record(&mut self, label: &str, frame: &Frame) {
        if self.frames == 0 {
            self.initial_misses = frame.misses;
        }
        self.frames += 1;
        if let Some(last) = self.previous_us.replace(frame.presented_us) {
            self.max_gap_us = self.max_gap_us.max(frame.presented_us - last);
        }
        println!(
            "{label} {} {} {} {} {}",
            frame.now, frame.presented_us, frame.render_us, frame.work_us, frame.pixels
        );
    }

    /// Ignore the intentional pause for a blocking panel dump.
    fn pause(&mut self) {
        self.previous_us = None;
    }
}
