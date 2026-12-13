#![no_std]
#![forbid(unsafe_code)]

//! Deterministic, allocation-free pet simulation for Familiar.
//!
//! The simulation advances in fixed ticks so the same state machine can run on
//! the ESP32-S3 and in host tests. Care actions are explicit and observable.

#[cfg(test)]
extern crate std;

pub mod checkpoint;

/// Maximum value for a care meter.
pub const NEED_MAX: u8 = 100;
/// A meter below this threshold is considered unmet.
pub const NEED_OK: u8 = 35;
/// A healthy, awake pet is happy after hatching when every meter reaches this value.
pub const HAPPY_THRESHOLD: u8 = 70;
/// Simulation tick length in minutes.
pub const TICK_MINUTES: u8 = 10;

/// Egg incubation ends after this many ticks.
pub const HATCH_TICKS: u32 = 12;
/// Baby stage ends after this many ticks.
pub const BABY_TICKS: u32 = 24;
/// Child stage ends after this many ticks.
pub const CHILD_TICKS: u32 = 48;
/// Adult stage begins at this age in ticks.
pub const ADULT_TICKS: u32 = 192;

/// Playable species. The numeric IDs are part of the checkpoint format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Species {
    Fox = 0,
    Kitten = 1,
}

impl Species {
    /// All playable species in checkpoint ID order.
    pub const ALL: [Self; 2] = [Self::Fox, Self::Kitten];
}

/// Life stages in hatch-to-adult order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LifeStage {
    Egg,
    Baby,
    Child,
    Teen,
    Adult,
}

/// Temperament fixed at hatch time by the pet's seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Temperament {
    Shy,
    Affectionate,
    Playful,
}

/// Mood derived from needs, health, and sleep state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Happy,
    Content,
    Hungry,
    Sleepy,
    Dirty,
    Sick,
    Sad,
}

/// An action that changes the pet's needs. The app maps gestures and game
/// outcomes to these actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CareAction {
    Feed,
    Clean,
    Play,
    Rest,
    Pet,
}

/// The four care meters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub fullness: u8,
    pub energy: u8,
    pub hygiene: u8,
    pub joy: u8,
}

impl Needs {
    /// Creates a meter set without clamping; call [`Needs::clamp`] when needed.
    pub const fn new(fullness: u8, energy: u8, hygiene: u8, joy: u8) -> Self {
        Self {
            fullness,
            energy,
            hygiene,
            joy,
        }
    }

    /// All meters full.
    pub const fn full() -> Self {
        Self::new(NEED_MAX, NEED_MAX, NEED_MAX, NEED_MAX)
    }

    /// Clamps every meter to [`NEED_MAX`].
    pub fn clamp(self) -> Self {
        Self {
            fullness: self.fullness.min(NEED_MAX),
            energy: self.energy.min(NEED_MAX),
            hygiene: self.hygiene.min(NEED_MAX),
            joy: self.joy.min(NEED_MAX),
        }
    }

    /// Applies one tick of decay, saturating at zero.
    pub fn decay(self, rates: DecayRates) -> Self {
        Self {
            fullness: self.fullness.saturating_sub(rates.fullness),
            energy: self.energy.saturating_sub(rates.energy),
            hygiene: self.hygiene.saturating_sub(rates.hygiene),
            joy: self.joy.saturating_sub(rates.joy),
        }
    }
}

/// Per-tick decay rates for each meter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecayRates {
    pub fullness: u8,
    pub energy: u8,
    pub hygiene: u8,
    pub joy: u8,
}

impl DecayRates {
    pub const fn new(fullness: u8, energy: u8, hygiene: u8, joy: u8) -> Self {
        Self {
            fullness,
            energy,
            hygiene,
            joy,
        }
    }

    /// Default awake decay: hunger and boredom decay fastest.
    pub const fn default_rates() -> Self {
        Self::new(2, 1, 1, 2)
    }

    fn during_sleep(self, age_ticks: u32) -> Self {
        // Alternate rounding on the pet's clock so an odd rate such as hygiene
        // still decays at half speed across separate calls to advance.
        let half = |rate: u8| {
            if age_ticks.is_multiple_of(2) {
                rate.div_ceil(2)
            } else {
                rate / 2
            }
        };
        Self::new(half(self.fullness), 0, half(self.hygiene), half(self.joy))
    }
}

