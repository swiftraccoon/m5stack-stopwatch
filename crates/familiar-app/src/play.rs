//! Home, wardrobe and arcade transitions. Rewards belong to the pet.
//! A partial round and unconfirmed wardrobe previews last only for this boot.

mod closet;

pub(super) use closet::Selection;

use familiar_core::{CareAction, NEED_OK, Pet, Progress, Temperament};

use crate::{Session, starcatch::Round};

pub(super) const COSTS: [u16; 8] = [0, 6, 22, 50, 95, 155, 240, 360];

pub(super) fn name(seed: u32) -> &'static str {
    [
        "PIP", "NORI", "TARO", "BEAN", "LUNA", "KIKO", "REM", "MISO", "MAY", "SOL", "JUN", "BEE",
        "PLUM", "MOMO", "WISP", "FINN",
    ][(seed as usize) & 15]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Hug,
    Snack,
    Wash,
    Hop,
    Nap,
    Run,
    Find,
    Catch(u8),
}

impl Wish {
    pub fn current(pet: &Pet) -> Self {
        use Wish::*;
        // Ask for help with the lowest meter before offering a challenge.
        // Health recovers through the same four actions.
        let n = pet.needs;
        if let Some((_, need)) = [
            (n.fullness, Snack),
            (n.hygiene, Wash),
            (n.energy, Nap),
            (n.joy, Hug),
        ]
        .into_iter()
        .filter(|(level, _)| *level < NEED_OK)
        .min_by_key(|(level, _)| *level)
        {
            return need;
        }
        match pet.progress.wish {
            0 if pet.progress.stars == 0 => Hug,
            0 => match pet.temperament {
                Temperament::Affectionate => Hug,
                Temperament::Playful => Hop,
                Temperament::Shy => Snack,
            },
            1 => Catch(3),
            2 => Snack,
            3 => Wash,
            4 => Find,
            5 => Run,
            6 => Hop,
            7 if pet.progress.best >= 30 => Catch(6),
            _ => Hug,
        }
    }

