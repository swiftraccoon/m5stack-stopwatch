//! Woodland visitors. Eligibility is a consequence of care and personal
//! bests. A visit lasts until the next care tick or a fresh invitation.

mod catalog;

pub(super) use catalog::{FRIENDS, MINT};
use familiar_core::{CareAction, Pet};

use crate::{
    Session,
    play::{Mode, Wish},
    seek::{Phase, Seek},
};

pub(super) enum Page {
    Album(usize),
    Search {
        friend: usize,
        game: Seek,
        cursor: u8,
    },
    Result {
        friend: usize,
        score: u8,
        stars: u16,
        look: Option<u8>,
    },
}

#[derive(Default)]
pub(super) struct Visit {
    invitation: Option<(u32, usize)>,
    pending: bool,
    announce_until: u64,
}

impl Visit {
    fn invite(&mut self, pet: &Pet, id: usize) {
        self.invitation = Some((pet.age_ticks, id));
        self.pending = false;
        self.announce_until = 0;
    }

    pub fn notice(&mut self, previous: &Pet, pet: &Pet) {
        // When one action unlocks several cards, welcome the last in album order.
        if let Some(id) = FRIENDS
            .iter()
            .rposition(|friend| friend.unlocked(pet) && !friend.unlocked(previous))
        {
            self.invite(pet, id);
            self.pending = true;
        }
    }

    pub fn enter_home(&mut self, now: u64) {
        if self.pending {
            self.pending = false;
            self.announce_until = now.saturating_add(3200);
        }
    }

    pub fn arriving(&self, now: u64) -> bool {
        now < self.announce_until
    }

    pub fn guest(&self, pet: &Pet) -> usize {
        if let Some((tick, id)) = self.invitation
            && tick == pet.age_ticks
        {
            return id;
        }
        let mut visitors = FRIENDS
            .iter()
            .enumerate()
            .filter(|(_, friend)| friend.unlocked(pet));
        let turn = pet.age_ticks as usize % visitors.clone().count();
        visitors.nth(turn).expect("Honey always visits").0
    }
}

impl Session {
    /// Index of the friend being previewed, including locked friends.
    pub fn friend_card(&self) -> Option<u8> {
        match self.play.mode {
            Mode::Friends(Page::Album(id)) => Some(id as u8),
            _ => None,
        }
    }

    /// Whether a Find Me game is underway.
    pub fn seeking(&self) -> bool {
        matches!(self.play.mode, Mode::Friends(Page::Search { .. }))
    }

    /// Zero-based hiding place for automated playthroughs. Only available
    /// during the window when a player can submit a guess.
    pub fn hideout(&self) -> Option<u8> {
        match &self.play.mode {
            Mode::Friends(Page::Search { game, .. }) if game.phase() == Phase::Choose => {
                Some(game.target())
            }
            _ => None,
        }
    }

    /// Number of successful finds on the results screen, up to three.
    pub fn found(&self) -> Option<u8> {
        match self.play.mode {
            Mode::Friends(Page::Result { score, .. }) => Some(score),
            _ => None,
        }
    }

    pub(super) fn album(&mut self, id: usize, held: bool) {
        self.touch = None;
        self.reaction = None;
        self.play
            .open(Mode::Friends(Page::Album(id)), self.now_ms, held);
    }

    fn seek(&mut self, friend: usize) {
        let seed = self.pet.seed ^ (self.now_ms as u32).rotate_left(13);
        let page = Page::Search {
            friend,
            game: Seek::new(seed),
            cursor: 1,
        };
        self.play.open(Mode::Friends(page), self.now_ms, true);
        self.play.round_wish = Some(Wish::current(&self.pet));
    }

    fn finish_search(&mut self, friend: usize, score: u8) -> Option<CareAction> {
        let before = self.pet.progress.stars;
        let mut look = None;
        if score != 0 {
            self.pet.apply(CareAction::Play);
            let points = 3 * u16::from(score) + if score == 3 { 3 } else { 0 };
            look = self.grant(self.play.round_wish == Some(Wish::Find), points);
            self.play.visit.invite(&self.pet, friend);
        }
        let stars = self.pet.progress.stars - before;
        let page = Page::Result {
            friend,
            score,
            stars,
            look,
        };
        self.play
            .open(Mode::Friends(page), self.now_ms, self.play.pressed);
        (score != 0).then_some(CareAction::Play)
    }

    pub(super) fn friends_input(
        &mut self,
        a: bool,
        b: bool,
        touch: Option<(u16, u16)>,
        edge: bool,
    ) -> Option<CareAction> {
        let elapsed = self.now_ms - self.play.since;
        let tap = edge && !(a && b);
        if tap && touch.is_some_and(|(x, y)| x < 79 && y < 54) {
            self.home();
            return None;
        }
        let Mode::Friends(page) = &mut self.play.mode else {
            return None;
        };
        match page {
            Page::Album(id) => {
                if self.now_ms - self.last_activity >= 20_000 {
                    self.home();
                } else if tap {
                    let friend = *id;
                    let count = FRIENDS.len();
                    if a || touch.is_some_and(|(x, _)| x < 62) {
                        *id = (friend + count - 1) % count;
                    } else if touch.is_some_and(|(x, _)| x > 170) {
                        *id = (friend + 1) % count;
                    } else if FRIENDS[friend].unlocked(&self.pet) {
                        if b || touch.is_some_and(|(_, y)| (161..=195).contains(&y)) {
                            self.seek(friend);
                        } else {
                            self.play.visit.invite(&self.pet, friend);
                            self.home();
                            self.motion.greet(self.now_ms);
                        }
                    }
                }
            }
            Page::Search {
                friend,
                game,
                cursor,
            } => {
                let prev = game.round();
                game.advance(elapsed, None);
                if game.round() != prev {
                    *cursor = 1;
                }
                let mut guess = None;
                if game.phase() == Phase::Choose && tap {
                    if a {
                        *cursor = (*cursor + 1) % 3;
                    } else if b {
                        guess = Some(*cursor);
                    } else if let Some((x @ 23..=209, 111..=177)) = touch {
                        guess = Some(((x - 23) / 62).min(2) as u8);
                    }
                }
                if guess.is_some() {
                    game.advance(elapsed, guess);
                }
                if game.phase() == Phase::Done {
                    let (friend, score) = (*friend, game.score());
                    return self.finish_search(friend, score);
                }
            }
            Page::Result { friend, .. } => {
                if elapsed >= 12_000 {
                    self.home();
                } else if elapsed >= 350 && tap {
                    let id = *friend;
                    if b || touch.is_some_and(|(x, _)| x >= 116) {
                        self.seek(id);
                    } else {
                        self.album(id, true);
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
