//! Find Me. The friend follows one mushroom through a seeded sequence of
//! exchanges. Drawing samples the current arrangement without advancing it.

const HOME: [(usize, usize); 3] = [(54, 143), (116, 143), (178, 143)];
const SETTLE_MS: u64 = 140;
const SWAP_MS: [u64; 3] = [1100, 900, 800];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Hide,
    Shuffle,
    Choose,
    Reveal,
    Done,
}

pub(super) struct Seek {
    seed: u32,
    now: u64,
    since: u64,
    phase: Phase,
    round: u8,
    score: u8,
    guess: Option<u8>,
    hiding: u8,
    // Directed slot pairs. The first mushroom takes the upper path.
    swaps: [[u8; 2]; 4],
}

impl Seek {
    pub(super) fn new(seed: u32) -> Self {
        let mut game = Self {
            seed,
            now: 0,
            since: 0,
            phase: Phase::Hide,
            round: 1,
            score: 0,
            guess: None,
            hiding: 0,
            swaps: [[0; 2]; 4],
        };
        game.plan();
        game
    }

    fn plan(&mut self) {
        let mut random = || {
            self.seed = self
                .seed
                .wrapping_mul(0x9E37_79B5)
                .wrapping_add(0x85EB_CA6B);
            (self.seed >> 16) as usize
        };
        self.hiding = (random() % 3) as u8;
        // Learn both adjacent exchanges before introducing the long arc.
        // Avoid undoing a swap immediately, including in the fourth move.
        let mut pairs = [[0, 1], [1, 2], [0, 2]];
        if self.round > 1 {
            pairs.swap(2, random() % 3);
        }
        pairs.swap(1, random() % 2);
        self.swaps = [pairs[0], pairs[1], pairs[2], pairs[random() % 2]];
        let directions = random();
        for (i, pair) in self.swaps.iter_mut().enumerate() {
            if directions & (1 << i) != 0 {
                pair.reverse();
            }
        }
    }

    fn swap_ms(&self) -> u64 {
        SWAP_MS[usize::from(self.round - 1)]
    }

    fn duration(&self) -> u64 {
        match self.phase {
            Phase::Hide => 1600,
            Phase::Shuffle => (u64::from(self.round) + 1) * self.swap_ms(),
            Phase::Choose => 7000,
            Phase::Reveal => 1500,
            Phase::Done => 0,
        }
    }

    /// Apply a fresh slot selection at this absolute time since starting.
    /// Deadlines take priority over input. Missed frames never stretch a phase.
    pub(super) fn advance(&mut self, elapsed_ms: u64, guess: Option<u8>) {
        if elapsed_ms < self.now || self.phase == Phase::Done {
            return;
        }
        self.now = elapsed_ms;
        while self.phase != Phase::Done && self.phase_ms() >= self.duration() {
            self.since += self.duration();
            self.phase = match self.phase {
                Phase::Hide => Phase::Shuffle,
                Phase::Shuffle => Phase::Choose,
                Phase::Choose => Phase::Reveal,
                Phase::Reveal => {
                    self.guess = None;
                    if self.round == 3 {
                        Phase::Done
                    } else {
                        self.round += 1;
                        self.plan();
                        Phase::Hide
                    }
                }
                Phase::Done => return,
            };
        }
        if self.phase == Phase::Choose
            && let Some(slot @ 0..=2) = guess
        {
            self.score += u8::from(slot == self.target());
            self.guess = Some(slot);
            self.phase = Phase::Reveal;
            self.since = self.now;
        }
    }

    pub(super) fn phase(&self) -> Phase {
        self.phase
    }

    pub(super) fn round(&self) -> u8 {
        self.round
    }

    pub(super) fn score(&self) -> u8 {
        self.score
    }

    pub(super) fn guess(&self) -> Option<u8> {
        self.guess
    }

    pub(super) fn phase_ms(&self) -> u64 {
        if self.phase == Phase::Done {
            0
        } else {
            self.now - self.since
        }
    }

    pub(super) fn remaining_ms(&self) -> u64 {
        self.duration() - self.phase_ms()
    }

