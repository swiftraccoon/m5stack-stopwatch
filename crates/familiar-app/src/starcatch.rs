//! A seeded, twenty-second lane game. Timings are relative to the round,
//! independent of the number of frames the display actually presents.

mod tilt;

pub(crate) const DURATION_MS: u64 = 20_000;
const WAVES: usize = 25;
const GLIDE_MS: i32 = 160;
const GRACE_MS: u32 = 200;
const ACTIVE_MS: u32 = 2200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Star,
    Comet,
    Thorn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub x: i32,
    pub y: i32,
    pub kind: Kind,
}

fn center(lane: u8) -> i32 {
    56 + 60 * i32::from(lane)
}

// Successive crossings of the pet's catch line get 20 ms closer together,
// from 980 ms to 520 ms. The last wave arrives at 19.6 s.
fn crossing(index: usize) -> u32 {
    let i = index as u32;
    1600 + i * (990 - 10 * i)
}

fn launch(index: usize) -> u32 {
    crossing(index) - (1600 - 16 * index as u32)
}

fn prize(index: usize) -> Kind {
    match index {
        2 | 7 | 12 | 17 | 24 => Kind::Comet,
        _ => Kind::Star,
    }
}

fn item(index: usize, ms: u32, lane: u8, kind: Kind) -> Item {
    let start = launch(index);
    Item {
        x: center(lane),
        y: 34 + ((ms - start) * 115 / (crossing(index) - start)) as i32,
        kind,
    }
}

pub(crate) struct Round {
    lanes: [u8; WAVES],
    next: usize,
    ms: u32,
    lane: u8,
    from_x: i32,
    steered_at: Option<u32>,
    tilt: tilt::Tilt,
    last_hit: Option<(Item, u32)>,
    pub score: u8,
    pub combo: u8,
    pub caught: u8,
    pub best_combo: u8,
}

impl Round {
    pub fn new(seed: u32) -> Self {
        // Visit each lane once per group of three, without repeating across
        // groups. Begin on a side and return through center for an easy comet.
        let mut lanes = [0; WAVES];
        let mut previous = 1;
        let mut random = seed;
        for i in 0..WAVES {
            random = random.wrapping_mul(0x9E37_79B5).wrapping_add(1);
            let lane = if i == 1 {
                1
            } else if i % 3 == 2 {
                3 - previous - lanes[i - 2]
            } else {
                (previous + 1 + (random >> 31) as u8) % 3
            };
            lanes[i] = lane;
            previous = lane;
        }
        Self {
            lanes,
            next: 0,
            ms: 0,
            lane: 1,
            from_x: center(1),
            steered_at: None,
            tilt: tilt::Tilt::default(),
            last_hit: None,
            score: 0,
            combo: 0,
            caught: 0,
            best_combo: 0,
        }
    }

    pub fn target(&self) -> u8 {
        self.lane
    }

    pub fn x(&self) -> i32 {
        self.gliding_x(self.ms)
    }

    fn gliding_x(&self, ms: u32) -> i32 {
        let end = center(self.lane);
        let Some(start) = self.steered_at else {
            return end;
        };
        let remaining = (GLIDE_MS - ms.saturating_sub(start) as i32).max(0);
        end + (self.from_x - end) * remaining * remaining / (GLIDE_MS * GLIDE_MS)
    }

    /// Positions along the glide for a short trail of stardust.
    pub fn trail(&self) -> impl Iterator<Item = (i32, u32)> {
        let age = self.steered_at.map_or(u32::MAX, |start| self.ms - start);
        (0..=5).filter_map(move |i| {
            let delay = 24 * i;
            let elapsed = age.saturating_sub(delay);
            (age >= delay && elapsed < 200).then(|| (self.gliding_x(self.ms - elapsed), elapsed))
        })
    }

    pub fn pause_tilt(&mut self) {
        self.tilt.pause(self.ms);
    }

    pub fn wants_turn_assist(&self) -> bool {
        self.tilt.assisting(self.ms)
    }

    pub fn turn(&mut self, dps: i16) {
        self.tilt.turn(self.ms, dps);
    }

    pub fn tilt(&mut self, mg: [i16; 3]) -> bool {
        if let Some(lane) = self.tilt.sample(self.ms, mg)
            && lane != self.lane
        {
            self.steer(lane);
            self.tilt.assist_after_move(self.ms);
            return true;
        }
        false
    }

    pub fn lean(&self) -> Option<i32> {
        self.tilt.lean(self.ms)
    }

