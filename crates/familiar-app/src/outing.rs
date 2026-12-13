//! A run brings a new snack home. The medal is the unlock, so changing a
//! personal best never consumes the fruit or removes a previous choice.

use crate::{
    Session,
    play::{Mode, Wish},
    trail::Trail,
};
use familiar_core::{CareAction, Progress};

pub(super) enum Page {
    Map(u8),
    Run(Trail),
    Finish(Summary),
    Picnic(Basket),
}

#[derive(Clone, Copy)]
pub(super) struct Summary {
    pub region: u8,
    pub fruit: u8,
    pub total: u8,
    pub combo: u8,
    pub medal: u8,
    pub improved: bool,
    pub earned: u16,
    pub outfit: Option<u8>,
}

#[derive(Default)]
pub(super) struct Basket {
    pub drag: Option<(u8, (u16, u16))>,
    pub taste: Option<Bite>,
    pub locked: Option<u8>,
}

#[derive(Clone, Copy)]
pub(super) struct Bite {
    pub snack: u8,
    pub start: u64,
    pub from: (u16, u16),
    pub favorite: bool,
}

pub(super) const SERVINGS: [u16; 4] = [59, 97, 135, 173];
pub(super) const TRAY: u16 = 180;

pub(super) fn favorite(seed: u32) -> u8 {
    1 + ((seed ^ (seed >> 2) ^ (seed >> 16)) % 3) as u8
}

pub(super) fn available(progress: &Progress, region: u8) -> bool {
    region == 0 || progress.medals[usize::from(region - 1)] > 0
}

fn award(caught: u8, total: u8, bumps: u8) -> u8 {
    // A full course can hold 54 fruit. Multiplying that by five overflows u8.
    let caught = u16::from(caught);
    let total = u16::from(total);
    if caught == 0 {
        0
    } else if caught * 5 >= total * 4 && bumps == 0 {
        3
    } else if caught * 2 >= total {
        2
    } else {
        1
    }
}

fn serving((x, y): (u16, u16)) -> Option<u8> {
    if y.abs_diff(TRAY) > 21 {
        return None;
    }
    SERVINGS
        .iter()
        .position(|&cx| x.abs_diff(cx) < 19)
        .map(|i| i as u8)
}

impl Session {
    /// True while selecting or feeding a snack in the picnic view.
    pub fn picnicking(&self) -> bool {
        matches!(self.play.mode, Mode::Outing(Page::Picnic(_)))
    }

    /// Whether a trail run is active, and the jump level to replay it.
    /// Used by the host preview and the isolated device benchmark.
    pub fn trail_jump(&self) -> Option<bool> {
        match &self.play.mode {
            Mode::Outing(Page::Run(run)) => Some(run.demo_hold()),
            _ => None,
        }
    }

    /// Region currently selected in the trail map, starting at zero.
    pub fn trail_map(&self) -> Option<u8> {
        match self.play.mode {
            Mode::Outing(Page::Map(region)) => Some(region),
            _ => None,
        }
    }

    /// Fruit count and medal rank (0–3) for the completed trail.
    pub fn trail_result(&self) -> Option<(u8, u8)> {
        match &self.play.mode {
            Mode::Outing(Page::Finish(result)) => Some((result.fruit, result.medal)),
            _ => None,
        }
    }

    pub(super) fn open_outing(&mut self, page: Page, held: bool) {
        self.play.open(Mode::Outing(page), self.now_ms, held);
        self.reaction = None;
        self.touch = None;
    }

    pub(super) fn explore(&mut self) {
        let region = self
            .pet
            .progress
            .medals
            .iter()
            .position(|&m| m == 0)
            .unwrap_or(0);
        self.open_outing(Page::Map(region as u8), false);
    }

    fn depart(&mut self, region: u8) {
        if !available(&self.pet.progress, region) {
            return;
        }
        if self.pet.asleep {
            self.pet.wake();
        }
        let seed = self
            .pet
            .seed
            .wrapping_add((self.now_ms as u32).rotate_left(12));
        self.open_outing(Page::Run(Trail::new(region, seed)), true);
        self.play.round_wish = Some(Wish::current(&self.pet));
    }