/// Achievements and selections for one pet.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Lifetime stars earned, capped at 1023.
    pub stars: u16,
    /// Highest Starcatch score, capped at 127.
    pub best: u8,
    /// Selected outfit, in the range 0..=7.
    pub outfit: u8,
    /// Current wish, in the range 0..=7.
    pub wish: u8,
    /// Best Fox Trails medal for each region, from 0 (none) to 3.
    pub medals: [u8; 3],
}

impl Progress {
    /// Largest lifetime star count stored in a checkpoint.
    pub const MAX_STARS: u16 = 1023;
    /// Largest Starcatch score stored in a checkpoint.
    pub const MAX_BEST: u8 = 127;
}

/// A living pet state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pet {
    /// Changing species preserves the pet's age, needs and progress.
    pub species: Species,
    pub needs: Needs,
    pub mood: Mood,
    pub stage: LifeStage,
    pub temperament: Temperament,
    pub seed: u32,
    pub age_ticks: u32,
    pub bond: u16,
    pub progress: Progress,
    pub health: u8,
    pub asleep: bool,
    pub alive: bool,
}

impl Pet {
    /// Creates a fox egg with full needs and a deterministic temperament.
    pub const fn new(seed: u32) -> Self {
        let temperament = match seed % 3 {
            0 => Temperament::Shy,
            1 => Temperament::Affectionate,
            _ => Temperament::Playful,
        };

        Self {
            species: Species::Fox,
            needs: Needs::full(),
            mood: Mood::Content,
            stage: LifeStage::Egg,
            temperament,
            seed,
            age_ticks: 0,
            bond: 0,
            progress: Progress {
                stars: 0,
                best: 0,
                outfit: 0,
                wish: 0,
                medals: [0; 3],
            },
            health: NEED_MAX,
            asleep: false,
            alive: true,
        }
    }

    /// Hatches an egg immediately, preserving its age and later growth milestones.
    pub fn hatch(&mut self) {
        if self.alive && self.stage == LifeStage::Egg {
            self.stage = LifeStage::Baby;
            self.refresh_mood();
        }
    }

    /// Advances the pet by `ticks` simulation ticks.
    ///
    /// Incubation counts toward age. Needs start decaying on the first tick
    /// after hatching. Batching ticks has the same effect as advancing one at
    /// a time, including stopping at the tick of death.
    pub fn advance(&mut self, ticks: u32) {
        if !self.alive || ticks == 0 {
            return;
        }

        let rates = DecayRates::default_rates();
        for _ in 0..ticks {
            let incubating = self.stage == LifeStage::Egg;
            self.age_ticks = self.age_ticks.saturating_add(1);
            // An early hatch can put the pet ahead of its age-based stage.
            self.stage = self.stage.max(stage_for_age(self.age_ticks));
            if incubating {
                continue;
            }

            if self.asleep {
                self.needs = self.needs.decay(rates.during_sleep(self.age_ticks));
                self.needs.energy = self.needs.energy.saturating_add(3).min(NEED_MAX);
            } else {
                self.needs = self.needs.decay(rates);
            }

            self.health = self.next_health();
            if self.health == 0 {
                self.alive = false;
                self.asleep = false;
                break;
            }
        }

        self.refresh_mood();
    }

    /// Applies a care action. Eggs and dead pets ignore care. Rest grants its
    /// initial energy and joy only when the pet first falls asleep.
    pub fn apply(&mut self, action: CareAction) {
        if !self.alive || self.stage == LifeStage::Egg {
            return;
        }

        match action {
            CareAction::Feed => {
                self.needs.fullness = self.needs.fullness.saturating_add(30).min(NEED_MAX);
                self.health = self.health.saturating_add(2).min(NEED_MAX);
                self.bond = self.bond.saturating_add(1);
            }
            CareAction::Clean => {
                self.needs.hygiene = self.needs.hygiene.saturating_add(35).min(NEED_MAX);
                self.bond = self.bond.saturating_add(1);
            }
            CareAction::Play => {
                self.needs.joy = self.needs.joy.saturating_add(30).min(NEED_MAX);
                self.needs.energy = self.needs.energy.saturating_sub(5);
                self.bond = self.bond.saturating_add(2);
            }
            CareAction::Rest => {
                if self.asleep {
                    return;
                }
                self.asleep = true;
                self.needs.energy = self.needs.energy.saturating_add(20).min(NEED_MAX);
                self.needs.joy = self.needs.joy.saturating_add(5).min(NEED_MAX);
            }
            CareAction::Pet => {
                self.needs.joy = self.needs.joy.saturating_add(10).min(NEED_MAX);
                self.bond = self.bond.saturating_add(3);
            }
        }

        self.refresh_mood();
    }