    /// Back to front while moving, left to right when settled.
    pub(super) fn centers(&self) -> [(usize, usize); 3] {
        self.layout().0
    }

    /// Index of the friend's mushroom in the current drawing order.
    pub(super) fn target(&self) -> u8 {
        self.layout().1
    }

    fn layout(&self) -> ([(usize, usize); 3], u8) {
        let period = self.swap_ms();
        let travel = period - SETTLE_MS;
        let swaps = &self.swaps[..=usize::from(self.round)];
        let mut time = match self.phase {
            Phase::Hide => 0,
            Phase::Shuffle => self.phase_ms(),
            _ => period * swaps.len() as u64,
        };
        let mut slot = self.hiding;
        for &[a, b] in swaps {
            if time == 0 {
                break;
            }
            if time < travel {
                return exchange(a, b, slot, time, travel);
            }
            if slot == a {
                slot = b;
            } else if slot == b {
                slot = a;
            }
            time = time.saturating_sub(period);
        }
        (HOME, slot)
    }
}

fn exchange(a: u8, b: u8, slot: u8, ms: u64, duration: u64) -> ([(usize, usize); 3], u8) {
    // Smoothstep in fixed point. Ease both the horizontal movement and a
    // parabolic arch so the caps separate before crossing the middle slot.
    const ONE: usize = 1024;
    let smooth = |t: usize| t * t * (3 * ONE - 2 * t) / (ONE * ONE);
    let t = ms as usize * ONE / duration as usize;
    let p = smooth(t);
    let arch = smooth(4 * t * (ONE - t) / ONE);
    let height = if a.abs_diff(b) == 2 { 50 } else { 32 };
    let lift = ((height * arch + ONE / 2) / ONE).max(1);
    let x = |start: u8, end: u8| {
        (HOME[usize::from(start)].0 * (ONE - p) + HOME[usize::from(end)].0 * p + ONE / 2) / ONE
    };
    let stationary = HOME[usize::from(3 - a - b)];
    let centers = [(x(a, b), 143 - lift), stationary, (x(b, a), 143 + lift)];
    let target = if slot == a {
        0
    } else if slot == b {
        2
    } else {
        1
    };
    (centers, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance_squared((x, y): (usize, usize), (u, v): (usize, usize)) -> usize {
        x.abs_diff(u).pow(2) + y.abs_diff(v).pow(2)
    }

    #[test]
    fn all_six_paths_keep_caps_separate_and_inside_the_circular_panel() {
        for period in SWAP_MS {
            let travel = period - SETTLE_MS;
            for (a, b) in [(0, 1), (1, 0), (1, 2), (2, 1), (2, 0), (0, 2)] {
                for ms in 1..travel {
                    let (positions, _) = exchange(a, b, a, ms, travel);
                    assert!(positions[0].1 < positions[1].1 && positions[1].1 < positions[2].1);
                    for (i, &(x, y)) in positions.iter().enumerate() {
                        // The most distant corner of each 49×45 sprite.
                        let corner = (x.abs_diff(116) + 24, y.abs_diff(116) + 22);
                        assert!(distance_squared(corner, (0, 0)) < 116 * 116);
                        for &other in &positions[..i] {
                            assert!(distance_squared((x, y), other) >= 49 * 49);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_player_can_track_the_friend_from_visible_positions_alone() {
        for seed in (0..32).chain([u32::MAX]) {
            let mut game = Seek::new(seed);
            let mut now = 0;
            for (index, duration) in [2200, 2700, 3200].into_iter().enumerate() {
                assert_eq!(game.phase(), Phase::Hide);
                assert_eq!(game.round(), index as u8 + 1);
                assert_eq!(game.centers(), HOME);
                let mut spot = HOME[usize::from(game.target())];
                now += 1600;
                game.advance(now, None);
                assert_eq!(game.phase(), Phase::Shuffle);
                assert_eq!(game.remaining_ms(), duration);
                // Follow the nearest mushroom at 25 fps, even across changes
                // in drawing order. No access to the plan or stored swaps.
                for _ in (0..duration).step_by(40) {
                    now += game.remaining_ms().min(40);
                    game.advance(now, None);
                    let positions = game.centers();
                    spot = positions
                        .into_iter()
                        .min_by_key(|&p| distance_squared(spot, p))
                        .unwrap();
                    assert_eq!(spot, positions[usize::from(game.target())]);
                }
                assert_eq!(game.phase(), Phase::Choose);
                assert_eq!(game.remaining_ms(), 7000);
                assert_eq!(game.centers(), HOME);
                let choice = HOME.iter().position(|&p| p == spot).unwrap() as u8;
                game.advance(now, Some(choice));
                assert_eq!(game.phase(), Phase::Reveal);
                assert_eq!(game.guess(), Some(choice));
                assert_eq!(game.score(), game.round());
                now += 1500;
                game.advance(now, None);
            }
            assert_eq!(game.phase(), Phase::Done);
            assert_eq!(game.score(), 3);
        }
    }

    #[test]
    fn only_one_valid_guess_counts_and_misses_do_not_end_the_game() {
        let mut game = Seek::new(42);
        game.advance(1599, Some(0));
        assert_eq!(game.phase(), Phase::Hide);
        game.advance(3799, Some(1));
        assert_eq!(game.phase(), Phase::Shuffle);
        game.advance(3800, Some(3));
        assert_eq!(game.phase(), Phase::Choose);
        let first = game.target();
        game.advance(3799, Some(first));
        assert_eq!(game.guess(), None);
        let wrong = (first + 1) % 3;
        game.advance(3801, Some(wrong));
        game.advance(5300, Some(first));
        assert_eq!(game.guess(), Some(wrong));
        assert_eq!(game.score(), 0);
        assert_eq!(game.remaining_ms(), 1);

        game.advance(9601, None);
        assert_eq!((game.round(), game.phase()), (2, Phase::Choose));
        game.advance(16_601, Some(game.target()));
        assert_eq!(game.phase(), Phase::Reveal);
        assert_eq!(game.guess(), None);
        assert_eq!(game.score(), 0);

        game.advance(22_901, None);
        assert_eq!((game.round(), game.phase()), (3, Phase::Choose));
        game.advance(29_900, Some(game.target()));
        assert_eq!(game.remaining_ms(), 1500);
        game.advance(31_400, None);
        assert_eq!(game.phase(), Phase::Done);
        assert_eq!(game.score(), 1);
    }

    #[test]
    fn one_long_update_can_expire_all_three_rounds_without_idle_wins() {
        let mut game = Seek::new(0);
        game.advance(38_399, None);
        assert_eq!((game.round(), game.phase()), (3, Phase::Reveal));
        assert_eq!((game.phase_ms(), game.remaining_ms()), (1499, 1));
        game.advance(38_400, None);
        assert_eq!(game.phase(), Phase::Done);
        assert_eq!(game.score(), 0);
        let mut skipped = Seek::new(0);
        skipped.advance(u64::MAX, Some(0));
        assert_eq!((skipped.round(), skipped.phase()), (3, Phase::Done));
        assert_eq!((skipped.phase_ms(), skipped.remaining_ms()), (0, 0));
        assert_eq!(skipped.score(), 0);
    }

    #[test]
    fn a_sparse_replay_matches_a_frequently_sampled_game() {
        let mut sparse = Seek::new(7);
        let mut dense = Seek::new(7);
        let mut frame = 0;
        for (ms, guess) in [
            (1800, None),
            (3033, None),
            (4100, Some(2)),
            (8000, None),
            (9432, None),
            (17_120, None), // Second guess timed out.
            (20_370, None),
            (22_780, None),
            (23_450, Some(0)),
            (25_000, None),
        ] {
            while frame < ms {
                dense.advance(frame, None);
                let _ = (dense.centers(), dense.target());
                frame += 17;
            }
            dense.advance(ms, guess);
            sparse.advance(ms, guess);
            assert_eq!(dense.phase(), sparse.phase());
            assert_eq!(dense.remaining_ms(), sparse.remaining_ms());
            assert_eq!(dense.centers(), sparse.centers());
            assert_eq!(dense.target(), sparse.target());
            assert_eq!(dense.score(), sparse.score());
        }
        assert_eq!(sparse.phase(), Phase::Done);
    }
}
