//! Short, player-started activities. Sensor samples only advance the current
//! activity. The next input update settles care and rewards exactly once.

mod motion;
mod view;

use crate::{Session, play::Wish};
use familiar_core::CareAction;
use motion::{Balance, Rock, Walk};
pub(super) use view::draw;

#[derive(Default)]
pub(super) struct Companion {
    activity: Option<Activity>,
    start_ms: u64,
    pressed: bool,
    blanked: bool,
    nap_wish: bool,
}

enum Activity {
    Walk(Walk),
    Rock(Rock),
    Balance(Balance),
    Result { title: &'static str, stars: u16 },
}

impl Activity {
    fn limit_ms(&self) -> u32 {
        match self {
            Self::Walk(_) => 90_000,
            Self::Rock(_) | Self::Balance(_) => 25_000,
            Self::Result { .. } => 8000,
        }
    }

    fn complete(&self) -> bool {
        match self {
            Self::Walk(walk) => walk.steps == Walk::GOAL,
            Self::Rock(rock) => rock.sways == Rock::GOAL,
            Self::Balance(balance) => balance.target().is_none(),
            Self::Result { .. } => false,
        }
    }
}

impl Session {
    /// Begin a short walk. The first few footfalls establish a rhythm.
    pub fn start_walk(&mut self) {
        self.join(Activity::Walk(Walk::default()));
    }

    /// Start rocking an awake pet to sleep by rolling the watch side to side.
    pub fn start_rock(&mut self) {
        self.join(Activity::Rock(Rock::default()));
    }

    /// Start the balance game. Hold the light over each target in turn.
    pub fn start_balance(&mut self) {
        self.join(Activity::Balance(Balance::default()));
    }

    /// An activity or its result owns the home viewport and input.
    pub fn companion_active(&self) -> bool {
        self.companion.activity.is_some()
    }

    /// Request the gyroscope only while a calibrated balance game has
    /// recent accelerometer samples. Walking and rocking never need it.
    pub fn wants_balance_gyro(&self) -> bool {
        matches!(&self.companion.activity, Some(Activity::Balance(game))
            if game.roll.ready(self.companion_ms()))
    }

    /// Supply a fresh rate about the IMU X axis in degrees per second.
    pub fn balance_turn(&mut self, dps: i16) {
        let ms = self.companion_ms();
        if let Some(Activity::Balance(game)) = &mut self.companion.activity {
            game.turn(ms, dps);
        }
    }

    fn join(&mut self, activity: Activity) {
        if !self.pet.alive
            || self.pet.asleep
            || !self.play.home()
            || self.nest.open
            || self.companion_active()
        {
            return;
        }
        self.touch = None;
        self.reaction = None;
        self.last_activity = self.now_ms;
        self.nest.resting = false;
        self.controls.consume();
        self.companion = Companion {
            nap_wish: matches!(activity, Activity::Rock(_))
                && Wish::current(&self.pet) == Wish::Nap,
            activity: Some(activity),
            start_ms: self.now_ms,
            ..Companion::default()
        };
    }

    fn companion_ms(&self) -> u32 {
        (self.now_ms - self.companion.start_ms).min(u64::from(u32::MAX)) as u32
    }

    pub(super) fn companion_sample(&mut self, mg: [i16; 3]) -> bool {
        let ms = self.companion_ms();
        let Some(activity) = &mut self.companion.activity else {
            return false;
        };
        if ms < activity.limit_ms() && !activity.complete() {
            match activity {
                Activity::Walk(walk) => walk.sample(ms, mg),
                Activity::Rock(rock) => rock.sample(ms, mg),
                Activity::Balance(game) => game.sample(ms, mg),
                Activity::Result { .. } => {}
            }
        }
        true
    }

    pub(super) fn companion_input(&mut self, a: bool, b: bool, touch: Option<(u16, u16)>) -> bool {
        let Some(activity) = &self.companion.activity else {
            return false;
        };
        let held = a || b || touch.is_some();
        let edge = held && !self.companion.pressed;
        self.companion.pressed = held;
        let result = matches!(activity, Activity::Result { .. });
        let waking = self.companion.blanked && held && !result;
        if waking {
            self.companion.blanked = false;
        }
        let expired = self.companion_ms() >= activity.limit_ms();
        let back = a
            || b
            || touch.is_some_and(|(x, y)| (76..=156).contains(&x) && (170..=196).contains(&y));
        if !self.pet.alive || (edge && !waking && (back || result)) || (result && expired) {
            // A completed dark walk wakes the display for just the result.
            if result && expired && self.companion.blanked && !held {
                self.nest.resting = true;
            }
            self.companion = Companion::default();
            self.controls.consume();
            return true;
        }
        if activity.complete() || expired {
            self.finish_companion();
        } else if matches!(activity, Activity::Walk(_)) {
            // Count steps at the existing screen-off sampling rate. A peek
            // costs six seconds of display time, independent of step rate.
            if self.now_ms - self.last_activity >= 6000 {
                self.nest.resting = true;
                self.companion.blanked = true;
            }
        } else if !result {
            self.last_activity = self.now_ms;
        }
        true
    }

    fn finish_companion(&mut self) {
        let Some(activity) = self.companion.activity.take() else {
            return;
        };
        let before = self.pet.progress.stars;
        let title = if !activity.complete() {
            if self.companion.blanked {
                // An unattended walk must not turn the display back on.
                self.companion = Companion::default();
                return;
            }
            "TIME UP"
        } else if matches!(activity, Activity::Rock(_)) {
            self.experience(familiar_mind::Context::Rock);
            self.grant(self.companion.nap_wish, 3);
            self.pet.apply(CareAction::Rest);
            "GOOD NIGHT"
        } else {
            let walk = matches!(activity, Activity::Walk(_));
            self.experience(if walk {
                familiar_mind::Context::Walk
            } else {
                familiar_mind::Context::Balance
            });
            self.grant(false, if walk { 5 } else { 4 });
            self.pet.apply(CareAction::Play);
            self.motion.greet(self.now_ms);
            if walk { "GOOD WALK" } else { "STEADY" }
        };
        self.nest.resting = false;
        self.last_activity = self.now_ms;
        self.companion.start_ms = self.now_ms;
        self.companion.activity = Some(Activity::Result {
            title,
            stars: self.pet.progress.stars - before,
        });
    }
}

#[cfg(test)]
mod tests;
