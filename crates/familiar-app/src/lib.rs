#![no_std]
#![forbid(unsafe_code)]

//! The watch and host previews share the same input, simulation and drawing code.
//! Pass elapsed milliseconds since boot to [`Session::update`]. Call [`Screen::render`]
//! when a frame is due. Skipping a frame leaves the care clock running.
//!
//! A tap takes effect when the finger lifts. A second render of the same state
//! has no changed windows to transfer.
//!
//! ```
//! use familiar_app::{Screen, Session};
//! use familiar_core::CareAction;
//!
//! let mut session = Session::new(7);
//! let mut screen = Screen::BLANK;
//! let center = (116, 116);
//! assert_eq!(session.update(0, false, false, Some(center)), None);
//! assert_eq!(session.update(80, false, false, None), Some(CareAction::Pet));
//! assert_eq!(session.pet().bond, 3);
//! assert_eq!(screen.render(&session).count(), 1);
//! assert_eq!(screen.render(&session).count(), 0);
//! ```

mod ambient;
mod animation;
mod arcade;
mod calendar;
mod companionship;
mod critters;
mod details;
mod friends;
mod garden;
mod hud;
mod input;
mod landscape;
mod mind;
mod movement;
mod nest;
mod outdoors;
mod outing;
mod palette;
mod play;
pub mod save;
mod scene;
mod seek;
mod starcatch;
mod trail;
mod treats;
mod tricks;
mod voice;
mod wardrobe;

pub use familiar_core::Species;
use familiar_core::{CareAction, Pet, checkpoint};
pub use familiar_power::{Display, Supply};
pub use hud::recovery_pixel;
use input::{Command, Controls, Label};
pub use nest::Link;
use play::Selection;
pub use scene::{DEPTH_PIXELS, FRAME_PIXELS, Screen};
pub use voice::Speech;

const TICK_MS: u64 = checkpoint::TICK_MS as u64;

/// Care and animation state for one boot.
pub struct Session {
    pet: Pet,
    mind: mind::Mind,
    tricks: tricks::Tricks,
    controls: Controls,
    now_ms: u64,
    tick_ms: u32,
    hatch_hold: Option<u64>,
    last_activity: u64,
    touch: Option<(u16, u16)>,
    reaction: Option<(CareAction, u64)>,
    motion: animation::Motion,
    movement: movement::Movement,
    calendar: calendar::Calendar,
    nest: nest::Nest,
    companion: companionship::Companion,
    play: play::Play,
}

impl Session {
    /// Start with a hatched baby, ready for care.
    pub fn new(seed: u32) -> Self {
        let mut pet = Pet::new(seed);
        pet.hatch();
        Self::resume(pet, 0)
    }

    fn resume(pet: Pet, tick_ms: u32) -> Self {
        Self {
            pet,
            mind: mind::Mind::default(),
            tricks: tricks::Tricks::default(),
            controls: Controls::default(),
            now_ms: 0,
            tick_ms,
            hatch_hold: None,
            last_activity: 0,
            touch: None,
            reaction: None,
            motion: animation::Motion::start(&pet),
            movement: movement::Movement::default(),
            calendar: calendar::Calendar::default(),
            nest: nest::Nest::default(),
            companion: companionship::Companion::default(),
            play: play::Play::default(),
        }
    }

    /// Outfit being previewed in the wardrobe, including locked looks.
    /// Returns `None` on the Pets tab.
    pub fn preview(&self) -> Option<u8> {
        match self.wardrobe_selection() {
            Some(Selection::Outfit(id)) => Some(id),
            _ => None,
        }
    }

    /// Equipped accessory, or the outfit currently being tried on.
    pub fn outfit(&self) -> u8 {
        self.preview().unwrap_or(self.pet.progress.outfit)
    }

    /// Species on screen, including a wardrobe preview. [`Self::pet`] keeps
    /// the confirmed species until the player chooses the preview.
    pub fn species(&self) -> Species {
        match self.wardrobe_selection() {
            Some(Selection::Pet(species)) => species,
            _ => self.pet.species,
        }
    }

    /// Whether the pet is in a live Starcatch round.
    pub fn playing(&self) -> bool {
        matches!(self.play.mode, play::Mode::Starcatch(_))
    }

    /// Whether the Starcatch results are on screen.
    pub fn results(&self) -> bool {
        matches!(self.play.mode, play::Mode::StarcatchResults(_))
    }

    /// Nearest visible prize lane, from left (0) to right (2).
    /// Used to drive deterministic host and on-device playthroughs.
    pub fn next_lane(&self) -> Option<u8> {
        let play::Mode::Starcatch(round) = &self.play.mode else {
            return None;
        };
        round
            .items()
            .find(|i| i.kind != starcatch::Kind::Thorn)
            .map(|i| ((i.x - 56) / 60) as u8)
    }