    /// Wakes the pet from sleep.
    pub fn wake(&mut self) {
        self.asleep = false;
        self.refresh_mood();
    }

    /// Recomputes mood from the current state.
    pub fn refresh_mood(&mut self) {
        if !self.alive {
            self.mood = Mood::Sad;
            return;
        }

        if self.stage == LifeStage::Egg {
            self.mood = Mood::Content;
            return;
        }

        if self.asleep {
            self.mood = Mood::Sleepy;
            return;
        }

        if self.health < NEED_OK {
            self.mood = Mood::Sick;
            return;
        }

        if self.needs.fullness < NEED_OK {
            self.mood = Mood::Hungry;
            return;
        }

        if self.needs.hygiene < NEED_OK {
            self.mood = Mood::Dirty;
            return;
        }

        if self.needs.energy < NEED_OK {
            self.mood = Mood::Sleepy;
            return;
        }

        if self.needs.joy < NEED_OK {
            self.mood = Mood::Sad;
            return;
        }

        if self.needs.fullness >= HAPPY_THRESHOLD
            && self.needs.energy >= HAPPY_THRESHOLD
            && self.needs.hygiene >= HAPPY_THRESHOLD
            && self.needs.joy >= HAPPY_THRESHOLD
        {
            self.mood = Mood::Happy;
        } else {
            self.mood = Mood::Content;
        }
    }

    fn next_health(&self) -> u8 {
        let needs = self.needs;
        if needs.fullness < 10 || needs.energy < 10 || needs.hygiene < 10 || needs.joy < 10 {
            self.health.saturating_sub(1)
        } else if needs.fullness >= 50
            && needs.energy >= 50
            && needs.hygiene >= 50
            && needs.joy >= 50
        {
            self.health.saturating_add(1).min(NEED_MAX)
        } else {
            self.health
        }
    }
}