    fn return_from_trail(&mut self, held: bool) -> Option<CareAction> {
        let Mode::Outing(Page::Run(run)) = &self.play.mode else {
            return None;
        };
        let (region, fruit, total, combo) = (run.region, run.caught, run.goal(), run.best_combo);
        let medal = award(fruit, total, run.bumps);
        let slot = &mut self.pet.progress.medals[usize::from(region)];
        let improved = medal > *slot;
        let before = self.pet.progress.stars;
        let mut outfit = None;
        if medal > 0 {
            *slot = medal.max(*slot);
            self.pet.apply(CareAction::Play);
            let bonus = if improved { u16::from(medal) * 2 } else { 0 };
            outfit = self.grant(
                self.play.round_wish == Some(Wish::Run),
                u16::from(fruit).div_ceil(2) + bonus,
            );
        }
        let earned = self.pet.progress.stars - before;
        self.open_outing(
            Page::Finish(Summary {
                region,
                fruit,
                total,
                combo,
                medal,
                improved,
                earned,
                outfit,
            }),
            held,
        );
        (medal > 0).then_some(CareAction::Play)
    }

    pub(super) fn outing_input(
        &mut self,
        a: bool,
        b: bool,
        touch: Option<(u16, u16)>,
        edge: bool,
    ) -> Option<CareAction> {
        let elapsed = self.now_ms - self.play.since;
        let held = self.play.pressed;
        let ready = !self.play.wait_for_release;
        if edge && touch.is_some_and(|(x, y)| x < 79 && y < 54) {
            self.home();
            return None;
        }
        let Mode::Outing(page) = &mut self.play.mode else {
            return None;
        };
        match page {
            Page::Map(region) => {
                if self.now_ms - self.last_activity >= 20_000 {
                    self.home();
                } else if edge && !(a && b) {
                    let selected = *region;
                    if a || touch.is_some_and(|(x, _)| x < 65) {
                        *region = (selected + 2) % 3;
                    } else if touch.is_some_and(|(x, _)| x > 167) {
                        *region = (selected + 1) % 3;
                    } else {
                        self.depart(selected);
                    }
                }
            }
            Page::Run(run) => {
                run.advance(elapsed, ready && held && !(a && b));
                if run.done() {
                    return self.return_from_trail(held);
                }
            }
            Page::Finish(result) => {
                if elapsed >= 12_000 {
                    self.home();
                } else if elapsed >= 350 && edge && !(a && b) {
                    let region = result.region;
                    if result.medal > 0 && touch.is_some_and(|(_, y)| (90..=153).contains(&y)) {
                        self.open_outing(Page::Picnic(Basket::default()), true);
                    } else if b || touch.is_some_and(|(x, _)| x >= 116) {
                        self.depart(region);
                    } else {
                        self.open_outing(Page::Map(region), true);
                    }
                }
            }
            Page::Picnic(basket) => {
                if self.now_ms - self.last_activity >= 20_000 {
                    self.home();
                    return None;
                }
                if !ready || a && b {
                    return None;
                }
                if let Some(bite) = basket.taste {
                    if self.now_ms - bite.start < 1500 {
                        return None;
                    }
                    basket.taste = None;
                }
                if edge && a {
                    self.home();
                    return None;
                }
                if edge && b {
                    self.open_outing(Page::Map(0), true);
                    return None;
                }
                if let Some(point) = touch {
                    if edge {
                        basket.locked = None;
                        if let Some(id) = serving(point) {
                            if id > 0 && self.pet.progress.medals[usize::from(id - 1)] == 0 {
                                basket.locked = Some(id - 1);
                            } else {
                                basket.drag = Some((id, point));
                            }
                        }
                    } else if let Some((_, pos)) = &mut basket.drag {
                        *pos = point;
                    }
                } else if let Some((snack, (x, y))) = basket.drag.take() {
                    let over_fox = x.abs_diff(116) <= 46 && y.abs_diff(104) <= 46;
                    if !held && (over_fox || serving((x, y)) == Some(snack)) {
                        let favorite = snack == favorite(self.pet.seed);
                        basket.taste = Some(Bite {
                            snack,
                            start: self.now_ms,
                            from: (x, y),
                            favorite,
                        });
                        if self.pet.asleep {
                            self.pet.wake();
                        }
                        self.reward(CareAction::Feed, 0, 0);
                        self.pet.apply(CareAction::Feed);
                        if favorite {
                            self.pet.bond = self.pet.bond.saturating_add(2);
                            self.pet.needs.joy = self
                                .pet
                                .needs
                                .joy
                                .saturating_add(10)
                                .min(familiar_core::NEED_MAX);
                            self.pet.refresh_mood();
                        }
                        self.reaction = Some((CareAction::Feed, self.now_ms));
                        self.experience(familiar_mind::Context::Snack);
                        return Some(CareAction::Feed);
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