    /// The pet after the last input sample.
    pub fn pet(&self) -> &Pet {
        &self.pet
    }

    /// The stage and heart open a read-only view for six seconds.
    pub fn showing_details(&self) -> bool {
        self.play.home() && self.pet.alive && self.controls.showing_details(self.now_ms)
    }

    /// Feed one fresh accelerometer sample in milli-g just after [`Self::update`].
    /// Returns true for an accepted pickup. The display brightens even when
    /// the pet is sleeping. Movement never grants care or changes a save.
    pub fn sample_acceleration(&mut self, mg: [i16; 3]) -> bool {
        if self.companion_sample(mg) {
            return false;
        }
        if self.playing() {
            self.tilt(mg);
            return false;
        }
        if !self.play.home()
            || self.nest.open
            || !self.movement.sample(self.now_ms, mg)
            || self.showing_details()
            || self.now_ms - self.last_activity < 1_200
        {
            return false;
        }
        self.nest.resting = false;
        self.last_activity = self.now_ms;
        if self.pet.alive && !self.pet.asleep {
            self.motion.greet(self.now_ms);
            self.greet_player();
        }
        true
    }

    /// Abandon a lost contact without treating it as a tap. Buttons stay active.
    ///
    /// For a missed sample, keep passing the last known contact to [`Self::update`].
    /// If touch tracking fails, call this before passing `None` to resume button-only input.
    pub fn cancel_touch(&mut self) {
        self.touch = None;
        self.controls.cancel_touch();
        self.nest.cancel();
        match &mut self.play.mode {
            play::Mode::Outing(outing::Page::Picnic(basket)) => basket.drag = None,
            play::Mode::Closet(closet) => closet.cancel_touch(),
            _ => {}
        }
    }

    /// Advance to `now_ms` since boot, then sample pressed buttons and one
    /// contact on the 233×233 grid. Pass `None` when the finger lifts.
    /// Earlier timestamps leave the clock unchanged.
    ///
    /// Returns a care action when it takes effect. A jump counts on release.
    /// Starting a game returns `None` and a successful finish awards play once.
    pub fn update(
        &mut self,
        now_ms: u64,
        a: bool,
        b: bool,
        touch: Option<(u16, u16)>,
    ) -> Option<CareAction> {
        let before = self.pet;
        self.advance_clock(now_ms.max(self.now_ms));
        let action = self.handle_input(a, b, touch);
        if self.pet != before {
            self.play.visit.notice(&before, &self.pet);
        }
        if self.play.home()
            && self.pet.alive
            && !self.pet.asleep
            && !self.nest.open
            && !self.companion_active()
            && self.display().0 != Display::Off
        {
            self.play.visit.enter_home(self.now_ms);
        }
        self.update_calendar(before.age_ticks);
        self.update_mind();
        self.update_dance();
        action
    }

    fn advance_clock(&mut self, now_ms: u64) {
        let elapsed = (now_ms - self.now_ms).saturating_add(u64::from(self.tick_ms));
        let ticks = elapsed / TICK_MS;
        self.tick_ms = (elapsed % TICK_MS) as u32;
        self.pet.advance(ticks.min(u64::from(u32::MAX)) as u32);
        self.motion
            .advance(self.now_ms, now_ms, self.touch, &self.pet);
        self.now_ms = now_ms;
    }

    fn handle_input(&mut self, a: bool, b: bool, touch: Option<(u16, u16)>) -> Option<CareAction> {
        if a || b || touch.is_some() {
            self.nest.resting = false;
            self.last_activity = self.now_ms;
        }
        if self.companion_input(a, b, touch) {
            return None;
        }
        if self.nest.open && self.pet.alive {
            self.touch = None;
            self.nest_input(a, b, touch);
            return None;
        }
        if self.nest.open {
            self.nest.close();
        }
        self.touch = if self.play.home() { touch } else { None };
        if !self.pet.alive {
            self.check_hatch_hold(a && b && touch.is_none());
            return None;
        }
        if !self.play.home() {
            return self.play_input(a, b, touch);
        }

        let visitor = garden::touching_visitor(self);
        match self.controls.update(self.now_ms, a, b, touch, visitor)? {
            Command::Select(label) => self.select_label(label),
            Command::StartStarcatch => {
                if self.pet.asleep {
                    self.pet.wake();
                }
                self.start_starcatch(false);
            }
            Command::Care(action) => {
                self.care_for_pet(action);
                return Some(action);
            }
        }
        None
    }

