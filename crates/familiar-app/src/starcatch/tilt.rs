//! Steering relative to the angle at which the player holds the watch.

const SETTLE_MS: u32 = 100;
const MAX_GAP_MS: u32 = 200;
const MANUAL_GRACE_MS: u32 = 320;
const ENTER_MG: i16 = 200;
const RETURN_MG: i16 = 95;
const ASSIST_MS: u32 = 1400;

#[derive(Default)]
enum Phase {
    #[default]
    Waiting,
    Settling {
        start: u32,
        anchor: i16,
    },
    Ready {
        neutral: i16,
        previous: Option<i16>,
        steering: bool,
    },
}

#[derive(Default)]
pub(super) struct Tilt {
    phase: Phase,
    resume_at: u32,
    last_ms: u32,
    bank: i32,
    assist_until: u32,
    turn: Option<(u32, i16)>,
}

impl Tilt {
    pub fn pause(&mut self, ms: u32) {
        *self = Self {
            resume_at: ms + MANUAL_GRACE_MS,
            ..Self::default()
        };
    }

    pub fn assist_after_move(&mut self, ms: u32) {
        self.assist_until = ms + ASSIST_MS;
    }

    pub fn assisting(&self, ms: u32) -> bool {
        ms < self.assist_until && self.lean(ms).is_some()
    }

    pub fn turn(&mut self, ms: u32, dps: i16) {
        if self.assisting(ms) {
            self.turn = Some((ms, dps));
        }
    }

    /// Show a little body lean before the larger movement switches lanes.
    pub fn lean(&self, ms: u32) -> Option<i32> {
        (ms - self.last_ms <= MAX_GAP_MS && matches!(self.phase, Phase::Ready { .. }))
            .then_some(self.bank)
    }

    pub fn sample(&mut self, ms: u32, mg: [i16; 3]) -> Option<u8> {
        if ms < self.resume_at || (ms == self.last_ms && !matches!(self.phase, Phase::Waiting)) {
            return None;
        }
        let turn = self.turn.take().filter(|&(at, _)| ms - at <= 40);
        // The StopWatch IMU demo maps the sensor's Y axis to screen X.
        // Exclude knocks and free fall before using gravity as a reference.
        let y = mg[1];
        let gravity_squared: u32 = mg.map(|v| u32::from(v.unsigned_abs()).pow(2)).iter().sum();
        if !(850 * 850..=1150 * 1150).contains(&gravity_squared) {
            // A quick movement can exceed 1 g briefly. Keep the original
            // center through the motion, but require two new valid samples.
            match &mut self.phase {
                Phase::Ready { previous, .. } => *previous = None,
                _ => self.phase = Phase::Waiting,
            }
            return None;
        }
        if ms - self.last_ms > MAX_GAP_MS {
            self.phase = Phase::Waiting;
            self.assist_until = 0;
        }
        self.last_ms = ms;
        match &mut self.phase {
            Phase::Ready {
                neutral,
                previous,
                steering,
            } => {
                let delta = y - *neutral;
                self.bank = (self.bank + i32::from(delta.clamp(-350, 350)) / 18) / 2;

                // Two consecutive samples reject a bump. A smaller return
                // threshold keeps the pet from fluttering between lanes.
                let before = previous.replace(delta)?;
                // For a quick roll about X, the sign of rate × gravity Z
                // predicts the direction of gravity Y. If that agrees with
                // the motion we can start the glide one sample earlier.
                let rolling = turn.is_some_and(|(_, rate)| {
                    mg[2].abs() >= 600
                        && rate.unsigned_abs() >= 100
                        && rate.signum() * mg[2].signum() == delta.signum()
                        && (delta - before) * delta.signum() >= 50
                });
                let lane = if delta >= ENTER_MG && (before >= ENTER_MG || rolling) {
                    2
                } else if delta <= -ENTER_MG && (before <= -ENTER_MG || rolling) {
                    0
                } else if *steering && delta.abs().max(before.abs()) <= RETURN_MG {
                    1
                } else {
                    return None;
                };
                // Resting the watch after a tap keeps the manually chosen
                // lane until the first deliberate tilt.
                *steering = lane != 1;
                Some(lane)
            }
            Phase::Settling { start, anchor } if y.abs_diff(*anchor) <= 55 => {
                if ms - *start >= SETTLE_MS {
                    self.bank = 0;
                    self.phase = Phase::Ready {
                        neutral: (*anchor + y) / 2,
                        previous: None,
                        steering: false,
                    };
                }
                None
            }
            _ => {
                self.phase = Phase::Settling {
                    start: ms,
                    anchor: y,
                };
                None
            }
        }
    }
}
