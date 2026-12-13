//! Drive the same signed exchange as two development watches. Only Session
//! decides whether the result still belongs to an active search.

use familiar_social::verification::{Exchange, Identity, Match, Step, VerifiedVisit};
use zeroize::Zeroizing;

use super::*;

pub(super) fn lab_visit(
    pet: &Session,
    transport: Transport,
    offered: Option<Gift>,
) -> VerifiedVisit {
    let watch = |id, species, gift| {
        let identity = Identity::development([1; 32], &Zeroizing::new([id; 32])).unwrap();
        Exchange::new(
            0,
            identity,
            transport,
            [id; 16],
            species,
            pet.pet().temperament,
            gift,
        )
        .unwrap()
    };
    let mut local = watch(2, pet.species(), offered);
    let mut peer = watch(3, Species::Kitten, offered.map(|_| Gift::Bloom));
    for now in [0, 250, 500] {
        assert_eq!(local.poll(now), Step::Send);
        assert_eq!(peer.poll(now), Step::Send);
        let outgoing = *local.frame();
        local.receive(now + 1, [3; 6], peer.frame());
        peer.receive(now + 1, [2; 6], &outgoing);
    }
    let Step::Met(visit) = local.poll(3000) else {
        panic!("expected a signed receipt from the visiting kitten");
    };
    assert_eq!(visit.matched(), Match::Development);
    visit
}

fn assert_no_reward(pet: &Session) {
    assert_eq!(pet.pet.progress.stars, 0);
    assert_eq!(pet.nest.next_visit, 0);
    assert_eq!(pet.nest.links.keepsake, None);
    assert_eq!(pet.nest.celebration, None);
    assert_eq!(pet.memory(0), None);
}

#[test]
fn certified_visits_reject_a_valid_development_exchange() {
    let mut pet = open();
    pet.enable_certified_visits();
    tap(&mut pet, 149, 145);
    tap(&mut pet, 116, 74);
    assert_eq!(pet.link(), Some(Link::Playdate));
    let visit = lab_visit(&pet, Transport::EspNow, None);
    pet.verified_visit(visit);
    assert_eq!(pet.nest.page, Page::Notice("CHECK FAILED"));
    assert_eq!(pet.link(), None);
    tap(&mut pet, 116, 154);
    assert_no_reward(&pet);
}

#[test]
fn another_transport_or_local_offer_cannot_replace_or_extend_a_search() {
    let mut pet = links();
    tap(&mut pet, 116, 101);
    tap(&mut pet, 116, 101);
    assert_eq!(pet.link(), Some(Link::Playdate));
    assert_eq!(pet.offering(), Some(Gift::Berry));
    let searching = pet.nest.page;
    for (transport, offered) in [
        (Transport::Bluetooth, Some(Gift::Berry)),
        (Transport::EspNow, Some(Gift::Firefly)),
        (Transport::EspNow, None),
    ] {
        let other = lab_visit(&pet, transport, offered);
        pet.verified_visit(other);
        assert_eq!(pet.nest.page, searching);
        assert_no_reward(&pet);
    }

    let matching = lab_visit(&pet, Transport::EspNow, Some(Gift::Berry));
    pet.verified_visit(matching);
    assert!(matches!(pet.nest.page, Page::Review(..)));
    assert_no_reward(&pet);
}

#[test]
fn only_a_fresh_accept_releases_the_verified_gift_and_memories() {
    let mut pet = pending_gift();
    let Page::Review(_, visit) = pet.nest.page else {
        panic!("expected the consent prompt");
    };
    assert_eq!(visit.verification, Match::Development);
    assert_eq!(visit.species, Species::Kitten);
    assert_eq!(visit.gift, Some(Find::Blossom));
    assert_eq!(pet.link(), None);
    pet.verification_failed(); // A late failure cannot dismiss the prompt.
    pet.update(pet.now_ms + 80, false, false, Some((116, 154)));
    assert_no_reward(&pet);
    pet.update(pet.now_ms + 80, false, false, None);
    assert_eq!(pet.nest.page, Page::Together(visit, 3));
    assert_eq!(pet.pet.progress.stars, 3);
    assert_eq!(pet.nest.next_visit, pet.now_ms + COOLDOWN_MS);
    assert_eq!(pet.nest.links.keepsake, Some(Find::Blossom));
    assert_eq!(pet.memory(0), Some((Context::Bloom, 0)));
    assert_eq!(pet.memory(1), Some((Context::Friend, 0)));
}

#[test]
fn verification_failure_cancels_discovery_and_the_held_touch() {
    let mut pet = links();
    tap(&mut pet, 116, 74);
    pet.update(pet.now_ms + 20, false, false, Some((116, 154)));
    pet.verification_failed();
    pet.update(pet.now_ms + 20, false, false, None);
    assert_eq!(pet.nest.page, Page::Notice("CHECK FAILED"));
    assert_eq!(pet.link(), None);
    assert_no_reward(&pet);
}

#[test]
fn late_results_and_failures_cannot_reopen_an_ended_search() {
    let mut cancelled = links();
    tap(&mut cancelled, 116, 74);
    tap(&mut cancelled, 116, 180);
    assert_eq!(cancelled.nest.page, Page::Settings);

    let mut expired = links();
    tap(&mut expired, 116, 74);
    let Page::Searching(start, ..) = expired.nest.page else {
        panic!("expected a playdate search");
    };
    expired.update(start + SEARCH_MS, false, false, None);
    assert_eq!(expired.nest.page, Page::Notice("NO FRIEND YET"));

    let mut reserve = links();
    tap(&mut reserve, 116, 74);
    for _ in 0..2 {
        reserve.observe_watch(Some(Supply::new(false, Some(3450))), None);
    }
    assert!(reserve.power_saving());

    for mut pet in [cancelled, expired, reserve] {
        let page = pet.nest.page;
        assert_eq!(pet.link(), None);
        let visit = lab_visit(&pet, Transport::EspNow, None);
        pet.verified_visit(visit);
        pet.verification_failed();
        assert_eq!(pet.nest.page, page);
        assert_no_reward(&pet);
    }
}
