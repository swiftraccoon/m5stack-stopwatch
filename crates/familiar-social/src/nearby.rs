//! A single opt-in encounter between two watches, independent of the radio.
//!
//! Both players open a short search. The smaller random token initiates.
//! Replies echo the recipient's token and each watch locks to one sender.
//! The CRC detects damage. Neither the token nor the link address proves
//! identity, so outcomes and rewards are always computed locally.

use core::num::NonZeroU32;

use familiar_core::{Species, Temperament};

pub mod beacon;

use super::{
    MAGIC, PlaydateOutcome, crc8, decode_temperament, outcome_for_temperaments, read_u32,
    temperament_code,
};

/// Maximum radio time per explicit search.
pub const SEARCH_MS: u64 = 15_000;
const CONFIRM_MS: u64 = 600;
const VERSION: u8 = 2;
/// Wire version for the BLE service data format and ESP-NOW gifts.
pub const GIFT_VERSION: u8 = 3;
const SIZE: usize = 16;

/// A keepsake sent as a copy. Lost confirmations cannot consume inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Gift {
    Bloom = 1,
    Berry = 2,
    Firefly = 3,
}

/// A transport submits received frames, then polls for one action per update.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// No radio work is due.
    Wait,
    /// Transmit one frame. Abort this search if the transport fails.
    Broadcast([u8; SIZE]),
    /// Report the locally computed outcome and the other pet's species.
    Met(PlaydateOutcome, Species),
    /// End this search without a reward.
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Phase {
    Discover = 0,
    Offer = 1,
    Accept = 2,
    Confirm = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Visitor {
    token: NonZeroU32,
    species: Species,
    temperament: Temperament,
    gift: Option<Gift>,
}

impl Visitor {
    fn encode(self, phase: Phase, target: u32) -> [u8; SIZE] {
        let mut frame = [0; SIZE];
        frame[..2].copy_from_slice(&MAGIC);
        frame[2] = if let Some(gift) = self.gift {
            frame[14] = gift as u8;
            GIFT_VERSION
        } else {
            VERSION
        };
        frame[3] = phase as u8;
        frame[4..8].copy_from_slice(&self.token.get().to_le_bytes());
        frame[8..12].copy_from_slice(&target.to_le_bytes());
        frame[12] = self.species as u8;
        frame[13] = temperament_code(self.temperament);
        frame[15] = crc8(&frame[..15]);
        frame
    }

    fn decode(frame: &[u8]) -> Option<(Self, Phase, u32)> {
        if frame.len() != SIZE || frame[..2] != MAGIC || crc8(&frame[..15]) != frame[15] {
            return None;
        }
        let gift = match (frame[2], frame[14]) {
            (VERSION, 0) => None,
            (GIFT_VERSION, 1) => Some(Gift::Bloom),
            (GIFT_VERSION, 2) => Some(Gift::Berry),
            (GIFT_VERSION, 3) => Some(Gift::Firefly),
            _ => return None,
        };
        let phase = match frame[3] {
            0 => Phase::Discover,
            1 => Phase::Offer,
            2 => Phase::Accept,
            3 => Phase::Confirm,
            _ => return None,
        };
        let visitor = Self {
            token: NonZeroU32::new(read_u32(frame, 4))?,
            species: *Species::ALL.get(usize::from(frame[12]))?,
            temperament: decode_temperament(frame[13]).ok()?,
            gift,
        };
        Some((visitor, phase, read_u32(frame, 8)))
    }
}

/// Owns one search. Drop it on cancellation and generate a fresh token for
/// each subsequent search. The persistent pet seed never enters the protocol.
pub struct Encounter {
    local: Visitor,
    peer: Option<([u8; 6], Visitor)>,
    phase: Phase,
    expires: u64,
    next_send: u64,
    confirmed_at: Option<u64>,
    sent: bool,
    finished: bool,
}

impl Encounter {
    /// Begin a search with elapsed milliseconds and a random session token.
    pub fn new(now: u64, token: NonZeroU32, species: Species, temperament: Temperament) -> Self {
        Self {
            local: Visitor {
                token,
                species,
                temperament,
                gift: None,
            },
            peer: None,
            phase: Phase::Discover,
            expires: now.saturating_add(SEARCH_MS),
            next_send: now,
            confirmed_at: None,
            sent: false,
            finished: false,
        }
    }

    /// Start a gift exchange. Offers stay fixed throughout a meeting.
    pub fn with_gift(mut self, gift: Gift) -> Self {
        if !self.sent && self.peer.is_none() {
            self.local.gift = Some(gift);
        }
        self
    }

    /// The peer's gift is available only after [`Action::Met`]. A late
    /// confirmation cannot release a gift after the search expires.
    pub fn received_gift(&self) -> Option<Gift> {
        if !self.finished || self.confirmed_at.is_none() {
            return None;
        }
        self.peer?.1.gift
    }

    /// Ignore out-of-sequence replies, unrelated broadcasts and duplicate
    /// confirmations. Only discovery frames may omit the recipient token.
    pub fn receive(&mut self, now: u64, source: [u8; 6], frame: &[u8]) {
        if self.finished || !self.sent || now >= self.expires || self.confirmed_at.is_some() {
            return;
        }
        let Some((visitor, incoming, target)) = Visitor::decode(frame) else {
            return;
        };
        let expected = if incoming == Phase::Discover {
            0
        } else {
            self.local.token.get()
        };
        if visitor.gift.is_some() != self.local.gift.is_some()
            || target != expected
            || self.peer.is_some_and(|peer| peer != (source, visitor))
        {
            return;
        }

        self.phase = match (self.phase, incoming) {
            (Phase::Discover, Phase::Discover) if self.local.token < visitor.token => Phase::Offer,
            (Phase::Discover, Phase::Offer) if self.local.token > visitor.token => Phase::Accept,
            (Phase::Offer, Phase::Accept) => Phase::Confirm,
            (Phase::Accept | Phase::Confirm, Phase::Confirm) => {
                self.confirmed_at = Some(now);
                Phase::Confirm
            }
            _ => return,
        };
        self.peer = Some((source, visitor));
        self.sent = false;
        self.next_send = now;
    }

    /// Poll once per frame. Continue broadcasting confirmations briefly so
    /// the other watch can finish too. Stop the radio on either terminal event.
    pub fn poll(&mut self, now: u64) -> Action {
        if self.finished {
            return Action::Wait;
        }
        if now >= self.expires {
            self.finished = true;
            self.confirmed_at = None;
            return Action::Expired;
        }
        if let (Some(since), Some((_, peer))) = (self.confirmed_at, self.peer)
            && self.sent
            && now.saturating_sub(since) >= CONFIRM_MS
        {
            self.finished = true;
            let outcome = outcome_for_temperaments(self.local.temperament, peer.temperament);
            return Action::Met(outcome, peer.species);
        }
        if now < self.next_send {
            return Action::Wait;
        }
        // Vary retry intervals so two watches are less likely to keep
        // transmitting simultaneously after a collision.
        self.next_send = now.saturating_add(110 + u64::from(self.local.token.get() % 41));
        self.sent = true;
        let target = self.peer.map_or(0, |(_, peer)| peer.token.get());
        Action::Broadcast(self.local.encode(self.phase, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOX: [u8; 6] = [2; 6];
    const CAT: [u8; 6] = [4; 6];

    fn search(token: u32, species: Species) -> Encounter {
        Encounter::new(
            0,
            NonZeroU32::new(token).unwrap(),
            species,
            Temperament::Playful,
        )
    }

    fn message(session: &mut Encounter, now: u64) -> [u8; SIZE] {
        let Action::Broadcast(bytes) = session.poll(now) else {
            panic!("expected a frame at {now} ms")
        };
        bytes
    }

    #[test]
    fn gifts_require_reciprocal_matching_offers_and_a_completed_exchange() {
        let mut fox = search(5, Species::Fox).with_gift(Gift::Bloom);
        let mut cat = search(7, Species::Kitten).with_gift(Gift::Firefly);
        let mut old = search(6, Species::Fox);
        let hello = message(&mut fox, 0);
        assert_eq!((hello[2], hello[14]), (3, 1));
        fox.receive(1, CAT, &message(&mut old, 0));
        assert_eq!(fox.phase, Phase::Discover);
        fox.receive(2, CAT, &message(&mut cat, 0));
        cat.receive(3, FOX, &message(&mut fox, 3));
        let mut forged = cat.local;
        forged.gift = Some(Gift::Berry);
        fox.receive(4, CAT, &forged.encode(Phase::Accept, 5));
        assert_eq!(fox.phase, Phase::Offer);
        fox.receive(5, CAT, &message(&mut cat, 5));
        cat.receive(6, FOX, &message(&mut fox, 6));
        fox.receive(7, CAT, &message(&mut cat, 7));
        assert_eq!(fox.received_gift(), None);
        let _ = message(&mut fox, 8);
        assert!(matches!(fox.poll(608), Action::Met(..)));
        assert_eq!(fox.received_gift(), Some(Gift::Firefly));
        assert!(matches!(cat.poll(608), Action::Met(..)));
        assert_eq!(cat.received_gift(), Some(Gift::Bloom));
    }

    #[test]
    fn a_confirmation_too_close_to_expiry_cannot_release_either_gift() {
        let mut fox = search(5, Species::Fox).with_gift(Gift::Bloom);
        let mut cat = search(7, Species::Kitten).with_gift(Gift::Firefly);
        message(&mut fox, 0);
        fox.receive(1, CAT, &message(&mut cat, 0));
        cat.receive(2, FOX, &message(&mut fox, 2));
        fox.receive(3, CAT, &message(&mut cat, 3));
        // Both sides hear a valid confirmation just before the deadline.
        let late = SEARCH_MS - CONFIRM_MS + 1;
        cat.receive(late, FOX, &message(&mut fox, late));
        fox.receive(late + 1, CAT, &message(&mut cat, late + 1));
        message(&mut fox, late + 2);
        for watch in [&mut fox, &mut cat] {
            assert!(watch.confirmed_at.is_some());
            assert_eq!(watch.poll(SEARCH_MS), Action::Expired);
            assert_eq!(watch.received_gift(), None);
            assert_eq!(watch.poll(SEARCH_MS + CONFIRM_MS), Action::Wait);
            assert_eq!(watch.received_gift(), None);
        }
    }

    #[test]
    fn both_watches_finish_once_despite_lost_frames_and_duplicates() {
        let mut fox = search(5, Species::Fox);
        let mut cat = search(7, Species::Kitten);
        let mut fox_met = 0;
        let mut cat_met = 0;
        let mut dropped = [false; 4];
        for now in (0..=SEARCH_MS).step_by(20) {
            match fox.poll(now) {
                Action::Broadcast(frame) => {
                    if core::mem::replace(&mut dropped[frame[3] as usize], true) {
                        cat.receive(now, FOX, &frame);
                        cat.receive(now, FOX, &frame);
                    }
                }
                Action::Met(PlaydateOutcome::Chase, Species::Kitten) => fox_met += 1,
                Action::Wait => {}
                other => panic!("fox {other:?}"),
            }
            match cat.poll(now) {
                Action::Broadcast(frame) => {
                    if core::mem::replace(&mut dropped[frame[3] as usize], true) {
                        fox.receive(now, CAT, &frame);
                        fox.receive(now, CAT, &frame);
                    }
                }
                Action::Met(PlaydateOutcome::Chase, Species::Fox) => cat_met += 1,
                Action::Wait => {}
                other => panic!("cat {other:?}"),
            }
        }
        assert_eq!(dropped, [true; 4]);
        assert_eq!((fox_met, cat_met), (1, 1));
    }

    #[test]
    fn unrelated_source_or_session_cannot_complete_an_encounter() {
        let mut fox = search(1, Species::Fox);
        let mut cat = search(2, Species::Kitten);
        let hello = message(&mut cat, 0);
        message(&mut fox, 0);
        fox.receive(1, CAT, &hello);
        let offer = message(&mut fox, 2);
        cat.receive(3, FOX, &offer);
        let reply = message(&mut cat, 4);

        // Another watch cannot take over a locked pair or reuse a reply
        // from a different search. Nor can a confirmation skip acceptance.
        fox.receive(5, [6; 6], &reply);
        fox.receive(6, CAT, &cat.local.encode(Phase::Accept, 77));
        fox.receive(7, CAT, &cat.local.encode(Phase::Confirm, 1));
        let changed = Visitor {
            species: Species::Fox,
            ..cat.local
        };
        fox.receive(8, CAT, &changed.encode(Phase::Accept, 1));
        assert_eq!(message(&mut fox, 200), offer);
        fox.receive(201, CAT, &reply);
        assert_eq!(message(&mut fox, 202)[3], Phase::Confirm as u8);

        // The last message was lost. A one-way reply alone cannot award play.
        for watch in [&mut fox, &mut cat] {
            assert_eq!(watch.poll(SEARCH_MS), Action::Expired);
            assert_eq!(watch.poll(SEARCH_MS + 1), Action::Wait);
        }
    }

    #[test]
    fn malformed_frames_and_self_echoes_never_lock_a_search() {
        let mut fox = search(1, Species::Fox);
        let hello = message(&mut fox, 0);
        fox.receive(1, FOX, &hello);
        let mut cat = search(2, Species::Kitten);
        let frame = message(&mut cat, 0);
        for len in 0..SIZE {
            fox.receive(2, CAT, &frame[..len]);
        }
        let mut oversized = [0; SIZE + 1];
        oversized[..SIZE].copy_from_slice(&frame);
        fox.receive(3, CAT, &oversized);
        let mut damaged = frame;
        damaged[15] ^= 1;
        fox.receive(4, CAT, &damaged);
        for (index, value) in [
            (0, 0),
            (2, 1),
            (3, 4),
            (4, 0),
            (8, 1),
            (12, 255),
            (13, 255),
            (14, 1),
        ] {
            let mut invalid = frame;
            invalid[index] = value;
            invalid[15] = crc8(&invalid[..15]);
            fox.receive(5, CAT, &invalid);
        }
        assert_eq!(message(&mut fox, 200), hello);
        assert_eq!(fox.poll(SEARCH_MS), Action::Expired);
    }

    #[test]
    fn a_third_watch_cannot_share_the_same_pair_or_earn_an_extra_game() {
        let mut fox = search(1, Species::Fox);
        let mut cat = search(2, Species::Kitten);
        let mut third = search(3, Species::Fox);
        let mut visits = [0; 3];
        for now in (0..=SEARCH_MS).step_by(30) {
            let actions = [fox.poll(now), cat.poll(now), third.poll(now)];
            for (index, action) in actions.iter().enumerate() {
                if let Action::Broadcast(bytes) = action {
                    let source = [FOX, CAT, [6; 6]][index];
                    fox.receive(now, source, bytes);
                    cat.receive(now, source, bytes);
                    third.receive(now, source, bytes);
                } else if matches!(action, Action::Met(_, _)) {
                    visits[index] += 1;
                }
            }
        }
        assert_eq!(visits, [0, 1, 1]);
    }
}
