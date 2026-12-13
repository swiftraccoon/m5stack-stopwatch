//! Wardrobe previews last until the player changes tabs or goes home.

use familiar_core::Species;

use super::{COSTS, Mode};
use crate::Session;

pub(crate) struct Closet {
    selection: Selection,
    confirming: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Outfit(u8),
    Pet(Species),
}

impl Selection {
    pub(crate) fn stars_needed(self, stars: u16) -> u16 {
        match self {
            Self::Outfit(id) => COSTS[usize::from(id)].saturating_sub(stars),
            Self::Pet(_) => 0,
        }
    }
}

enum Target {
    Outfits,
    Pets,
    Previous,
    Next,
    Choose,
    Back,
}

impl Target {
    fn at((x, y): (u16, u16)) -> Self {
        match (x, y) {
            (..=122, ..45) => Self::Outfits,
            (_, ..45) => Self::Pets,
            (_, 197..) => Self::Back,
            (..62, _) => Self::Previous,
            (171.., _) => Self::Next,
            _ => Self::Choose,
        }
    }
}

impl Closet {
    pub(crate) fn cancel_touch(&mut self) {
        self.confirming = false;
    }

    fn cycle(&mut self, direction: Target) {
        let step = |index: usize, count: usize| {
            if matches!(direction, Target::Previous) {
                (index + count - 1) % count
            } else {
                (index + 1) % count
            }
        };
        self.selection = match self.selection {
            Selection::Outfit(id) => Selection::Outfit(step(usize::from(id), COSTS.len()) as u8),
            Selection::Pet(species) => {
                Selection::Pet(Species::ALL[step(species as usize, Species::ALL.len())])
            }
        };
    }
}

impl Session {
    pub(crate) fn wardrobe_selection(&self) -> Option<Selection> {
        match &self.play.mode {
            Mode::Closet(closet) => Some(closet.selection),
            _ => None,
        }
    }

    pub(crate) fn open_closet(&mut self, index: u8, held: bool) {
        let closet = Closet {
            selection: Selection::Outfit(index),
            confirming: false,
        };
        self.play.open(Mode::Closet(closet), self.now_ms, held);
        self.reaction = None;
    }

    pub(super) fn closet_input(&mut self, a: bool, b: bool, touch: Option<(u16, u16)>, edge: bool) {
        if self.now_ms - self.last_activity >= 15_000 {
            self.home();
            return;
        }
        let Mode::Closet(closet) = &mut self.play.mode else {
            return;
        };
        // Only a contact that stays on the pet or its prompt can commit.
        // A button press or a slide off the target abandons the tap.
        if !self.play.pressed {
            if !core::mem::take(&mut closet.confirming)
                || closet.selection.stars_needed(self.pet.progress.stars) > 0
            {
                return;
            }
            match closet.selection {
                Selection::Outfit(id) => self.pet.progress.outfit = id,
                Selection::Pet(species) => self.pet.species = species,
            }
            self.home();
            if !self.pet.asleep {
                self.motion.greet(self.now_ms);
            }
            return;
        }
        let target = match (a, b, touch) {
            (true, false, None) => Target::Previous,
            (false, true, None) => Target::Next,
            (false, false, Some(point)) => Target::at(point),
            _ => {
                closet.cancel_touch();
                return;
            }
        };
        if !edge {
            closet.confirming &= matches!(target, Target::Choose);
            return;
        }
        match target {
            Target::Outfits if matches!(closet.selection, Selection::Pet(_)) => {
                closet.selection = Selection::Outfit(self.pet.progress.outfit);
            }
            Target::Pets if matches!(closet.selection, Selection::Outfit(_)) => {
                closet.selection = Selection::Pet(self.pet.species);
            }
            Target::Outfits | Target::Pets => {}
            Target::Previous | Target::Next => closet.cycle(target),
            Target::Choose => closet.confirming = true,
            Target::Back => self.home(),
        }
    }
}