    fn select_label(&mut self, label: Label) {
        match label {
            Label::Trails => self.explore(),
            Label::Picnic => {
                self.open_outing(outing::Page::Picnic(outing::Basket::default()), false)
            }
            Label::Prompt => self.prompt_tapped(),
            Label::Talk => self.open_talk(),
            Label::Nest => {
                self.nest.open = true;
                self.controls.consume();
            }
            Label::Closet => self.open_closet(self.pet.progress.outfit, false),
            Label::Friends if !self.pet.asleep => {
                self.album(self.play.visit.guest(&self.pet), false)
            }
            Label::Friends => {}
            Label::Details => self.controls.show_details(self.now_ms),
        }
    }

    fn care_for_pet(&mut self, action: CareAction) {
        self.play.hint_until = 0;
        if self.pet.asleep {
            self.pet.wake();
            if action == CareAction::Rest {
                self.reaction = None;
                return;
            }
        }
        use familiar_mind::Context;
        self.experience(match action {
            CareAction::Pet => Context::Cuddle,
            CareAction::Feed => Context::Snack,
            CareAction::Clean => Context::Wash,
            CareAction::Play => Context::Hop,
            CareAction::Rest => Context::Sleep,
        });
        self.reward(action, 0, 0);
        self.pet.apply(action);
        self.motion.respond(self.now_ms, action, self.feedback());
        self.reaction = Some((action, self.now_ms));
    }

    fn check_hatch_hold(&mut self, holding_both: bool) {
        if !self.play.home() {
            self.play = play::Play::default();
        }
        if !holding_both {
            self.hatch_hold = None;
            return;
        }
        let since = self.hatch_hold.get_or_insert(self.now_ms);
        if self.now_ms - *since < 3000 {
            return;
        }

        // Preserve the boot clock. Consume the chord until both keys are up
        // so the gesture cannot put the baby straight back to sleep.
        let next_seed = self
            .pet
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        *self = Self {
            now_ms: self.now_ms,
            last_activity: self.now_ms,
            nest: core::mem::take(&mut self.nest).reset_pet(),
            ..Self::new(next_seed)
        };
        self.controls.consume();
    }

    fn feedback(&self) -> Option<(CareAction, u64)> {
        let (action, start) = self.reaction?;
        let elapsed = self.now_ms - start;
        (elapsed < 1000).then_some((action, elapsed))
    }

    /// Whether brightness has fallen to the dim or screen-off state.
    pub fn dimmed(&self) -> bool {
        matches!(self.display().0, Display::Dim | Display::Off)
    }

