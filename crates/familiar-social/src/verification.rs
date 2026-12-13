//! Offline mutual proof for watch visits. Both participants sign the two
//! fresh announcements, then acknowledge the other proof.

pub mod fragments;
mod identity;
pub mod policy;
#[cfg(test)]
mod tests;
pub use identity::{Certificate, EnrollmentRequest, Identity, Match, issuer_key};

use crate::{
    MAGIC, PlaydateOutcome, decode_temperament,
    nearby::{Gift, SEARCH_MS},
    outcome_for_temperaments, temperament_code,
};
use ed25519_dalek::Signature;
use familiar_core::{Species, Temperament};
use identity::Peer;

/// A v4 datagram. The first 160 bytes announce one participant.
pub type Frame = [u8; 240];
type Announcement = [u8; 160];
const DOMAIN: &[u8] = b"Familiar/v4/visit";
const HELLO: u8 = 0;
const PROOF: u8 = 1;
const RECEIPT: u8 = 2;
const VERSION: u8 = 4;

/// Domain separation prevents using a proof on a different transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Transport {
    EspNow = 1,
    Bluetooth = 2,
}

/// The sole result accepted by the watch's radio integration.
#[derive(Debug, PartialEq, Eq)]
pub struct VerifiedVisit {
    species: Species,
    outcome: PlaydateOutcome,
    gift: Option<Gift>,
    matched: Match,
    offered: Option<Gift>,
    transport: Transport,
}

impl VerifiedVisit {
    /// The visitor and gift the player can accept on the local screen.
    pub fn details(&self) -> (PlaydateOutcome, Species, Option<Gift>) {
        (self.outcome, self.species, self.gift)
    }

    /// The local offer bound to this response.
    pub fn offered(&self) -> Option<Gift> {
        self.offered
    }

    /// The firmware policy that both signed announcements satisfy.
    pub fn matched(&self) -> Match {
        self.matched
    }

    /// The protocol cannot move a visit between radio modes.
    pub fn transport(&self) -> Transport {
        self.transport
    }
}

/// One bounded action for the controller.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// Send the cached frame. Retries need no new signatures.
    Send,
    Met(VerifiedVisit),
    Rejected,
    Expired,
}

struct Visitor {
    source: [u8; 6],
    hello: Announcement,
    peer: Peer,
    species: Species,
    temperament: Temperament,
    gift: Option<Gift>,
}

/// Single-use exchange. Drop on cancellation, deadline or transport failure.
pub struct Exchange {
    identity: Identity,
    offered: Option<Gift>,
    transport: Transport,
    temperament: Temperament,
    peer: Option<Visitor>,
    outgoing: Frame,
    expires: u64,
    next_send: u64,
    sent: bool,
    acknowledged: Option<u64>,
    rejected: bool,
    finished: bool,
}

impl Exchange {
    /// Supply a fresh 128-bit challenge from the active radio's hardware RNG.
    pub fn new(
        now: u64,
        identity: Identity,
        transport: Transport,
        challenge: [u8; 16],
        species: Species,
        temperament: Temperament,
        gift: Option<Gift>,
    ) -> Option<Self> {
        if challenge == [0; 16] || (transport == Transport::Bluetooth && gift.is_none()) {
            return None;
        }
        let mut outgoing = [0; 240];
        outgoing[..8].copy_from_slice(&[
            MAGIC[0],
            MAGIC[1],
            VERSION,
            HELLO,
            transport as u8,
            species as u8,
            temperament_code(temperament),
            gift.map_or(0, |g| g as u8),
        ]);
        outgoing[8..24].copy_from_slice(&challenge);
        outgoing[24..160].copy_from_slice(&identity.certificate);
        Some(Self {
            identity,
            offered: gift,
            transport,
            temperament,
            peer: None,
            outgoing,
            expires: now.saturating_add(SEARCH_MS),
            next_send: now,
            sent: false,
            acknowledged: None,
            rejected: false,
            finished: false,
        })
    }

    /// Includes no secret or pet seed. Only advertise after a send step.
    pub fn frame(&self) -> &Frame {
        &self.outgoing
    }

