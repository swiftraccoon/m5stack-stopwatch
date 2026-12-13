//! Legacy BLE advertising transport for one 15-second version 4 gift swap.
//! The address keeps fragments together. Only the exchange verifies a frame.

use super::{Announcement, Exchange, Frame, HELLO, PROOF, RECEIPT, Step, Transport, VERSION};
use crate::MAGIC;
use crate::nearby::beacon;

// Service Data, UUID cf5b910c-e3ca-4740-9f74-5183428205fa in BLE byte order.
const SERVICE: [u8; 18] = [
    30, 0x21, 0xfa, 0x05, 0x82, 0x42, 0x83, 0x51, 0x74, 0x9f, 0x40, 0x47, 0xca, 0xe3, 0x0c, 0x91,
    0x5b, 0xcf,
];
const HOLD_MS: u64 = 130;
const PIECE: usize = 12;
const COMMON: usize = size_of::<Announcement>();
// Chunk 13 straddles the boundary. Its first four bytes belong to the common
// identity and its final eight bytes belong to the targeted exchange.
const SPLIT: usize = COMMON / PIECE;
const LAST: usize = size_of::<Frame>() / PIECE - 1;
const BLE: u8 = Transport::Bluetooth as u8;

// A proof starts with its target and signature. Repeat the common parts
// until the other watch proves it has them. A receipt needs only its tail.
const DISCOVERY: &[u8] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 20, 21];
const TARGETED: &[u8] = &[
    13, 14, 15, 16, 17, 18, 19, 22, 23, 20, 21, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
];
const ACKNOWLEDGEMENT: &[u8] = &[13, 14, 15, 16, 17, 18, 19, 22, 23];

/// A signed BLE gift exchange with a single bounded reassembly buffer.
pub struct Swap {
    exchange: Exchange,
    sender: Sender,
    receiver: Receiver,
}

impl Swap {
    /// Fragment only frames signed for this transport.
    pub fn new(exchange: Exchange) -> Option<Self> {
        (exchange.transport == Transport::Bluetooth).then(|| Self {
            exchange,
            sender: Sender::default(),
            receiver: Receiver::default(),
        })
    }

    /// Queue fragments from a complete HCI LE Advertising Report.
    pub fn receive(&mut self, event: &[u8]) {
        self.receiver.receive(event);
    }

    /// Process at most one frame per update. Start advertising this phase
    /// before processing a reply, even when multiple frames arrive together.
    pub fn poll(&mut self, now: u64) -> Step {
        if self.sender.due != 0
            && self.sender.phase == self.exchange.frame()[3]
            && let Some((source, frame)) = self.receiver.take()
        {
            self.exchange.receive(now, source, &frame);
        }
        self.exchange.poll(now)
    }

    /// Call after either a wait or send step. The controller repeats the
    /// previous element until a new fragment is due.
    pub fn advertise(&mut self, now: u64) -> Option<[u8; 31]> {
        if !self.exchange.sent || self.exchange.finished {
            return None;
        }
        self.sender.advertise(now, self.exchange.frame())
    }
}

// Repair pieces XOR alternating data pieces. One lost piece per group can
// be recovered without waiting for a complete retransmission.
fn group(index: usize) -> impl Iterator<Item = usize> {
    let (start, end) = if index < 22 {
        (0, SPLIT)
    } else {
        (SPLIT, LAST)
    };
    (start + index % 2..=end).step_by(2)
}

fn xor_group(frame: &Frame, index: usize, skip: Option<usize>, data: &mut [u8]) {
    for part in group(index).filter(|&part| Some(part) != skip) {
        let start = part * PIECE;
        for (offset, dest) in data.iter_mut().enumerate() {
            let pos = start + offset;
            // The hello always has a zero phase and a zero-padded tail,
            // including the eight bytes that share piece 13.
            if index >= 22 || (pos != 3 && pos < COMMON) {
                *dest ^= frame[pos];
            }
        }
    }
}

/// Repeats the current frame until the exchange advances or the search ends.
#[derive(Default)]
struct Sender {
    phase: u8,
    slot: usize,
    due: u64,
}

