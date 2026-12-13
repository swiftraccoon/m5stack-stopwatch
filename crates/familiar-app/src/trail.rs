//! Side-scrolling Fox Trails. Route events are timed at the fox's paws.

const FOX_X: i32 = 77;
const STEP: u32 = 20;
const MAX_BEATS: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Log,
    Fruit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Item {
    pub x: i32,
    pub y: i32,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Hop,
    High,
    Cache,
}

impl Shape {
    // Milliseconds before/after the beat and height on the watch face.
    fn fruit(self) -> &'static [(i32, i32)] {
        match self {
            Self::Hop => &[(-120, 110), (120, 110)],
            Self::High => &[(-180, 92), (0, 76), (180, 92)],
            Self::Cache => &[(-160, 150), (0, 150), (160, 150)],
        }
    }
}

struct Course {
    duration: u32,
    speed: u32,
    spacing: u16,
    shapes: &'static [Shape],
}

use Shape::{Cache, High, Hop};

const COURSES: [Course; 3] = [
    Course {
        duration: 18_000,
        speed: 112,
        spacing: 1500,
        shapes: &[
            Hop, Hop, Cache, High, Hop, Cache, Hop, High, Cache, Hop, High,
        ],
    },
    Course {
        duration: 20_000,
        speed: 138,
        spacing: 1320,
        shapes: &[
            Hop, High, Hop, Cache, High, High, Hop, Cache, Hop, High, Hop, Hop, Cache, High,
        ],
    },
    Course {
        duration: 22_000,
        speed: 164,
        spacing: 1120,
        shapes: &[
            Hop, High, High, Cache, Hop, High, Hop, Cache, High, Hop, High, High, Cache, Hop, High,
            Hop, Cache, High,
        ],
    },
];

// A log collides exactly on its beat. A beat between physics steps would
// let the fox pass through the log and leave the next cache hidden.
const _: () = {
    let mut index = 0;
    while index < COURSES.len() {
        let course = &COURSES[index];
        assert!(course.shapes.len() <= MAX_BEATS, "too many beats on trail");
        assert!(
            (course.spacing as u32).is_multiple_of(STEP),
            "align trail spacing to STEP"
        );
        index += 1;
    }
};

#[derive(Clone, Copy)]
struct Beat {
    at: u16,
    shape: Shape,
    visible: bool,
    picked: u8,
}

struct Jump {
    start: u32,
    released: u32,
}

impl Jump {
    fn lift(&self, ms: u32) -> i32 {
        // A tap peaks at 36 px. Holding suspends gravity between 80 and
        // 260 ms, preserving velocity on release and reaching up to 71 px.
        let t = (ms - self.start).min(900) as i32;
        let hold = (self.released.min(ms) - self.start).clamp(80, 260) as i32 - 80;
        let height = t * (540 - t) + hold * (2 * (t - 80) - hold);
        ((height + 1000) / 2000).max(0)
    }
}

pub(crate) struct Trail {
    pub region: u8,
    pub caught: u8,
    pub combo: u8,
    pub best_combo: u8,
    pub bumps: u8,
    beats: [Beat; MAX_BEATS],
    goal: u8,
    ms: u32,
    jump: Option<Jump>,
    held: bool,
    hit: Option<(Kind, u32)>,
}

impl Trail {
    pub fn new(region: u8, seed: u32) -> Self {
        let region = region.min(2);
        let course = &COURSES[usize::from(region)];
        let mut beats = [Beat {
            at: 0,
            shape: Hop,
            visible: false,
            picked: 0,
        }; MAX_BEATS];
        let mut random = seed;
        let mut goal = 0;
        for (i, &shape) in course.shapes.iter().enumerate() {
            random = random.wrapping_mul(0x9E37_79B5).wrapping_add(1);
            // Keep the opening jump predictable. Vary later gaps in whole
            // physics steps, retaining enough time for the longest jump.
            let at = if i == 0 {
                1900
            } else {
                1820 + i as u16 * course.spacing + (random >> 29) as u16 * STEP as u16
            };
            beats[i] = Beat {
                at,
                shape,
                visible: shape != Cache,
                picked: 0,
            };
            goal += shape.fruit().len() as u8;
            // Trade neighboring jump heights without moving the caches.
            if i > 1 && shape != Cache && beats[i - 1].shape != Cache && random & 0x1000 != 0 {
                beats[i].shape = beats[i - 1].shape;
                beats[i - 1].shape = shape;
            }
        }
        Self {
            region,
            caught: 0,
            combo: 0,
            best_combo: 0,
            bumps: 0,
            beats,
            goal,
            ms: 0,
            jump: None,
            held: false,
            hit: None,
        }
    }