    /// Process one datagram from a single sender. A failed proof ends this
    /// visit without falling back to a less restrictive protocol.
    pub fn receive(&mut self, now: u64, source: [u8; 6], bytes: &[u8]) {
        if self.finished
            || self.rejected
            || !self.sent
            || now >= self.expires
            || self.acknowledged.is_some()
        {
            return;
        }
        let Ok(frame) = <&Frame>::try_from(bytes) else {
            return;
        };
        let phase = frame[3];
        if frame[..3] != self.outgoing[..3]
            || frame[4] != self.transport as u8
            || phase > RECEIPT
            || (frame[7] == 0) != (self.outgoing[7] == 0)
            || frame[8..24] == [0; 16]
            || frame[8..24] == self.outgoing[8..24]
            || (phase == HELLO && frame[160..] != [0; 80])
            || (phase != HELLO && frame[160..176] != self.outgoing[8..24])
            || (phase == RECEIPT && self.outgoing[3] == HELLO)
            || (phase == PROOF && self.outgoing[3] == RECEIPT)
        {
            return;
        }

        let mut hello = *frame.first_chunk::<160>().expect("fixed frame");
        hello[3] = HELLO;
        if let Some(visitor) = &self.peer {
            if visitor.source != source || visitor.hello != hello || phase == HELLO {
                return;
            }
        } else {
            let Some(&species) = Species::ALL.get(usize::from(frame[5])) else {
                return;
            };
            let Ok(temperament) = decode_temperament(frame[6]) else {
                return;
            };
            let gift = match frame[7] {
                0 => None,
                1 => Some(Gift::Bloom),
                2 => Some(Gift::Berry),
                3 => Some(Gift::Firefly),
                _ => return,
            };
            let cert = hello.last_chunk::<136>().expect("fixed announcement");
            let Some(peer) = self.identity.peer(cert) else {
                self.rejected = true;
                return;
            };
            self.peer = Some(Visitor {
                source,
                hello,
                peer,
                species,
                temperament,
                gift,
            });
        }

        let visitor = self.peer.as_ref().expect("matched visitor");
        if phase != HELLO {
            let message = transcript(phase, &visitor.hello, &self.outgoing);
            let signature = Signature::from_bytes(frame.last_chunk().expect("fixed frame"));
            if visitor
                .peer
                .key
                .verify_strict(&message, &signature)
                .is_err()
            {
                self.rejected = true;
                return;
            }
        }

        if phase == RECEIPT {
            self.acknowledged = Some(now);
        }
        // If a targeted proof arrived before we heard the discovery, we
        // still owe our proof. The peer will repeat until it gets one.
        let reply = if self.outgoing[3] == HELLO {
            PROOF
        } else {
            RECEIPT
        };
        if self.outgoing[3] == reply {
            return;
        }
        let message = transcript(reply, &self.outgoing, &visitor.hello);
        self.outgoing[3] = reply;
        self.outgoing[160..176].copy_from_slice(&visitor.hello[8..24]);
        self.outgoing[176..].copy_from_slice(&self.identity.sign(&message));
        self.sent = false;
        self.next_send = now;
    }

    /// End each session once. The original deadline takes priority even
    /// when the receipt arrives just before expiry.
    pub fn poll(&mut self, now: u64) -> Step {
        if self.finished {
            return Step::Wait;
        }
        if now >= self.expires {
            self.finished = true;
            return Step::Expired;
        }
        if self.rejected {
            self.finished = true;
            return Step::Rejected;
        }
        let tail = if self.transport == Transport::Bluetooth {
            2200
        } else {
            600
        };
        if let (Some(at), Some(visitor)) = (self.acknowledged, self.peer.as_ref())
            && self.sent
            && self.outgoing[3] == RECEIPT
            && now.saturating_sub(at) >= tail
        {
            self.finished = true;
            return Step::Met(VerifiedVisit {
                species: visitor.species,
                outcome: outcome_for_temperaments(self.temperament, visitor.temperament),
                gift: visitor.gift,
                matched: visitor.peer.matched,
                offered: self.offered,
                transport: self.transport,
            });
        }
        if now < self.next_send {
            return Step::Wait;
        }
        self.next_send = now.saturating_add(110 + u64::from(self.outgoing[8] % 41));
        self.sent = true;
        Step::Send
    }
}

// Always sign in sender-first order, normalizing both phase bytes. The
// independent domain and phase prefix prevent reflected proofs or receipts.
fn transcript(phase: u8, sender: &[u8], recipient: &[u8]) -> [u8; DOMAIN.len() + 321] {
    let mut message = [0; DOMAIN.len() + 321];
    message[..DOMAIN.len()].copy_from_slice(DOMAIN);
    message[DOMAIN.len()] = phase;
    let (first, second) = message[DOMAIN.len() + 1..].split_at_mut(160);
    first.copy_from_slice(&sender[..160]);
    second.copy_from_slice(&recipient[..160]);
    first[3] = HELLO;
    second[3] = HELLO;
    message
}