    /// Render cadence while the panel is on. Use [`Self::display`] to
    /// distinguish a sleeping panel from an active one.
    pub fn scans_per_frame(&self) -> u8 {
        self.display().0.scans().unwrap_or(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn_after_rest(session: &mut Session, start: u64) -> bool {
        for ms in (start..start + 1_440).step_by(40) {
            session.update(ms, false, false, None);
            let sample = if ms < start + 1_240 {
                [0, 0, 1000]
            } else {
                [800, 0, 600]
            };
            assert!(!session.sample_acceleration(sample));
        }
        session.update(start + 1_440, false, false, None);
        session.sample_acceleration([800, 0, 600])
    }

    #[test]
    fn a_pickup_brightens_the_screen_without_care_or_waking_a_sleeping_pet() {
        for sleeping in [false, true] {
            let mut session = Session::new(6);
            session.update(0, false, sleeping, None);
            session.update(700, false, false, None);
            assert_eq!(session.pet.asleep, sleeping);
            let before = session.pet;
            session.update(31_000, false, false, None);
            assert!(session.dimmed());
            assert!(turn_after_rest(&mut session, 31_000));
            assert!(!session.dimmed());
            assert_eq!(session.pet, before);
            session.update(62_440, false, false, None);
            assert!(session.dimmed());
        }
    }

    #[test]
    fn inspecting_the_pet_or_holding_a_button_takes_priority_over_movement() {
        let mut session = Session::new(7);
        session.update(0, false, false, Some((120, 205)));
        session.update(100, false, false, None);
        let previous_activity = session.last_activity;
        assert!(!turn_after_rest(&mut session, 200));
        assert!(session.showing_details());
        assert_eq!(session.last_activity, previous_activity);
        let mut session = Session::new(7);
        for ms in (0..=1_600).step_by(40) {
            session.update(ms, ms >= 1400, false, None);
            let sample = if ms < 1240 {
                [0, 0, 1000]
            } else {
                [800, 0, 600]
            };
            assert!(!session.sample_acceleration(sample));
        }
        assert_eq!(
            session.update(1640, false, false, None),
            Some(CareAction::Feed)
        );
    }

    #[test]
    fn idle_cadence_steps_down_until_the_first_input_sample() {
        let mut session = Session::new(7);
        for (ms, a, touch, scans) in [
            (29_999, false, None, 2),
            (30_000, false, None, 4),
            (30_017, false, Some((116, 116)), 1),
            (30_034, false, None, 1),
            (60_017, false, None, 4),
            (60_034, true, None, 1),
        ] {
            session.update(ms, a, false, touch);
            assert_eq!(session.scans_per_frame(), scans);
        }
        assert_eq!(session.pet().bond, 3);
    }

    #[test]
    fn irregular_polling_preserves_tick_remainders() {
        let mut session = Session::new(7);
        for now in [
            TICK_MS - 1,
            TICK_MS + 1,
            TICK_MS + 2,
            3 * TICK_MS - 1,
            3 * TICK_MS,
        ] {
            session.update(now, false, false, None);
            assert_eq!(u64::from(session.pet().age_ticks), now / TICK_MS);
        }
        assert_eq!(session.pet().needs.fullness, 94);
    }

    #[test]
    fn rest_toggles_and_play_wakes_the_pet() {
        let mut session = Session::new(42);
        for (time, asleep) in [(0, true), (1000, false), (2000, true)] {
            session.update(time, false, true, None);
            session.update(time + 600, false, true, None);
            session.update(time + 650, false, false, None);
            assert_eq!(session.pet().asleep, asleep);
        }
        session.update(3000, false, false, Some((116, 140)));
        session.update(3050, false, false, Some((116, 72)));
        session.update(3100, false, false, None);
        assert!(!session.pet().asleep);
        assert_eq!(session.pet().needs.energy, 95);
    }

    #[test]
    fn missed_touch_samples_do_not_end_a_gesture() {
        let mut session = Session::new(1);
        let contact = Some((116, 116));
        for time in [0, 10, 20] {
            assert_eq!(session.update(time, false, false, contact), None);
        }
        assert_eq!(session.pet().bond, 0);
        assert_eq!(
            session.update(30, false, false, None),
            Some(CareAction::Pet)
        );
        assert_eq!(session.pet().bond, 3);
    }

    #[test]
    fn losing_touch_tracking_cancels_the_tap_and_frees_the_buttons() {
        let mut session = Session::new(1);
        for time in [0, 10, 20] {
            session.update(time, false, false, Some((193, 66)));
        }
        session.cancel_touch();
        assert_eq!(session.touch, None);
        assert_eq!(session.update(30, false, false, None), None);
        assert!(!session.pet().asleep);
        assert_eq!(session.update(40, true, false, None), None);
        assert_eq!(
            session.update(90, false, false, None),
            Some(CareAction::Feed)
        );
    }

    #[test]
    fn repeated_touch_failures_do_not_cancel_or_repeat_a_button_hold() {
        let mut session = Session::new(1);
        session.update(0, true, false, None);
        session.update(100, true, false, Some((116, 116)));
        session.cancel_touch();
        assert_eq!(
            session.update(600, true, false, None),
            Some(CareAction::Clean)
        );
        session.cancel_touch();
        assert_eq!(session.update(700, true, false, None), None);
        assert_eq!(session.update(1400, false, false, None), None);
        assert_eq!(session.pet().bond, 1);
    }

    #[test]
    fn new_fox_hatches_once_and_is_awake_after_button_release() {
        let mut session = Session::new(7);
        session.pet.apply(CareAction::Pet);
        let start = 240 * TICK_MS + 50_000;
        for elapsed in [0, 600, 2999] {
            assert_eq!(session.update(start + elapsed, true, true, None), None);
            assert!(!session.pet().alive);
        }

        assert_eq!(session.update(start + 3000, true, true, None), None);
        let baby = *session.pet();
        assert_ne!(baby.seed, 7);
        assert_eq!(baby, *Session::new(baby.seed).pet());
        assert_eq!(session.tick_ms, 0);
        for (elapsed, a, b) in [
            (3700, true, true),
            (3800, false, true),
            (3900, false, false),
        ] {
            assert_eq!(session.update(start + elapsed, a, b, None), None);
            assert_eq!(*session.pet(), baby);
        }
        session.update(start + 4000, true, false, None);
        assert_eq!(
            session.update(start + 4100, false, false, None),
            Some(CareAction::Feed)
        );
    }

    #[test]
    fn releasing_either_key_or_touching_the_screen_restarts_the_hatch_hold() {
        for (a, b, touch) in [
            (true, false, None),
            (false, true, None),
            (false, false, None),
            (true, true, Some((116, 116))),
        ] {
            let mut session = Session::new(7);
            session.pet.advance(240);
            let previous = *session.pet();
            assert!(!previous.alive);
            assert_eq!(session.update(0, true, true, None), None);
            assert_eq!(session.update(2999, a, b, touch), None);
            assert_eq!(session.update(3000, true, true, None), None);
            assert_eq!(session.update(5999, true, true, None), None);
            assert_eq!(*session.pet(), previous);
            assert_eq!(session.update(6000, true, true, None), None);
            assert!(session.pet().alive);
        }
    }
}