    fn thorn(&self, index: usize) -> Option<u8> {
        // A neighboring wave always uses a different lane.
        match index {
            4 | 8 | 14 | 20 => Some(self.lanes[index - 1]),
            11 | 17 | 23 => Some(self.lanes[index + 1]),
            _ => None,
        }
    }

    pub fn items(&self) -> impl Iterator<Item = Item> {
        (self.next..WAVES)
            .take_while(move |&i| launch(i) <= self.ms)
            .flat_map(move |i| {
                let reward = item(i, self.ms, self.lanes[i], prize(i));
                let hazard = self
                    .thorn(i)
                    .map(|lane| item(i, self.ms, lane, Kind::Thorn));
                core::iter::once(reward).chain(hazard)
            })
    }

    /// The last collision and the milliseconds since it happened.
    pub fn hit(&self) -> Option<(Item, u64)> {
        let (item, at) = self.last_hit?;
        let age = self.ms - at;
        (age < 400 && !self.done()).then_some((item, u64::from(age)))
    }

    pub fn done(&self) -> bool {
        u64::from(self.ms) >= DURATION_MS
    }

    /// Resolve all crossings up to this absolute time before steering.
    /// A late frame can never move the pet retroactively.
    pub fn advance(&mut self, elapsed_ms: u64, target: Option<u8>) {
        if self.done() || elapsed_ms < u64::from(self.ms) {
            return;
        }
        self.ms = elapsed_ms.min(DURATION_MS) as u32;
        while self.next < WAVES && crossing(self.next) <= self.ms {
            let i = self.next;
            let due = crossing(i);
            // A lane change gets the pet within 17 pixels of its destination
            // after 80 ms (one lane) or 100 ms (across the entire screen).
            let travel = if self.from_x.abs_diff(center(self.lane)) <= 60 {
                80
            } else {
                100
            };
            let at = due.max(self.steered_at.unwrap_or(0) + travel);
            // Early steering still counts after a miss. Keeping a finger on
            // one lane cannot extend the window indefinitely.
            let active = self.steered_at.is_some_and(|start| at - start <= ACTIVE_MS);
            let contact = if self.lane == self.lanes[i] && active {
                Some(prize(i))
            } else if self.thorn(i) == Some(self.lane) {
                Some(Kind::Thorn)
            } else {
                None
            };
            if let Some(kind) = contact
                && at <= self.ms.min(due + GRACE_MS)
            {
                self.last_hit = Some((item(i, at, self.lane, kind), at));
                self.collect(kind);
            } else if self.ms >= due + GRACE_MS {
                self.combo = 0;
            } else {
                break;
            }
            self.next += 1;
        }
        if let Some(lane @ 0..=2) = target
            && lane != self.lane
            && !self.done()
        {
            self.steer(lane);
        }
    }

    fn steer(&mut self, lane: u8) {
        self.from_x = self.x();
        self.steered_at = Some(self.ms);
        self.lane = lane;
    }

    fn collect(&mut self, kind: Kind) {
        if kind == Kind::Thorn {
            self.score = self.score.saturating_sub(2);
            self.combo = 0;
            return;
        }
        self.caught += 1;
        self.combo += 1;
        self.best_combo = self.best_combo.max(self.combo);
        self.score += self.points(kind);
    }