    fn course(&self) -> &'static Course {
        &COURSES[usize::from(self.region)]
    }

    pub fn goal(&self) -> u8 {
        self.goal
    }

    pub fn progress(&self) -> u8 {
        (self.ms * 100 / self.course().duration) as u8
    }

    pub fn distance(&self) -> u32 {
        self.ms * self.course().speed / 1000
    }

    pub fn done(&self) -> bool {
        self.ms == self.course().duration
    }

    pub fn lift(&self) -> i32 {
        self.jump.as_ref().map_or(0, |jump| jump.lift(self.ms))
    }

    pub fn hit(&self) -> Option<(Kind, u64)> {
        let (kind, at) = self.hit?;
        let age = self.ms - at;
        (age < 320 && !self.done()).then_some((kind, u64::from(age)))
    }

    pub fn items(&self) -> impl Iterator<Item = Item> {
        let speed = self.course().speed as i32;
        let origin = FOX_X - self.distance() as i32;
        self.beats
            .iter()
            .filter(|beat| beat.visible)
            .flat_map(move |beat| {
                let x = move |dt| origin + (i32::from(beat.at) + dt) * speed / 1000;
                let log = (beat.shape != Cache).then(|| Item {
                    x: x(0),
                    y: 156,
                    kind: Kind::Log,
                });
                let fruit = beat
                    .shape
                    .fruit()
                    .iter()
                    .enumerate()
                    .filter(move |(i, _)| beat.picked & (1 << i) == 0)
                    .map(move |(_, &(dt, y))| Item {
                        x: x(dt),
                        y,
                        kind: Kind::Fruit,
                    });
                log.into_iter().chain(fruit)
            })
            .filter(|item| (-12..=244).contains(&item.x))
    }

    /// Apply input at its sample time, after resolving intervening collisions
    /// using the previous input. Repeated held samples never auto-jump.
    pub fn advance(&mut self, elapsed_ms: u64, held: bool) {
        if self.done() || elapsed_ms < u64::from(self.ms) {
            return;
        }
        let now = elapsed_ms.min(u64::from(self.course().duration)) as u32;
        for step in self.ms / STEP + 1..=now / STEP {
            self.collisions(step * STEP);
        }
        self.ms = now;
        if held && !self.held && self.lift() == 0 && !self.done() {
            self.jump = Some(Jump {
                start: now,
                released: u32::MAX,
            });
        } else if !held
            && self.held
            && let Some(jump) = &mut self.jump
        {
            jump.released = jump.released.min(now);
        }
        self.held = held;
    }

    fn collisions(&mut self, ms: u32) {
        let lift = self.jump.as_ref().map_or(0, |jump| jump.lift(ms));
        for i in 0..self.course().shapes.len() {
            let beat = self.beats[i];
            let t = ms as i32 - i32::from(beat.at);
            if t < -280 {
                break;
            }
            if t > 280 || !beat.visible {
                continue;
            }
            if t == 0 && beat.shape != Cache {
                if lift < 13 {
                    self.bumps += 1;
                    self.combo = 0;
                    self.hit = Some((Kind::Log, ms));
                } else if let Some(next) = self.beats.get_mut(i + 1)
                    && next.shape == Cache
                {
                    next.visible = true;
                }
            }
            // Allow 100 ms on either side of the body center. Keep missed
            // fruit scrolling offscreen instead of popping out of existence.
            for (j, &(offset, y)) in beat.shape.fruit().iter().enumerate() {
                let delta = t - offset;
                if beat.picked & (1 << j) != 0 || delta.abs() > 100 {
                    continue;
                }
                if (145 - lift - y).abs() <= 18 {
                    self.beats[i].picked |= 1 << j;
                    self.caught += 1;
                    self.combo += 1;
                    self.best_combo = self.best_combo.max(self.combo);
                    self.hit = Some((Kind::Fruit, ms));
                } else if delta == 100 {
                    self.combo = 0;
                }
            }
        }
    }

    /// Sample the same button levels a player might use, for watch demos.
    pub fn demo_hold(&self) -> bool {
        self.beats.iter().any(|beat| {
            let lead = i32::from(beat.at) - self.ms as i32;
            match beat.shape {
                Hop => (100..=340).contains(&lead) && !self.held && self.lift() == 0,
                High => (100..=490).contains(&lead),
                Cache => false,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_and_hold_change_the_arc_without_automatic_repeat() {
        for (release, peak, height) in [(50, 270, 36), (160, 350, 52), (260, 450, 71)] {
            let mut trail = Trail::new(0, 7);
            trail.advance(0, true);
            trail.advance(release, false);
            trail.advance(peak, false);
            assert_eq!(trail.lift(), height);
            trail.advance(900, false);
            assert_eq!(trail.lift(), 0);
        }
        let mut held = Trail::new(0, 7);
        for ms in (0..2000).step_by(20) {
            held.advance(ms, true);
        }
        assert_eq!(held.lift(), 0);
        assert_eq!(held.bumps, 1);
    }

    #[test]
    fn missed_logs_never_end_the_run_or_reveal_free_fruit() {
        for (region, seconds, logs, fruit, distance) in [
            (0, 18, 8, 28, 2016),
            (1, 20, 11, 36, 2760),
            (2, 22, 14, 48, 3608),
        ] {
            let mut trail = Trail::new(region, 5);
            assert_eq!(trail.progress(), 0);
            trail.advance(1900, false);
            assert!(trail.items().any(|item| item
                == Item {
                    x: 77,
                    y: 156,
                    kind: Kind::Log
                }));
            trail.advance(2001, false);
            assert_eq!(trail.hit(), Some((Kind::Log, 101)));
            trail.advance(1000, true);
            assert_eq!(trail.hit(), Some((Kind::Log, 101)));
            trail.advance(2220, false);
            assert_eq!(trail.hit(), None);

            let mut idle = Trail::new(region, 5);
            idle.advance(seconds * 1000 - 1, false);
            assert!(!idle.done());
            idle.advance(u64::MAX, true);
            assert!(idle.done());
            assert_eq!((idle.progress(), idle.distance()), (100, distance));
            assert_eq!((idle.bumps, idle.caught, idle.goal()), (logs, 0, fruit));
        }
    }

    #[test]
    fn clearing_the_log_reveals_a_low_string_that_rewards_staying_grounded() {
        for (clear, leap_again, expected) in [(false, false, 0), (true, false, 5), (true, true, 2)]
        {
            let mut trail = Trail::new(0, 23);
            let log = u64::from(trail.beats[1].at);
            let cache = u64::from(trail.beats[2].at);
            trail.advance(log - 270, clear);
            trail.advance(log - 200, false);
            trail.advance(cache - 450, leap_again);
            let low = trail.items().filter(|item| item.y == 150).count();
            assert_eq!(low, if clear { 3 } else { 0 });
            trail.advance(cache + 300, false);
            assert_eq!(trail.caught, expected);
            assert_eq!(trail.best_combo, expected);
            if clear && !leap_again {
                assert_eq!(trail.hit(), Some((Kind::Fruit, 240)));
            }
        }
    }

    #[test]
    fn scripted_taps_and_holds_win_with_identical_results_after_skipped_frames() {
        for region in 0..3 {
            let mut sparse = Trail::new(region, 42);
            let mut dense = Trail::new(region, 42);
            for beat in sparse.beats {
                let (lead, duration) = match beat.shape {
                    Hop if beat.at != 0 => (270, 50),
                    High => (450, 320),
                    _ => continue,
                };
                let press = u64::from(beat.at) - lead;
                for (ms, held) in [(press, true), (press + duration, false)] {
                    while u64::from(dense.ms) + 17 < ms {
                        dense.advance(u64::from(dense.ms) + 17, !held);
                    }
                    dense.advance(ms, held);
                    sparse.advance(ms, held);
                    assert_eq!(dense.lift(), sparse.lift());
                    assert_eq!(dense.hit(), sparse.hit());
                    assert!(dense.items().eq(sparse.items()));
                    assert_eq!((dense.caught, dense.combo), (sparse.caught, sparse.combo));
                }
            }
            sparse.advance(u64::MAX, false);
            assert_eq!(sparse.bumps, 0);
            assert_eq!(sparse.best_combo, sparse.goal());
        }
    }

    #[test]
    fn the_demo_can_collect_every_fruit_at_irregular_intervals() {
        for region in 0..3 {
            for seed in (0..32).chain([u32::MAX]) {
                let mut trail = Trail::new(region, seed);
                let mut now = 0;
                for step in [17, 34, 83, 13, 49, 27].into_iter().cycle() {
                    now += step;
                    trail.advance(now, trail.demo_hold());
                    if trail.done() {
                        break;
                    }
                }
                assert_eq!(
                    (trail.caught, trail.bumps),
                    (trail.goal(), 0),
                    "region {region}, seed {seed}"
                );
            }
        }
    }
}
