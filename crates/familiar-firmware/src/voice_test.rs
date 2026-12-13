//! Exercise speech through the same menus as the player. Leave a pause for
//! the first readback, which can include a full serial dump of panel memory.

use crate::println;
use familiar_app::Session;

pub const ENABLED: bool = !cfg!(any(
    feature = "motion-test",
    feature = "star-test",
    feature = "trail-test",
    feature = "friends-test",
    feature = "rest-test",
    feature = "diagnostics",
));

type Inputs = (bool, bool, Option<(u16, u16)>);

#[derive(Default)]
enum Step {
    #[default]
    Cuddle,
    Recall,
    Finished,
}

#[derive(Default)]
pub struct Replay {
    step: Step,
    start: Option<u64>,
    last_id: Option<u64>,
    first_frame: bool,
    previous_us: Option<u64>,
    max_gap_us: u64,
    frames: u32,
}

impl Replay {
    pub fn inputs(&mut self, now: u64, live: Inputs) -> Inputs {
        if !ENABLED {
            return live;
        }
        if now == 0 {
            return (false, false, None);
        }
        // Start after the boot readback. Ignore live gestures so the replay
        // cannot accidentally enter a microphone or wireless activity.
        let elapsed = now.saturating_sub(*self.start.get_or_insert(now));
        let contact = match self.step {
            Step::Cuddle => match elapsed {
                600..740 => Some((116, 205)),   // Details
                990..1130 => Some((98, 185)),   // Watch
                1350..1490 => Some((116, 96)),  // Sound
                1750..1890 => Some((154, 180)), // Back
                2200..2340 => Some((116, 116)), // Cuddle
                _ => None,
            },
            Step::Recall => match elapsed {
                800..940 => Some((116, 205)),   // Details
                1200..1340 => Some((155, 185)), // Talk
                1600..1740 => Some((116, 98)),  // Recall
                _ => None,
            },
            Step::Finished => None,
        };
        (false, false, contact)
    }

    pub fn updated(&mut self, session: &Session, now: u64, update_us: u64) {
        if !ENABLED || matches!(self.step, Step::Finished) {
            return;
        }
        if let Some(speech) = session.speech()
            && self.last_id != Some(speech.id)
        {
            self.last_id = Some(speech.id);
            self.first_frame = true;
            println!(
                "Voice {} at {now} ms, update {update_us} us, line {:?}",
                speech.id,
                session.line()
            );
        }
    }

    /// Request the panel readback only once the first transfer has stopped.
    pub fn presented(
        &mut self,
        now: u64,
        presented_us: u64,
        render_us: u64,
        transfer_us: u64,
        pixels: u32,
        busy: bool,
    ) -> bool {
        if !ENABLED || matches!(self.step, Step::Finished) {
            return false;
        }
        if self.first_frame || self.previous_us.is_some() {
            self.first_frame = false;
            if let Some(previous) = self.previous_us.replace(presented_us) {
                self.max_gap_us = self.max_gap_us.max(presented_us.saturating_sub(previous));
            }
            self.frames += 1;
            let work_us = render_us + transfer_us;
            println!("VOICE {now} {presented_us} {render_us} {work_us} {pixels}");
            if busy {
                return false;
            }
            println!(
                "Voice {} frames, max presentation gap {} us",
                self.frames, self.max_gap_us
            );
        } else if self.start.is_some_and(|start| now > start + 6_500) {
            println!("Voice test failed to start speech");
            self.step = Step::Finished;
            return false;
        } else {
            return false;
        }
        if matches!(self.step, Step::Cuddle) {
            return true;
        }
        self.step = Step::Finished;
        println!("Voice test complete");
        false
    }

    pub fn recall_after(&mut self, now: u64) {
        self.step = Step::Recall;
        self.start = Some(now);
        self.frames = 0;
        self.max_gap_us = 0;
        self.previous_us = None;
    }
}
