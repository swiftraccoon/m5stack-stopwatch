//! Recognize a quick change between two resting orientations of the watch.
//! A lift that preserves the direction of gravity deliberately stays quiet.

const MAX_GAP_MS: u64 = 200;
const REST_MS: u64 = 1_200;
const TURN_MS: u64 = 1_500;
const SETTLE_MS: u64 = 200;
const REARM_MS: u64 = 5_000;

#[derive(Default)]
enum Phase {
    #[default]
    Waiting,
    Ready,
    Turning {
        from: [i16; 3],
        since: u64,
    },
    Greeted,
}

#[derive(Default)]
pub(super) struct Movement {
    phase: Phase,
    pose: [i16; 3],
    stable_since: u64,
    last_ms: u64,
}

impl Movement {
    /// Sample acceleration in milli-g at about 25 Hz. True once per pickup.
    pub(super) fn sample(&mut self, now_ms: u64, mg: [i16; 3]) -> bool {
        if now_ms < self.last_ms || now_ms - self.last_ms > MAX_GAP_MS {
            // Missing samples cannot count as time spent resting or turning.
            self.pose = [0; 3];
            if !matches!(self.phase, Phase::Greeted) {
                self.phase = Phase::Waiting;
            }
        }
        self.last_ms = now_ms;

        // Only a reading near 1 g can anchor a pose. Compare with the first
        // sample of that pose so a slow turn cannot look like stillness.
        let gravity = (850 * 850..=1150 * 1150).contains(&distance_squared(mg, [0; 3]));
        if !gravity || distance_squared(mg, self.pose) > 100 * 100 {
            if matches!(self.phase, Phase::Ready) {
                self.phase = Phase::Turning {
                    from: self.pose,
                    since: now_ms,
                };
            }
            self.pose = if gravity { mg } else { [0; 3] };
            self.stable_since = now_ms;
        }

        let still = now_ms - self.stable_since;
        match self.phase {
            Phase::Waiting if still >= REST_MS => self.phase = Phase::Ready,
            Phase::Greeted if still >= REARM_MS => self.phase = Phase::Ready,
            Phase::Turning { since, .. } if now_ms - since > TURN_MS => {
                self.phase = Phase::Waiting;
            }
            // A 600 mg chord between two 1 g vectors spans about 35 degrees.
            Phase::Turning { from, .. }
                if still >= SETTLE_MS && distance_squared(from, self.pose) >= 600 * 600 =>
            {
                self.phase = Phase::Greeted;
                self.stable_since = now_ms;
                return true;
            }
            _ => {}
        }
        false
    }
}

fn distance_squared(a: [i16; 3], b: [i16; 3]) -> u32 {
    let mut sum = 0u32;
    for (a, b) in a.into_iter().zip(b) {
        sum = sum.saturating_add(u32::from(a.abs_diff(b)).pow(2));
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: [i16; 3] = [0, 0, 1000];
    const SIDE: [i16; 3] = [1000, 0, 0];

    fn quiet(detector: &mut Movement, start: u64, end: u64, mg: [i16; 3]) {
        for ms in (start..end).step_by(40) {
            assert!(!detector.sample(ms, mg), "unexpected pickup at {ms} ms");
        }
    }

    #[test]
    fn pickup_depends_on_the_change_in_pose_in_any_orientation() {
        for (rest, held) in [
            (FLAT, [643, 0, 766]),
            ([0, -1000, 0], [-766, -643, 0]),
            ([-577, -577, -577], [577, -577, -577]),
            (SIDE, [-1000, 0, 0]),
        ] {
            let mut detector = Movement::default();
            quiet(&mut detector, 0, 1240, rest);
            quiet(&mut detector, 1240, 1440, held);
            assert!(detector.sample(1440, held));
            quiet(&mut detector, 1480, 3000, held);
        }
    }

    #[test]
    fn a_lift_after_long_idle_tolerates_acceleration_jitter_and_missed_samples() {
        let mut detector = Movement::default();
        quiet(&mut detector, 0, 60_000, FLAT);
        for (ms, mg) in [
            (0, [0, 280, 1360]),
            (50, [10, 470, 895]),
            (100, [-5, 690, 695]),
            (150, [28, 864, 486]),
            (198, [10, 880, 505]),
            (302, [-10, 871, 504]),
        ] {
            assert!(!detector.sample(60_000 + ms, mg));
        }
        assert!(detector.sample(60_350, [5, 865, 500]));
    }

    #[test]
    fn startup_dropouts_and_clock_resets_require_a_fresh_resting_pose() {
        let mut detector = Movement::default();
        quiet(&mut detector, 0, 800, FLAT);
        quiet(&mut detector, 800, 2400, SIDE);
        quiet(&mut detector, 2400, 2520, FLAT);
        quiet(&mut detector, 3000, 5000, FLAT);
        quiet(&mut detector, 90_000, 92_000, SIDE);
        quiet(&mut detector, 0, 1600, FLAT);
        quiet(&mut detector, 1600, 1800, SIDE);
        assert!(detector.sample(1800, SIDE));
    }

    #[test]
    fn vibration_and_single_knocks_stay_quiet() {
        for disturbance in [SIDE, [i16::MIN; 3], [i16::MAX; 3], [0; 3]] {
            let mut detector = Movement::default();
            quiet(&mut detector, 0, 2000, FLAT);
            assert!(!detector.sample(2000, disturbance));
            for ms in (2040..4000).step_by(40) {
                let buzz = if ms % 80 == 0 { 38 } else { -38 };
                assert!(!detector.sample(ms, [buzz, 0, 1000 + buzz]));
            }
            quiet(&mut detector, 4000, 6000, FLAT);
        }
    }

    #[test]
    fn small_tilts_and_slow_drift_do_not_accumulate_into_a_pickup() {
        let mut detector = Movement::default();
        quiet(&mut detector, 0, 2000, FLAT);
        quiet(&mut detector, 2000, 4000, [342, 0, 940]);
        // Continue from 20° to 90° in ten-degree increments.
        let mut ms = 4000;
        for (x, z) in [
            (500, 866),
            (643, 766),
            (766, 643),
            (866, 500),
            (940, 342),
            (985, 174),
            (1000, 0),
        ] {
            quiet(&mut detector, ms, ms + 600, [x, 0, z]);
            ms += 600;
        }
    }

    #[test]
    fn walking_then_stopping_cannot_complete_an_old_pickup() {
        let mut detector = Movement::default();
        quiet(&mut detector, 0, 2000, FLAT);
        for ms in (2000..10_000).step_by(40) {
            let swing = if ms / 160 % 2 == 0 { 700 } else { -700 };
            assert!(!detector.sample(ms, [swing, 700, 0]));
        }
        quiet(&mut detector, 10_000, 12_000, SIDE);
    }

    #[test]
    fn repeated_turns_need_another_long_rest() {
        let mut detector = Movement::default();
        quiet(&mut detector, 0, 2000, FLAT);
        quiet(&mut detector, 2000, 2200, SIDE);
        assert!(detector.sample(2200, SIDE));
        quiet(&mut detector, 2240, 5400, FLAT);
        quiet(&mut detector, 5400, 11_000, SIDE);
        quiet(&mut detector, 11_000, 11_200, FLAT);
        assert!(detector.sample(11_200, FLAT));
    }
}