    fn met(self, action: CareAction, caught: u8) -> bool {
        match self {
            Self::Run | Self::Find => false,
            Self::Hug => action == CareAction::Pet,
            Self::Snack => action == CareAction::Feed,
            Self::Wash => action == CareAction::Clean,
            Self::Nap => action == CareAction::Rest,
            Self::Hop => action == CareAction::Play && caught == 0,
            Self::Catch(required) => caught >= required,
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Run => "TAP MOUNTAIN",
            Self::Find => "TAP FRIENDS",
            Self::Hug => "STROKE MY HEAD",
            Self::Snack => "TAP THE APPLE",
            Self::Wash => "TAP THE DROP",
            Self::Nap => "TAP THE MOON",
            Self::Hop => "SWIPE UP ON ME",
            Self::Catch(_) => "TAP THE BALL",
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Self::Run => "TRAIL RUN",
            Self::Find => "FIND ME",
            Self::Hug => "PET ME",
            Self::Snack => "SNACK PLEASE",
            Self::Wash => "BATH TIME",
            Self::Hop => "SWIPE UP",
            Self::Nap => "NAP TIME",
            Self::Catch(3) => "CATCH 3",
            Self::Catch(_) => "CATCH 6",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Results {
    pub score: u8,
    pub best_combo: u8,
    pub earned: u16,
    pub record: bool,
    pub unlock: Option<u8>,
    pub wish: bool,
}

#[derive(Default)]
pub(super) enum Mode {
    #[default]
    Home,
    Starcatch(Round),
    StarcatchResults(Results),
    Closet(closet::Closet),
    Outing(crate::outing::Page),
    Friends(crate::friends::Page),
}

#[derive(Default)]
pub(super) struct Play {
    pub mode: Mode,
    pub visit: crate::friends::Visit,
    pub round_wish: Option<Wish>,
    pub hint_until: u64,
    pub since: u64,
    pub pressed: bool,
    pub wait_for_release: bool,
    chord: Option<u64>,
    pub reward: Option<(u64, Option<u8>, u8)>,
}

impl Play {
    pub(super) fn open(&mut self, mode: Mode, now: u64, pressed: bool) {
        self.mode = mode;
        self.round_wish = None;
        self.hint_until = 0;
        self.since = now;
        self.pressed = pressed;
        self.wait_for_release = pressed;
        self.chord = None;
        self.reward = None;
    }

    pub fn home(&self) -> bool {
        matches!(self.mode, Mode::Home)
    }
}

fn highest(stars: u16) -> u8 {
    (COSTS.partition_point(|&cost| cost <= stars) - 1) as u8
}

impl Session {
    /// Whether the player is actively steering by tilt. Only then is the
    /// extra gyroscope sample worth the power and bus time.
    pub fn wants_turn_assist(&self) -> bool {
        !self.power_saving()
            && (self.wants_balance_gyro()
                || matches!(&self.play.mode, Mode::Starcatch(round) if round.wants_turn_assist()))
    }

    /// Supply a fresh BMI270 X-axis turn rate in degrees per second before
    /// [`Self::sample_acceleration`]. Rotation alone cannot select a lane.
    pub fn turn(&mut self, dps: i16) {
        self.balance_turn(dps);
        if let Mode::Starcatch(round) = &mut self.play.mode {
            round.turn(dps);
        }
    }

    /// Feed a fresh BMI270 reading in milli-g after [`Session::update`].
    /// Starcatch learns the player's resting angle each round. Touch and
    /// buttons take priority. A tilt outside the game has no effect.
    pub fn tilt(&mut self, mg: [i16; 3]) {
        if let Mode::Starcatch(round) = &mut self.play.mode
            && !self.play.pressed
            && round.tilt(mg)
        {
            self.last_activity = self.now_ms;
        }
    }

    pub(super) fn start_starcatch(&mut self, held: bool) {
        // Vary the route even when replaying without a high score.
        let seed = self.pet.seed
            ^ (self.now_ms as u32).rotate_left(9)
            ^ u32::from(self.pet.progress.stars).wrapping_mul(0x9E37_79B5);
        self.play
            .open(Mode::Starcatch(Round::new(seed)), self.now_ms, held);
        self.reaction = None;
        self.touch = None;
        // A care tick mid-round must not move the goalposts.
        self.play.round_wish = Some(Wish::current(&self.pet));
    }

    pub(super) fn prompt_tapped(&mut self) {
        if self.pet.asleep {
            return;
        }
        if let Some((start, prize, _)) = self.play.reward
            && self.now_ms - start < 1450
        {
            self.open_closet(prize.unwrap_or(self.pet.progress.outfit), false);
            return;
        }
        if self.collect_find() || self.calendar_tapped() {
            return;
        }
        if let Some(event) = self.invitation() {
            use familiar_mind::Context;
            match event {
                Context::Walk => self.start_walk(),
                Context::Rock => self.start_rock(),
                Context::Balance => self.start_balance(),
                _ => self.start_starcatch(false),
            }
            return;
        }
        match Wish::current(&self.pet) {
            Wish::Find => self.album(self.play.visit.guest(&self.pet), false),
            Wish::Run => self.explore(),
            Wish::Catch(_) => self.start_starcatch(false),
            Wish::Hug | Wish::Snack | Wish::Wash | Wish::Hop | Wish::Nap => {
                self.play.hint_until = self.now_ms.saturating_add(2200);
            }
        }
    }

    pub(super) fn home(&mut self) {
        self.play.open(Mode::Home, self.now_ms, self.play.pressed);
        if self.play.pressed {
            self.controls.consume();
        } else {
            self.controls = crate::input::Controls::default();
        }
        self.touch = None;
    }

    /// Give a wish bonus once, only for the wish visible before this action.
    pub(super) fn reward(
        &mut self,
        action: CareAction,
        caught: u8,
        base: u16,
    ) -> (bool, Option<u8>) {
        let wish = self
            .play
            .round_wish
            .unwrap_or_else(|| Wish::current(&self.pet))
            .met(action, caught);
        let unlock = self.grant(wish, base);
        (wish, unlock)
    }

    pub(super) fn grant(&mut self, wish: bool, base: u16) -> Option<u8> {
        let progress = &mut self.pet.progress;
        let stars = progress.stars;
        let before = highest(stars);
        if wish {
            progress.wish = (progress.wish + 1) % 8;
        }
        progress.stars =
            (progress.stars + base + if wish { 3 } else { 0 }).min(Progress::MAX_STARS);
        let after = highest(progress.stars);
        let unlock = (after > before).then_some(after);
        // The first prize is an immediate makeover. Later unlocks leave
        // the owner's choice in place until explicitly worn.
        if before == 0 && after > 0 {
            progress.outfit = 1;
        }
        self.play.reward =
            (wish && base == 0).then_some((self.now_ms, unlock, (progress.stars - stars) as u8));
        unlock
    }

    fn finish_starcatch(&mut self, held: bool) -> Option<CareAction> {
        let Mode::Starcatch(ref round) = self.play.mode else {
            return None;
        };
        let (score, best_combo, caught) = (round.score, round.best_combo, round.caught);
        let stars = self.pet.progress.stars;
        let record = score > self.pet.progress.best;
        let (wish, unlock) = if caught > 0 {
            self.experience(familiar_mind::Context::Stars);
            self.pet.apply(CareAction::Play);
            self.pet.progress.best = self.pet.progress.best.max(score);
            self.reward(
                CareAction::Play,
                caught,
                u16::from(caught) + u16::from(score / 10),
            )
        } else {
            (false, None)
        };
        let earned = self.pet.progress.stars - stars;
        self.play.open(
            Mode::StarcatchResults(Results {
                score,
                best_combo,
                earned,
                record,
                unlock,
                wish,
            }),
            self.now_ms,
            held,
        );
        (caught > 0).then_some(CareAction::Play)
    }

    // Modal input never leaks into the care controls. Keep accepting a
    // sliding finger while in a round, but require fresh presses on results.
    pub(super) fn play_input(
        &mut self,
        a: bool,
        b: bool,
        touch: Option<(u16, u16)>,
    ) -> Option<CareAction> {
        let elapsed = self.now_ms - self.play.since;
        let held = a || b || touch.is_some();
        let edge = held && !self.play.pressed;
        let released = !held && self.play.pressed;
        self.play.pressed = held;
        self.play.wait_for_release &= held;
        if a && b {
            let start = self.play.chord.get_or_insert(self.now_ms);
            if self.now_ms - *start >= 600 {
                self.home();
                return None;
            }
        } else {
            self.play.chord = None;
        }
        match &mut self.play.mode {
            Mode::Home => {}
            Mode::Friends(_) => return self.friends_input(a, b, touch, edge),
            Mode::Outing(_) => return self.outing_input(a, b, touch, edge),
            Mode::Starcatch(round) => {
                if edge && touch.is_some_and(|(x, y)| x <= 86 && y < 45) {
                    self.home();
                    return None;
                }
                let lane = if self.play.wait_for_release {
                    None
                } else if let Some((x, _)) = touch {
                    Some(match x {
                        0..86 => 0,
                        86..146 => 1,
                        _ => 2,
                    })
                } else if edge && a != b {
                    Some(if a {
                        round.target().saturating_sub(1)
                    } else {
                        (round.target() + 1).min(2)
                    })
                } else {
                    None
                };
                round.advance(elapsed, lane);
                if held || released {
                    round.pause_tilt();
                }
                if round.done() {
                    return self.finish_starcatch(held);
                }
            }
            Mode::StarcatchResults(result) => {
                if elapsed >= 10_000 {
                    self.home();
                } else if edge && elapsed >= 350 && !(a && b) {
                    if let Some((_, 96..=153)) = touch {
                        let id = result.unlock.unwrap_or_else(|| {
                            let next = highest(self.pet.progress.stars) + 1;
                            if usize::from(next) < COSTS.len() {
                                next
                            } else {
                                self.pet.progress.outfit
                            }
                        });
                        self.open_closet(id, true);
                    } else if b || touch.is_some_and(|(x, _)| x >= 116) {
                        self.start_starcatch(true);
                    } else {
                        self.home();
                    }
                }
            }
            Mode::Closet(_) => self.closet_input(a, b, touch, edge),
        }
        None
    }
}

#[cfg(test)]
mod tests;
