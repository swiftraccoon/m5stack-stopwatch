//! Motion detectors for brief games. All deadlines use elapsed milliseconds
//! from the start of an activity. A missing sample can never count as a hold.

const MAX_GAP: u32 = 200;

fn gravity_squared(mg: [i16; 3]) -> u32 {
    mg.map(|a| u32::from(a.unsigned_abs()).pow(2)).iter().sum()
}

/// A stride crosses from lighter to heavier than one g. Using the length
/// of the vector lets the player carry the watch at any angle.
#[derive(Default)]
pub(super) struct Walk {
    last_ms: Option<u32>,
    light_since: Option<u32>,
    footfall: Option<u32>,
    interval: u32,
    streak: u8,
    pub steps: u8,
}

impl Walk {
    pub const GOAL: u8 = 24;

    pub fn sample(&mut self, ms: u32, mg: [i16; 3]) {
        if self.last_ms == Some(ms) {
            return;
        }
        let g = gravity_squared(mg);
        if !(600 * 600..=1450 * 1450).contains(&g)
            || self.last_ms.is_some_and(|last| ms - last > MAX_GAP)
        {
            *self = Self {
                steps: self.steps,
                ..Self::default()
            };
            return;
        }
        self.last_ms = Some(ms);
        if g < 930 * 930 {
            self.light_since.get_or_insert(ms);
        }
        if g < 1070 * 1070 {
            return;
        }
        let Some(low) = self.light_since.take() else {
            return;
        };
        if !(60..=600).contains(&(ms - low)) {
            self.streak = 0;
            return;
        }
        let period = self
            .footfall
            .replace(ms)
            .map_or(0, |previous| ms - previous);
        let regular = (320..=1150).contains(&period)
            && (self.streak < 2 || self.interval.abs_diff(period) <= self.interval / 3);
        self.interval = period;
        self.streak = if regular { self.streak + 1 } else { 1 };
        // Release the first three steps together after the cadence settles.
        let credit = match self.streak {
            0..=2 => 0,
            3 => 3,
            _ => 1,
        };
        self.steps = (self.steps + credit).min(Self::GOAL);
    }

    /// One footfall advances half the 58-unit gait cycle.
    pub fn distance(&self, ms: u32) -> u32 {
        let Some(at) = self.footfall.filter(|_| self.streak >= 3) else {
            return u32::from(self.steps) * 29;
        };
        let period = self.interval.clamp(320, 1150);
        u32::from(self.steps - 1) * 29 + (ms - at).min(period) * 29 / period
    }
}

// The sensor's Y axis points across the watch. Learn the resting angle
// separately for each game, and reset after a knock or a lost sample stream.
#[derive(Default)]
pub(super) struct Roll {
    last: Option<(u32, i16)>,
    anchor: i16,
    since: u32,
    settled: bool,
    pub offset: i16,
}

impl Roll {
    pub fn ready(&self, ms: u32) -> bool {
        self.settled && self.last.is_some_and(|(at, _)| ms - at <= MAX_GAP)
    }

    pub fn calibration_hint(&self) -> &'static str {
        if self.last.is_some_and(|(_, y)| y.abs() > 550) {
            "LEVEL WATCH"
        } else {
            "HOLD STILL"
        }
    }

    /// Return the change in lateral acceleration and the sample interval.
    fn sample(&mut self, ms: u32, mg: [i16; 3]) -> Option<(u16, u32)> {
        let y = mg[1];
        let g = gravity_squared(mg);
        if !(850 * 850..=1150 * 1150).contains(&g) {
            *self = Self::default();
            return None;
        }
        let previous = self.last.replace((ms, y));
        let Some((at, before)) = previous.filter(|(at, _)| ms - at <= MAX_GAP) else {
            self.anchor = y;
            self.since = ms;
            self.settled = false;
            self.offset = 0;
            return None;
        };
        if !self.settled {
            if self.anchor.abs_diff(y) > 50 || y.abs() > 550 {
                self.anchor = y;
                self.since = ms;
            } else if ms - self.since >= 240 {
                self.anchor = (self.anchor + y) / 2;
                self.settled = true;
            }
            return None;
        }
        self.offset = y - self.anchor;
        Some((y.abs_diff(before), ms - at))
    }
}

#[derive(Default)]
pub(super) struct Rock {
    pub roll: Roll,
    pub sways: u8,
    last_sway: u32,
    pub ease_until: u32,
}

impl Rock {
    pub const GOAL: u8 = 6;

    pub fn direction(&self) -> i16 {
        if self.sways.is_multiple_of(2) { -1 } else { 1 }
    }

    pub fn sample(&mut self, ms: u32, mg: [i16; 3]) {
        let Some((change, elapsed)) = self.roll.sample(ms, mg) else {
            return;
        };
        // Fast snaps do not put a pet to sleep. Ask for a gentle return
        // through center before another stroke can count.
        if u32::from(change) > 2 * elapsed + 30 {
            self.ease_until = ms + 600;
            self.roll = Roll::default();
        } else if ms >= self.ease_until
            && ms - self.last_sway >= 400
            && self.roll.offset * self.direction() >= 170
        {
            self.sways += 1;
            self.last_sway = ms;
        }
    }
}

#[derive(Default)]
pub(super) struct Balance {
    pub roll: Roll,
    pub reached: usize,
    holding: Option<u32>,
    turn: Option<(u32, i16)>,
}

impl Balance {
    pub const TARGETS: [i16; 4] = [-245, 220, -140, 0];
    pub const HOLD_MS: u32 = 600;
    pub const RADIUS: i16 = 70;

    pub fn target(&self) -> Option<i16> {
        Self::TARGETS.get(self.reached).copied()
    }

    pub fn turn(&mut self, ms: u32, dps: i16) {
        self.turn = Some((ms, dps));
        if dps.unsigned_abs() > 35 {
            self.holding = None;
        }
    }

    pub fn held_ms(&self, ms: u32) -> u32 {
        self.holding
            .map_or(0, |start| (ms - start).min(Self::HOLD_MS))
    }

    pub fn sample(&mut self, ms: u32, mg: [i16; 3]) {
        let Some((change, elapsed)) = self.roll.sample(ms, mg) else {
            self.holding = None;
            return;
        };
        // A quick turn can pass through the target between acceleration
        // samples. Ignore old rates and use the measured slope as fallback.
        let turning = self
            .turn
            .is_some_and(|(at, rate)| ms - at <= 100 && rate.unsigned_abs() > 35);
        if turning
            || u32::from(change) > elapsed + 15
            || self
                .target()
                .is_none_or(|goal| (self.roll.offset - goal).abs() > Self::RADIUS)
        {
            self.holding = None;
        } else if ms - *self.holding.get_or_insert(ms) >= Self::HOLD_MS {
            self.reached += 1;
            self.holding = None;
        }
    }
}