impl Sender {
    fn advertise(&mut self, now: u64, frame: &Frame) -> Option<[u8; 31]> {
        let phase = frame[3];
        if now < self.due {
            return None;
        }
        let sequence = match phase {
            HELLO => DISCOVERY,
            PROOF => TARGETED,
            RECEIPT => ACKNOWLEDGEMENT,
            _ => return None,
        };
        if phase != self.phase {
            self.phase = phase;
            self.slot = 0;
        }
        let index = usize::from(sequence[self.slot]);
        let mut data = [0; 31];
        data[..18].copy_from_slice(&SERVICE);
        data[18] = (phase << 5) | index as u8;
        if index <= LAST {
            let start = index * PIECE;
            data[19..].copy_from_slice(&frame[start..start + PIECE]);
        } else {
            xor_group(frame, index, None, &mut data[19..]);
        }
        self.slot = (self.slot + 1) % sequence.len();
        self.due = now.saturating_add(HOLD_MS);
        Some(data)
    }
}

/// Reassemble one private advertiser's frames. Drop with the active search.
struct Receiver {
    address: Option<[u8; 6]>,
    frame: Frame,
    parity: [Option<[u8; PIECE]>; 4],
    common: u16,
    tail: u8,
    phase: u8,
    delivered: Option<u8>,
}

impl Default for Receiver {
    fn default() -> Self {
        Self {
            address: None,
            frame: [0; size_of::<Frame>()],
            parity: [None; 4],
            common: 0,
            tail: 0,
            phase: HELLO,
            delivered: None,
        }
    }
}

impl Receiver {
    /// Read a complete HCI LE Advertising Report, including batched reports.
    fn receive(&mut self, event: &[u8]) {
        beacon::reports(event, |address, data| self.insert(address, data));
    }

    fn insert(&mut self, address: [u8; 6], data: &[u8; 31]) {
        if !data.starts_with(&SERVICE) || self.address.is_some_and(|peer| peer != address) {
            return;
        }
        let phase = data[18] >> 5;
        let index = usize::from(data[18] & 31);
        let bytes = data.last_chunk::<PIECE>().expect("fixed advertising data");
        if !matches!(
            (phase, index),
            (HELLO, 0..=SPLIT | 20 | 21) | (PROOF, 0..=23) | (RECEIPT, SPLIT..=LAST | 22 | 23)
        ) || (index == 0 && bytes[..5] != [MAGIC[0], MAGIC[1], VERSION, phase, BLE])
            || (phase == HELLO && index == SPLIT && bytes[COMMON % PIECE..] != [0; 8])
        {
            return;
        }
        self.address = Some(address);
        if phase > self.phase && matches!(index, SPLIT..=LAST | 22 | 23) {
            self.phase = phase;
            self.tail = 0;
            self.parity[2..].fill(None);
        }
        if index <= LAST {
            self.store(phase, index, bytes);
        } else if index < 22 || phase == self.phase {
            self.parity[index - 20] = Some(*bytes);
        }
    }

    fn repair(&mut self, index: usize) {
        let Some(mut recovered) = self.parity[index - 20] else {
            return;
        };
        let (kind, present) = if index < 22 {
            (HELLO, u32::from(self.common))
        } else {
            (self.phase, u32::from(self.tail) << SPLIT)
        };
        let mut missing = group(index).filter(|part| present & (1 << part) == 0);
        if let Some(part) = missing.next()
            && missing.next().is_none()
        {
            xor_group(&self.frame, index, Some(part), &mut recovered);
            self.store(kind, part, &recovered);
        }
    }

    fn store(&mut self, phase: u8, index: usize, bytes: &[u8]) {
        let start = index * PIECE;
        let end = start + PIECE;
        if index <= SPLIT && self.common & (1 << index) == 0 {
            let stop = end.min(COMMON);
            self.frame[start..stop].copy_from_slice(&bytes[..stop - start]);
            self.common |= 1 << index;
        }
        if phase != HELLO && phase == self.phase && index >= SPLIT {
            let from = start.max(COMMON);
            self.frame[from..end].copy_from_slice(&bytes[from - start..]);
            self.tail |= 1 << (index - SPLIT);
        }
    }

