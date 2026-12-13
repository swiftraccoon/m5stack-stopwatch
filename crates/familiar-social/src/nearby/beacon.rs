//! Private addresses, HCI advertising reports and the legacy v3 codec.
//! The watch uses [v4 fragments](crate::verification::fragments) exclusively.

use super::{Encounter, GIFT_VERSION, MAGIC, SIZE};

// 035046e3-6957-45f7-a8fa-2c45416d43d5 in Bluetooth little-endian order.
// The final three bytes come from the frame itself.
const PREFIX: [u8; 15] = [
    30, 0x21, 0xd5, 0x43, 0x6d, 0x41, 0x45, 0x2c, 0xfa, 0xa8, 0xf7, 0x45, 0x57, 0x69, 0xe3,
];

/// Make a non-resolvable private address in HCI byte order. The 46 random
/// bits must include both values. Reject an unusable entropy sample.
pub fn private_address(mut random: [u8; 6]) -> Option<[u8; 6]> {
    random[5] &= 0x3f;
    match random {
        [0, 0, 0, 0, 0, 0] | [255, 255, 255, 255, 255, 63] => None,
        _ => Some(random),
    }
}

/// Wrap a broadcast from an [`Encounter::with_gift`] search in service data.
pub fn encode(frame: [u8; SIZE]) -> [u8; 31] {
    let mut data = [0; 31];
    data[..PREFIX.len()].copy_from_slice(&PREFIX);
    data[PREFIX.len()..].copy_from_slice(&frame);
    data
}

/// Feed a complete HCI LE Advertising Report into a gift exchange. Only
/// nonconnectable Familiar beacons with private random addresses qualify.
pub fn receive(encounter: &mut Encounter, now: u64, event: &[u8]) {
    reports(event, |address, data| {
        let frame = &data[PREFIX.len()..];
        if data.starts_with(&PREFIX) && frame[..3] == [MAGIC[0], MAGIC[1], GIFT_VERSION] {
            encounter.receive(now, address, frame);
        }
    });
}

/// Yield complete 31-byte nonconnectable advertisements from private addresses.
/// The caller selects a protocol by checking the service UUID.
pub(crate) fn reports(event: &[u8], mut accept: impl FnMut([u8; 6], &[u8; 31])) {
    let [0x04, 0x3e, len, 0x02, count, payload @ ..] = event else {
        return;
    };
    if usize::from(*len) != event.len() - 3 || !complete(payload, *count) {
        return;
    }
    // One event may contain several reports. Never keep unrelated addresses.
    let mut reports = payload;
    for _ in 0..*count {
        let Some((header, rest)) = reports.split_first_chunk::<9>() else {
            return;
        };
        let Some((data, [_, tail @ ..])) = rest.split_at_checked(usize::from(header[8])) else {
            return;
        };
        reports = tail; // Skip the RSSI byte.
        if header[..2] != [0x03, 0x01] {
            continue;
        }
        let mut address = [0; 6];
        address.copy_from_slice(&header[2..8]);
        if private_address(address) == Some(address)
            && let Ok(advertisement) = data.try_into()
        {
            accept(address, advertisement);
        }
    }
}

// Validate the whole event before letting even its first report claim a peer.
// Each report has a nine-byte header, advertising data and one RSSI byte.
fn complete(mut payload: &[u8], count: u8) -> bool {
    for _ in 0..count {
        let Some(&size) = payload.get(8) else {
            return false;
        };
        let Some(tail) = payload.get(10 + usize::from(size)..) else {
            return false;
        };
        payload = tail;
    }
    payload.is_empty()
}

#[cfg(test)]
mod tests {
    use core::num::NonZeroU32;

    use familiar_core::{Species, Temperament};

    use super::*;
    use crate::nearby::{Action, Gift, Phase, SEARCH_MS};

    fn search(token: u32, gift: Gift) -> Encounter {
        Encounter::new(
            0,
            NonZeroU32::new(token).unwrap(),
            Species::Fox,
            Temperament::Shy,
        )
        .with_gift(gift)
    }

    fn report(id: u8, frame: [u8; SIZE]) -> [u8; 46] {
        let mut event = [0; 46];
        event[..14].copy_from_slice(&[4, 0x3e, 43, 2, 1, 3, 1, id, 3, 4, 5, 6, 7, 31]);
        event[14..45].copy_from_slice(&encode(frame));
        event[45] = 0xdd;
        event
    }

    #[test]
    fn private_address_sets_only_the_type_bits_and_rejects_degenerate_samples() {
        let sample = [1, 2, 3, 4, 5, 0xfe];
        assert_eq!(private_address(sample), Some([1, 2, 3, 4, 5, 0x3e]));
        assert_eq!(private_address([0; 6]), None);
        assert_eq!(private_address([0xff; 6]), None);
    }

    #[test]
    fn unrelated_and_truncated_reports_never_claim_a_search() {
        let mut local = search(1, Gift::Bloom);
        local.poll(0);
        let peer = search(2, Gift::Berry);
        let event = report(2, peer.local.encode(Phase::Discover, 0));
        for len in 0..event.len() {
            receive(&mut local, 1, &event[..len]);
        }
        // Damage event type, length, report type, address type, UUID or CRC.
        for i in (0..7).chain(13..32).chain([44]) {
            let mut bad = event;
            bad[i] ^= 1;
            receive(&mut local, 1, &bad);
        }
        let mut incomplete = event;
        incomplete[4] = 2;
        receive(&mut local, 1, &incomplete);
        let mut static_address = event;
        static_address[12] |= 0xc0;
        receive(&mut local, 1, &static_address);
        assert!(local.peer.is_none());

        let mut combined = [0; 87];
        combined[..46].copy_from_slice(&static_address);
        combined[46..].copy_from_slice(&event[5..]);
        combined[2] = 84;
        combined[4] = 2;
        receive(&mut local, 2, &combined);
        assert_eq!(local.peer, Some(([2, 3, 4, 5, 6, 7], peer.local)));
    }

    #[test]
    fn repeated_beacons_exchange_one_copy_each_despite_lost_reports() {
        let mut a = search(1, Gift::Firefly);
        let mut b = search(2, Gift::Berry);
        let mut first = [0; 46];
        let mut second = [0; 46];
        let mut visits = 0;
        for now in (0..SEARCH_MS).step_by(20) {
            for (sender, next, address) in [(&mut a, &mut first, 2), (&mut b, &mut second, 3)] {
                match sender.poll(now) {
                    Action::Broadcast(frame) => *next = report(address, frame),
                    Action::Met(..) => visits += 1,
                    Action::Wait => {}
                    Action::Expired => panic!("swap expired"),
                }
            }
            if now.is_multiple_of(100) {
                if !now.is_multiple_of(500) {
                    receive(&mut b, now, &first);
                }
                if !now.is_multiple_of(400) {
                    receive(&mut a, now, &second);
                }
            }
        }
        assert_eq!(visits, 2);
        assert_eq!(a.received_gift(), Some(Gift::Berry));
        assert_eq!(b.received_gift(), Some(Gift::Firefly));
    }
}