fn stage_for_age(age_ticks: u32) -> LifeStage {
    if age_ticks < HATCH_TICKS {
        LifeStage::Egg
    } else if age_ticks < BABY_TICKS {
        LifeStage::Baby
    } else if age_ticks < CHILD_TICKS {
        LifeStage::Child
    } else if age_ticks < ADULT_TICKS {
        LifeStage::Teen
    } else {
        LifeStage::Adult
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_clamps_at_zero() {
        let needs = Needs::new(1, 1, 1, 1);
        let decayed = needs.decay(DecayRates::default_rates());
        assert_eq!(decayed, Needs::new(0, 0, 0, 0));
    }

    #[test]
    fn egg_hatches_after_incubation() {
        let mut pet = Pet::new(1);
        assert_eq!(pet.stage, LifeStage::Egg);
        pet.advance(HATCH_TICKS - 1);
        assert_eq!(pet.stage, LifeStage::Egg);
        assert_eq!(pet.mood, Mood::Content);
        pet.advance(1);
        assert_eq!(pet.stage, LifeStage::Baby);
        assert_eq!(pet.needs, Needs::full());
        assert_eq!(pet.mood, Mood::Happy);
        pet.advance(1);
        assert_eq!(pet.needs, Needs::new(98, 99, 99, 98));
    }

    #[test]
    fn early_hatch_keeps_elapsed_age_and_allows_care() {
        let mut pet = Pet::new(1);
        pet.hatch();
        assert_eq!(pet.mood, Mood::Happy);
        pet.advance(1);
        assert_eq!(pet.stage, LifeStage::Baby);
        assert_eq!(pet.age_ticks, 1);
        pet.apply(CareAction::Feed);
        assert_eq!(pet.needs.fullness, NEED_MAX);
        assert_eq!(pet.bond, 1);
    }

    #[test]
    fn regular_care_keeps_the_pet_alive_through_adulthood() {
        let mut pet = Pet::new(1);
        pet.advance(HATCH_TICKS);
        for (age, stage) in [
            (BABY_TICKS, LifeStage::Child),
            (CHILD_TICKS, LifeStage::Teen),
            (ADULT_TICKS, LifeStage::Adult),
        ] {
            let previous = pet.stage;
            for tick in pet.age_ticks..age {
                assert_eq!(pet.stage, previous);
                if tick.is_multiple_of(12) {
                    pet.apply(CareAction::Feed);
                    pet.apply(CareAction::Clean);
                    pet.apply(CareAction::Play);
                    pet.apply(CareAction::Rest);
                } else if pet.asleep {
                    pet.wake();
                }
                pet.advance(1);
                assert!(pet.alive);
            }
            assert_eq!(pet.stage, stage);
        }
    }

    #[test]
    fn hunger_drives_mood() {
        let mut pet = Pet::new(0);
        pet.hatch();
        pet.needs.fullness = 10;
        pet.refresh_mood();
        assert_eq!(pet.mood, Mood::Hungry);
    }

    #[test]
    fn feeding_raises_fullness_and_bond() {
        let mut pet = Pet::new(0);
        pet.hatch();
        pet.needs.fullness = 10;
        let bond_before = pet.bond;
        pet.apply(CareAction::Feed);
        assert_eq!(pet.needs.fullness, 40);
        assert!(pet.bond > bond_before);
    }

    #[test]
    fn sleep_restores_energy() {
        let mut pet = Pet::new(0);
        pet.hatch();
        pet.needs.energy = 10;
        pet.asleep = true;
        pet.advance(2);
        assert_eq!(pet.needs.energy, 16);
        assert_eq!(pet.mood, Mood::Sleepy);
    }

    #[test]
    fn an_overnight_rest_halves_decay_and_repeated_rest_has_no_bonus() {
        let mut pet = Pet::new(1);
        pet.hatch();
        pet.needs.energy = 10;
        pet.needs.joy = 80;
        pet.apply(CareAction::Rest);
        let resting = pet;
        pet.apply(CareAction::Rest);
        assert_eq!(pet, resting);
        for _ in 0..54 {
            pet.advance(1);
        }
        assert_eq!(pet.needs, Needs::new(46, 100, 73, 31));
        assert_eq!(pet.mood, Mood::Sleepy);
        pet.wake();
        assert_eq!(pet.mood, Mood::Sad);
    }

    #[test]
    fn catching_up_matches_individual_ticks_even_after_death() {
        let egg = Pet::new(0);
        let mut awake = egg;
        awake.hatch();
        let mut sleeping = awake;
        sleeping.apply(CareAction::Rest);
        for start in [egg, awake, sleeping] {
            let mut stepped = start;
            for ticks in 0..=240 {
                let mut batched = start;
                batched.advance(ticks);
                assert_eq!(batched, stepped, "after {ticks} ticks");
                stepped.advance(1);
            }
            assert!(!stepped.alive);
        }
    }

    #[test]
    fn neglect_can_end_life() {
        let mut pet = Pet::new(0);
        pet.hatch();
        pet.needs = Needs::new(0, 0, 0, 0);
        pet.health = 1;
        pet.advance(u32::MAX);
        assert!(!pet.alive);
        assert_eq!(pet.mood, Mood::Sad);
        assert_eq!(pet.age_ticks, 1);
        assert_eq!(pet.stage, LifeStage::Baby);
        let end = pet;
        pet.apply(CareAction::Feed);
        pet.wake();
        pet.hatch();
        pet.advance(100);
        assert_eq!(pet, end);
    }

    #[test]
    fn seed_determines_temperament() {
        assert_eq!(Pet::new(6).temperament, Temperament::Shy);
        assert_eq!(Pet::new(7).temperament, Temperament::Affectionate);
        assert_eq!(Pet::new(8).temperament, Temperament::Playful);
    }

    #[test]
    fn egg_ignores_care() {
        let mut pet = Pet::new(0);
        let before = pet.needs;
        pet.apply(CareAction::Feed);
        assert_eq!(pet.needs, before);
        assert_eq!(pet.bond, 0);
    }
}