    /// Return each assembled phase once, in order. The common bytes of a
    /// proof also supply a missing hello, with its zero-padded tail restored.
    fn take(&mut self) -> Option<([u8; 6], Frame)> {
        let address = self.address?;
        // A peer can join mid-cycle and receive parity before the data.
        // Repair the tail first because it can also fill common piece 13.
        for index in [22, 23, 20, 21] {
            self.repair(index);
        }
        if self.common != (1 << (SPLIT + 1)) - 1 {
            return None;
        }
        let phase = match self.delivered {
            None => HELLO,
            Some(last) if self.phase > last && self.tail == (1 << (LAST - SPLIT + 1)) - 1 => {
                self.phase
            }
            _ => return None,
        };
        self.delivered = Some(phase);
        let mut frame = self.frame;
        frame[3] = phase;
        if phase == HELLO {
            frame[COMMON..].fill(0);
        }
        Some((address, frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nearby::{Gift, SEARCH_MS};
    use crate::verification::{Identity, Match};
    use familiar_core::{Species, Temperament};
    use zeroize::Zeroizing;

    const PEER: [u8; 6] = [1, 2, 3, 4, 5, 6];

    fn frame(phase: u8) -> Frame {
        let mut bytes = core::array::from_fn(|i| i as u8);
        bytes[..8].copy_from_slice(&[b'F', b'P', 4, phase, 2, 1, 0, 3]);
        if phase == HELLO {
            bytes[COMMON..].fill(0);
        } else {
            bytes[176..].fill(phase);
        }
        bytes
    }

    fn report(data: [u8; 31]) -> [u8; 46] {
        let mut event = [0; 46];
        event[..7].copy_from_slice(&[4, 0x3e, 43, 2, 1, 3, 1]);
        event[7..13].copy_from_slice(&PEER);
        event[13] = 31;
        event[14..45].copy_from_slice(&data);
        event
    }

    fn pass(phase: u8, count: usize) -> impl Iterator<Item = [u8; 31]> {
        let mut sender = Sender::default();
        (0..count).map(move |slot| {
            sender
                .advertise(slot as u64 * HOLD_MS, &frame(phase))
                .unwrap()
        })
    }

    #[test]
    fn malformed_or_legacy_beacons_cannot_claim_a_peer() {
        let mut rx = Receiver::default();
        let event = report(pass(HELLO, 1).next().unwrap());
        for len in 0..event.len() {
            rx.receive(&event[..len]);
        }
        for i in (0..7).chain(13..32).chain(33..38) {
            let mut bad = event;
            bad[i] ^= 1;
            rx.receive(&bad);
        }
        for tag in [14, 31, 32 + 24, 64, 96, 255] {
            let mut bad = event;
            bad[32] = tag;
            rx.receive(&bad);
        }
        let mut static_address = event;
        static_address[12] |= 0xc0;
        rx.receive(&static_address);
        rx.receive(&report(beacon::encode(*b"FP\x03.............")));
        assert_eq!(rx.address, None);
    }

    #[test]
    fn duplicates_and_a_second_private_peer_cannot_fill_a_hole() {
        let mut rx = Receiver::default();
        let mut pieces = pass(HELLO, 14);
        let first = pieces.next().unwrap();
        for data in pieces {
            rx.receive(&report(data));
            rx.receive(&report(data));
        }
        let mut third = report(first);
        third[7] += 1;
        rx.receive(&third);
        assert!(rx.take().is_none());
        rx.receive(&report(first));
        assert_eq!(rx.take(), Some((PEER, frame(HELLO))));
        rx.receive(&report(first));
        assert!(rx.take().is_none());
    }

    #[test]
    fn each_repair_group_restores_one_lost_piece_without_changing_the_frame() {
        for (phase, sequence) in [
            (HELLO, DISCOVERY),
            (PROOF, TARGETED),
            (RECEIPT, ACKNOWLEDGEMENT),
        ] {
            for &lost in sequence.iter().filter(|&&part| part <= LAST as u8) {
                let mut rx = Receiver::default();
                if phase == RECEIPT {
                    for data in pass(HELLO, 14) {
                        rx.receive(&report(data));
                    }
                }
                for data in pass(phase, sequence.len()) {
                    if data[18] & 31 != lost {
                        rx.receive(&report(data));
                    }
                }
                assert_eq!(rx.take(), Some((PEER, frame(HELLO))));
                if phase != HELLO {
                    assert_eq!(rx.take(), Some((PEER, frame(phase))), "missing {lost}");
                }
                assert!(rx.take().is_none());
            }
        }
    }

    #[test]
    fn proof_supplies_the_missing_hello_and_a_receipt_replaces_an_incomplete_proof() {
        let mut rx = Receiver::default();
        for data in pass(PROOF, TARGETED.len()).filter(|d| !matches!(d[18] & 31, 15..=18)) {
            rx.receive(&report(data));
        }
        assert_eq!(rx.take(), Some((PEER, frame(HELLO))));
        assert!(rx.take().is_none());
        for (receipt, stale) in pass(RECEIPT, 7).zip(pass(PROOF, 7)) {
            rx.receive(&report(receipt));
            rx.receive(&report(stale));
        }
        assert_eq!(rx.take(), Some((PEER, frame(RECEIPT))));
        assert!(rx.take().is_none());
    }

    #[test]
    fn a_phase_change_preserves_the_advertising_interval() {
        let mut tx = Sender::default();
        for (start, phase, first) in [(0, HELLO, 0), (130, PROOF, 13), (260, RECEIPT, 13)] {
            let packet = tx.advertise(start, &frame(phase)).unwrap();
            assert_eq!(packet[18], (phase << 5) | first);
            assert!(tx.advertise(start + 129, &frame(RECEIPT)).is_none());
        }
    }

    #[test]
    fn two_signed_swaps_finish_in_time_despite_a_late_start_and_missed_reports() {
        let starts = [0, 1_600];
        let gifts = [Gift::Bloom, Gift::Firefly];
        let species = [Species::Fox, Species::Kitten];
        let mut swaps = [0, 1].map(|i| {
            let id = i as u8 + 1;
            let key = Identity::development([42; 32], &Zeroizing::new([id; 32])).unwrap();
            Exchange::new(
                starts[i],
                key,
                Transport::Bluetooth,
                [id; 16],
                species[i],
                Temperament::Shy,
                Some(gifts[i]),
            )
            .and_then(Swap::new)
            .unwrap()
        });
        let mut beacons = [[0; 31]; 2];
        let mut finished = [false; 2];

        // Poll each watch every 30 ms. Their controllers repeat each slot
        // independently, with one report in seven lost in each direction.
        for now in (0..SEARCH_MS).step_by(10) {
            for i in 0..2 {
                if finished[i] || now < starts[i] {
                    continue;
                }
                let other = 1 - i;
                let age = now - starts[i];
                if age % 30 == 0 {
                    match swaps[i].poll(now) {
                        Step::Wait | Step::Send => {
                            if let Some(data) = swaps[i].advertise(now) {
                                beacons[i] = data;
                            }
                        }
                        Step::Met(visit) => {
                            assert_eq!(visit.matched(), Match::Development);
                            assert_eq!(visit.details().1, species[other]);
                            assert_eq!(visit.details().2, Some(gifts[other]));
                            finished[i] = true;
                            continue;
                        }
                        step => panic!("unexpected result {step:?} at {now} ms"),
                    }
                }
                let interval = [100, 110][i];
                if now >= starts[other] && age % interval == 0 && age / interval % 7 != 3 {
                    let mut event = report(beacons[i]);
                    event[7] = i as u8 + 1;
                    swaps[other].receive(&event);
                }
            }
        }
        assert_eq!(finished, [true, true]);
    }
}