    /// Value of a prize at the current combo, including its streak bonus.
    pub fn points(&self, kind: Kind) -> u8 {
        let bonus = match self.combo {
            1..=2 => 0,
            3..=5 => 1,
            6..=9 => 2,
            _ => 3,
        };
        let points = if kind == Kind::Comet { 5 } else { 2 };
        points + bonus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_waves_change_lanes_and_always_leave_the_prize_clear() {
        assert_ne!(Round::new(0).lanes, Round::new(1).lanes);
        for seed in 0..64 {
            let round = Round::new(seed);
            assert_ne!(round.lanes[0], 1);
            assert!(round.lanes.windows(2).all(|pair| pair[0] != pair[1]));
            for (i, &lane) in round.lanes.iter().enumerate() {
                assert!(lane <= 2);
                assert_ne!(round.thorn(i), Some(lane));
            }
            assert_eq!((0..WAVES).filter_map(|i| round.thorn(i)).count(), 7);
        }
    }

    #[test]
    fn every_prize_is_reachable_by_reading_the_screen_and_moving_one_lane_at_a_time() {
        for seed in (0..128).chain([u32::MAX]) {
            let mut round = Round::new(seed);
            let mut ms = 0;
            let mut steps = [139, 107, 151, 123].into_iter().cycle();
            while !round.done() {
                round.advance(ms, None);
                let next = round.items().find(|item| item.kind != Kind::Thorn);
                if let Some(item) = next
                    && item.y >= 112
                {
                    let lane = round.target();
                    let step = (item.x - center(lane)).signum();
                    round.advance(ms, Some((i32::from(lane) + step) as u8));
                }
                ms += steps.next().unwrap();
            }
            assert_eq!((round.caught, round.best_combo, round.score), (25, 25, 124));
            assert!(round.items().next().is_none());
        }
    }

    #[test]
    fn sparse_and_dense_replays_agree_on_comets_thorns_and_late_catches() {
        let mut sparse = Round::new(42);
        let mut dense = Round::new(42);
        let mut frame = 0;
        for (ms, lane, score, combo) in [
            (1000, Some(0), 0, 0),
            (2000, Some(1), 2, 1),
            (3101, Some(2), 4, 2),
            (3702, None, 10, 3), // Comet with the first combo bonus.
            (4360, Some(0), 10, 3),
            (5431, None, 11, 0), // Staying left catches a thorn.
            (6400, Some(1), 11, 0),
            (6600, None, 13, 1), // Reach the center just before the grace period ends.
            (6750, Some(2), 13, 1),
            (8400, None, 15, 0), // Missed comet.
        ] {
            while frame < ms {
                dense.advance(frame, None);
                frame += 17;
            }
            dense.advance(ms, lane);
            sparse.advance(ms, lane);
            for replay in [&sparse, &dense] {
                assert_eq!((replay.score, replay.combo), (score, combo), "at {ms} ms");
            }
            assert_eq!(sparse.x(), dense.x());
            assert_eq!(sparse.hit(), dense.hit());
            assert!(sparse.items().eq(dense.items()));
            if ms == 5431 {
                let (item, age) = sparse.hit().unwrap();
                assert_eq!((item.kind, item.x, item.y, age), (Kind::Thorn, 56, 149, 31));
            }
        }
        assert_eq!((sparse.caught, sparse.best_combo), (6, 4));
    }

    #[test]
    fn the_grace_period_has_a_deadline_even_if_a_frame_is_skipped() {
        let mut round = Round::new(42);
        round.advance(1720, Some(0));
        round.advance(1799, None);
        assert_eq!(round.hit(), None);
        round.advance(2199, None);
        assert_eq!(round.hit().unwrap().1, 399);
        assert_eq!(round.caught, 1);
        round.advance(2200, None);
        assert_eq!(round.hit(), None);

        let mut late = Round::new(42);
        late.advance(1721, Some(0));
        late.advance(2200, None);
        assert_eq!(late.caught, 0);
    }

    #[test]
    fn an_early_move_can_catch_again_after_a_miss_but_holding_cannot_extend_it() {
        // Right comet at 3540, left star at 4480, right star at 5400.
        // The last star is still offscreen when the player moves right.
        for (start, catches) in [(3199, 1), (3200, 2)] {
            let mut round = Round::new(42);
            round.advance(start, Some(2));
            round.advance(3800, Some(2));
            assert_eq!((round.caught, round.score), (1, 5));
            round.advance(4800, Some(2));
            assert_eq!(round.combo, 0);
            round.advance(5800, Some(2));
            assert_eq!(round.caught, catches);
            round.advance(7600, Some(2));
            assert_eq!(round.caught, catches);
            assert_eq!(round.best_combo, 1);
        }
    }

    #[test]
    fn idle_and_held_controls_do_not_collect_throughout_the_round() {
        for (held, catches) in [(None, 0), (Some(1), 0), (Some(0), 1)] {
            let mut round = Round::new(42);
            for ms in (0..DURATION_MS).step_by(37) {
                round.advance(ms, held);
            }
            assert!(!round.done());
            round.advance(u64::MAX, Some(2));
            assert!(round.done());
            assert_eq!(round.caught, catches);
            assert_eq!(round.target(), held.unwrap_or(1));
        }
    }

    #[test]
    fn reversing_a_glide_preserves_position_and_rejects_stale_or_invalid_commands() {
        let mut round = Round::new(7);
        round.advance(0, Some(2));
        assert_eq!(round.x(), 116);
        round.advance(80, None);
        assert_eq!(round.x(), 161);
        round.advance(80, Some(0));
        assert_eq!(round.x(), 161);
        round.advance(40, Some(1));
        round.advance(160, Some(3));
        assert_eq!(round.x(), 82);
        round.advance(240, None);
        assert_eq!((round.target(), round.x()), (0, 56));
    }
}
