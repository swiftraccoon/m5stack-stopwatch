use super::*;
use crate::{DEPTH_PIXELS, Screen};
use familiar_social::verification::Transport;

mod verified;

fn tap(session: &mut Session, x: u16, y: u16) {
    let now = session.now_ms;
    session.update(now + 80, false, false, Some((x, y)));
    session.update(now + 160, false, false, None);
    session.update(now + 240, false, false, None);
}

fn open() -> Session {
    let mut pet = Session::new(7);
    tap(&mut pet, 116, 205);
    tap(&mut pet, 116, 185);
    assert!(pet.nest.open);
    pet
}

fn rest(pet: &mut Session, duration: u64) {
    pet.screen_off(true);
    pet.update(pet.now_ms + duration, false, false, None);
    pet.screen_off(false);
}

#[test]
fn a_quiet_return_is_worth_the_same_on_a_cable_or_away() {
    for (external, minute, find) in [
        (true, None, Find::Blossom),
        (false, Some(420), Find::Berry),
        (true, Some(1260), Find::Firefly),
        (false, Some(419), Find::Firefly),
    ] {
        let mut pet = open();
        let original = *pet.pet();
        pet.observe_watch(Some(Supply::new(external, Some(4000))), minute);
        tap(&mut pet, 89, 185);
        assert_eq!(pet.display(), (Display::Off, 0));
        assert_eq!(pet.pet(), &original);
        rest(&mut pet, GROW_MS - 1);
        assert!(!pet.nest.available());
        rest(&mut pet, GROW_MS);
        assert_eq!(pet.nest.ready, Some(find));
        assert_eq!(pet.pet.progress.stars, 0);
        tap(&mut pet, 116, 189);
        assert_eq!(pet.pet.progress.stars, 3);
        assert_eq!(pet.pet.progress.wish, original.progress.wish);
        assert!(pet.nest.ready.is_none());
        assert_eq!(pet.fireflies().is_some(), find == Find::Firefly);
        assert_eq!(pet.display().0, Display::Active);
    }
}

#[test]
fn a_pending_find_survives_source_changes_and_cannot_stack() {
    let mut pet = Session::new(1);
    rest(&mut pet, GROW_MS);
    pet.observe_watch(Some(Supply::new(false, Some(3900))), Some(9999));
    assert!(!pet.night());
    rest(&mut pet, GROW_MS);
    assert_eq!(pet.nest.ready, Some(Find::Blossom));
    pet.pet.asleep = true;
    assert!(!pet.collect_find());
    pet.pet.asleep = false;
    assert!(pet.collect_find());
    assert!(!pet.collect_find());
    rest(&mut pet, COOLDOWN_MS - 1);
    assert!(pet.nest.ready.is_none());
    rest(&mut pet, GROW_MS);
    assert_eq!(pet.nest.ready, Some(Find::Berry));
    pet.pet.progress.stars = familiar_core::Progress::MAX_STARS;
    assert!(pet.collect_find());
    assert!(pet.play.reward.is_none());
}

#[test]
fn cancelled_or_late_samples_cannot_invite_a_swarm() {
    let mut pet = open();
    tap(&mut pet, 83, 145);
    assert!(!pet.listening());
    pet.hear(100);
    assert_eq!(pet.fireflies(), None);
    tap(&mut pet, 116, 130);
    assert!(pet.listening());
    tap(&mut pet, 116, 180);
    pet.hear(100);
    assert_eq!(pet.fireflies(), None);
    tap(&mut pet, 83, 145);
    tap(&mut pet, 116, 130);
    pet.update(pet.now_ms + 901, false, false, None);
    assert!(!pet.listening());
    pet.hear(100);
    assert_eq!(pet.fireflies(), None);
}

#[test]
fn reserve_stops_optional_hardware_without_changing_the_switches() {
    let mut pet = open();
    pet.enable_nearby();
    tap(&mut pet, 116, 96);
    tap(&mut pet, 116, 120);
    tap(&mut pet, 149, 145);
    tap(&mut pet, 116, 74);
    let low = Some(Supply::new(false, Some(3450)));
    pet.observe_watch(low, None);
    assert!(pet.searching_nearby());
    assert_eq!(pet.feedback_enabled(), (true, true));
    pet.observe_watch(low, None);
    assert!(!pet.searching_nearby());
    assert_eq!(pet.feedback_enabled(), (false, false));
    pet.update(pet.now_ms + 50, false, false, None);
    pet.observe_watch(Some(Supply::new(true, None)), None);
    assert!(!pet.searching_nearby());
    assert_eq!(pet.feedback_enabled(), (true, true));
}

#[test]
fn only_fresh_confirmed_meetings_grant_stars() {
    let mut pet = open();
    tap(&mut pet, 149, 145);
    assert!(!pet.searching_nearby());
    pet.enable_nearby();
    tap(&mut pet, 149, 145);
    tap(&mut pet, 116, 74);
    assert!(pet.searching_nearby());
    pet.update(pet.now_ms + SEARCH_MS, false, false, None);
    pet.meet(PlaydateOutcome::Chase, Species::Kitten);
    assert_eq!(pet.pet.progress.stars, 0);
    for outcome in [
        PlaydateOutcome::Sniff,
        PlaydateOutcome::Chase,
        PlaydateOutcome::Groom,
        PlaydateOutcome::Gift,
    ] {
        tap(&mut pet, 116, 180);
        tap(&mut pet, 149, 145);
        tap(&mut pet, 116, 74);
        assert!(pet.searching_nearby());
        let before = pet.pet.progress.stars;
        pet.meet(outcome, Species::Kitten);
        pet.meet(PlaydateOutcome::Sniff, Species::Fox);
        assert!(!pet.searching_nearby());
        assert_eq!(pet.pet.progress.stars, before);
        tap(&mut pet, 116, 154);
        let Page::Together(visit, _) = pet.nest.page else {
            panic!("expected an accepted playdate");
        };
        assert_eq!(visit.outcome, outcome);
        assert_eq!(visit.species, Species::Kitten);
        assert_eq!(pet.pet.progress.stars, 3);
        assert_eq!(pet.species(), Species::Fox);
    }
}

#[test]
fn a_borrowed_depth_buffer_produces_the_same_frames_as_internal_storage() {
    let mut scratch = [42; DEPTH_PIXELS];
    let mut borrowed = Screen::with_depth(&mut scratch);
    let mut internal = Screen::BLANK;
    let mut pet = Session::new(7);
    for t in [0, 100, 300, 800, 1000] {
        pet.update(t, false, t == 100, None);
        assert_eq!(borrowed.render(&pet).count(), internal.render(&pet).count());
        for y in (0..466).step_by(2) {
            for x in (0..466).step_by(2) {
                assert_eq!(borrowed.pixel(x, y), internal.pixel(x, y));
            }
        }
    }
    assert!(pet.playing());
}

fn links() -> Session {
    let mut pet = open();
    pet.enable_links(true, true);
    tap(&mut pet, 149, 145);
    assert_eq!(pet.link(), None);
    pet
}

#[test]
fn each_swap_waits_for_a_choice_and_shows_only_its_own_gift() {
    for (y, transport) in [(101, Link::Playdate), (128, Link::Bluetooth)] {
        let mut pet = links();
        tap(&mut pet, 116, y);
        assert_eq!(pet.link(), None);
        tap(&mut pet, 116, 101);
        assert_eq!(pet.link(), Some(transport));
        assert_eq!(pet.offering(), Some(Gift::Berry));
        pet.meet(PlaydateOutcome::Chase, Species::Kitten);
        assert_eq!(pet.link(), Some(transport));
        let memories = pet.memory_bytes();
        pet.exchange(PlaydateOutcome::Chase, Species::Kitten, Some(Gift::Firefly));
        assert_eq!(pet.link(), None);
        assert_eq!(pet.nest.links.keepsake, None);
        assert_eq!(pet.memory_bytes(), memories);
        assert_eq!(pet.pet.progress.stars, 0);
        tap(&mut pet, 116, 154);
        assert_eq!(pet.nest.links.keepsake, Some(Find::Firefly));
        assert_eq!(pet.pet.progress.stars, 3);
        assert_eq!(pet.memory(0), Some((Context::Firefly, 0)));
        assert_eq!(pet.memory(1), Some((Context::Friend, 0)));
        tap(&mut pet, 116, 180);
        tap(&mut pet, 149, 145);
        tap(&mut pet, 116, 74);
        pet.exchange(PlaydateOutcome::Groom, Species::Kitten, None);
        tap(&mut pet, 116, 154);
        assert!(matches!(
            pet.nest.page,
            Page::Together(Visit { gift: None, .. }, 0)
        ));
    }
}

fn pending_gift() -> Session {
    let mut pet = links();
    tap(&mut pet, 116, 128);
    tap(&mut pet, 116, 101);
    let visit = verified::lab_visit(&pet, Transport::Bluetooth, Some(Gift::Berry));
    pet.verified_visit(visit);
    assert!(matches!(pet.nest.page, Page::Review(..)));
    pet
}

#[test]
fn a_touch_held_during_discovery_cannot_accept_a_result() {
    let mut pet = links();
    tap(&mut pet, 116, 74);
    let contact = Some((116, 154));
    pet.update(pet.now_ms + 20, false, false, contact);
    let visit = verified::lab_visit(&pet, Transport::EspNow, None);
    pet.verified_visit(visit);
    pet.update(pet.now_ms + 20, false, false, contact);
    pet.update(pet.now_ms + 20, false, false, None);
    assert!(matches!(pet.nest.page, Page::Review(..)));
    assert_eq!(pet.memory(0), None);
    assert_eq!(pet.nest.next_visit, 0);

    tap(&mut pet, 116, 154);
    let reward_time = pet.nest.next_visit;
    assert_eq!(reward_time, pet.now_ms - 80 + COOLDOWN_MS);
    let memories = pet.memory_bytes();
    let late = verified::lab_visit(&pet, Transport::EspNow, None);
    pet.verified_visit(late);
    tap(&mut pet, 116, 154);
    assert_eq!(pet.memory_bytes(), memories);
    assert_eq!(pet.nest.next_visit, reward_time);
    assert_eq!(pet.pet.progress.stars, 3);
}

#[test]
fn back_and_buttons_discard_a_visit_without_changing_the_last_gift() {
    for (a, b, touch) in [
        (false, false, Some((116, 180))),
        (true, false, None),
        (false, true, None),
    ] {
        let mut pet = pending_gift();
        pet.nest.links.keepsake = Some(Find::Berry);
        pet.update(pet.now_ms + 20, a, b, touch);
        pet.update(pet.now_ms + 20, false, false, None);
        assert_eq!(pet.nest.page, Page::Settings);
        assert_eq!(pet.nest.links.keepsake, Some(Find::Berry));
        assert_eq!(pet.nest.celebration, None);
        assert_eq!(pet.pet.progress.stars, 0);
        assert_eq!(pet.memory(0), None);
        assert_eq!(pet.nest.next_visit, 0);
    }
}

#[test]
fn timeout_or_reserve_while_accept_is_held_discards_the_result() {
    for reserve in [false, true] {
        let mut pet = pending_gift();
        let deadline = pet.now_ms + REVIEW_MS;
        pet.update(deadline - 100, false, false, Some((116, 154)));
        if reserve {
            for _ in 0..2 {
                pet.observe_watch(Some(Supply::new(false, Some(3450))), None);
            }
            assert!(pet.power_saving());
            pet.observe_watch(Some(Supply::new(true, None)), None);
        }
        let release = if reserve { deadline - 50 } else { deadline };
        pet.update(release, false, false, None);
        assert!(matches!(pet.nest.page, Page::Notice(_)));
        assert_eq!(pet.link(), None);
        assert_eq!(pet.nest.links.keepsake, None);
        assert_eq!(pet.memory(0), None);
        assert_eq!(pet.nest.next_visit, 0);
        assert_eq!(pet.pet.progress.stars, 0);
    }
}

#[test]
fn phone_only_rejects_all_watch_rows_and_still_hosts_the_phone() {
    let mut pet = open();
    pet.enable_phone_only();
    tap(&mut pet, 149, 145);
    for y in [74, 101, 128] {
        tap(&mut pet, 116, y);
        assert_eq!(pet.nest.page, Page::Links);
        assert_eq!(pet.link(), None);
        assert_eq!(pet.offering(), None);
        pet.meet(PlaydateOutcome::Chase, Species::Kitten);
        assert_eq!(pet.nest.page, Page::Links);
    }
    tap(&mut pet, 116, 155);
    assert_eq!(pet.link(), Some(Link::Phone));
    pet.phone_ready(42, familiar_social::cheer::Passphrase::from_random([5; 16]));
    pet.cheer();
    assert_eq!(pet.nest.links.cheered, Some(pet.now_ms));
    assert_eq!(pet.pet.progress.stars, 0);
}

#[test]
fn switching_to_phone_only_discards_watch_searches_and_unaccepted_gifts() {
    let mut playing = links();
    tap(&mut playing, 116, 74);
    let mut offering = links();
    tap(&mut offering, 116, 128);
    for mut pet in [playing, offering, pending_gift()] {
        pet.enable_phone_only();
        assert_eq!(pet.nest.page, Page::Links);
        assert_eq!(pet.link(), None);
        assert!(!pet.searching_nearby());
        pet.exchange(PlaydateOutcome::Gift, Species::Fox, Some(Gift::Bloom));
        assert_eq!(pet.nest.page, Page::Links);
        assert_eq!(pet.memory(0), None);
        assert!(pet.nest.links.keepsake.is_none());
    }
}

#[test]
fn phone_cheers_require_an_open_network_and_cannot_pay_or_extend_a_round() {
    let mut pet = links();
    tap(&mut pet, 116, 155);
    assert_eq!(pet.link(), Some(Link::Phone));
    pet.cheer();
    assert!(pet.nest.links.cheered.is_none());
    pet.phone_ready(
        123,
        familiar_social::cheer::Passphrase::from_random([3; 16]),
    );
    let start = pet.now_ms;
    pet.cheer();
    pet.update(start + 100, false, false, None);
    pet.cheer();
    assert_eq!(pet.nest.links.cheered, Some(start));
    pet.update(start + links::PHONE_MS - 500, false, false, None);
    pet.cheer();
    assert_eq!(pet.nest.links.cheered, Some(pet.now_ms));
    pet.update(start + links::PHONE_MS, false, false, None);
    assert_eq!(pet.link(), None);
    pet.phone_ready(
        100,
        familiar_social::cheer::Passphrase::from_random([3; 16]),
    );
    assert!(pet.nest.links.phone.is_none());
    assert_eq!(pet.pet.progress.stars, 0);
}

#[test]
fn toggling_the_join_screen_preserves_the_original_deadline() {
    let mut pet = links();
    tap(&mut pet, 116, 155);
    pet.phone_ready(42, familiar_social::cheer::Passphrase::from_random([5; 16]));
    let start = pet.now_ms;
    for _ in 0..3 {
        tap(&mut pet, 80, 181);
        assert_eq!(pet.link(), Some(Link::Phone));
    }
    pet.update(start + links::PHONE_MS, false, false, None);
    assert!(pet.link().is_none());
    assert!(pet.nest.links.phone.is_none());
}

#[test]
fn leaving_a_link_discards_connection_details_and_late_results() {
    for y in [74, 101, 128, 155] {
        let mut pet = links();
        tap(&mut pet, 116, y);
        if matches!(y, 101 | 128) {
            tap(&mut pet, 116, 128);
        }
        assert!(pet.link().is_some());
        pet.phone_ready(20, familiar_social::cheer::Passphrase::from_random([3; 16]));
        tap(&mut pet, 116, 180);
        assert_eq!(pet.link(), None);
        pet.exchange(PlaydateOutcome::Gift, Species::Kitten, Some(Gift::Bloom));
        pet.cheer();
        assert!(pet.nest.links.phone.is_none());
        assert!(pet.nest.links.keepsake.is_none());
        assert!(pet.nest.links.cheered.is_none());
        assert_eq!(pet.pet.progress.stars, 0);
    }
}

#[test]
fn the_moth_needs_a_quiet_unplugged_visit_with_recent_readings() {
    for interrupt in [
        None,
        Some(None),
        Some(Some(Supply::new(true, Some(3960)))),
        Some(Some(Supply::new(false, Some(3490)))),
    ] {
        let mut pet = Session::new(7);
        let pack = Some(Supply::new(false, Some(3900)));
        pet.screen_off(true);
        for t in (0..=GROW_MS).step_by(30_000) {
            pet.update(t, false, false, None);
            pet.observe_watch(
                if t == 120_000 {
                    interrupt.unwrap_or(pack)
                } else {
                    pack
                },
                None,
            );
        }
        pet.screen_off(false);
        assert!(pet.collect_find());
        assert_eq!(pet.nest.moth, interrupt.is_none());
        assert_eq!(pet.pet.progress.stars, 3);
        let mut screen = Screen::BLANK;
        for t in [0, 210, 600, 1600] {
            pet.update(GROW_MS + t, false, false, None);
            assert!(screen.render(&pet).next().is_some());
        }
    }
}

#[test]
fn goodbye_clears_phone_details_and_restores_the_normal_blank_deadline() {
    let mut pet = links();
    tap(&mut pet, 116, 155);
    pet.phone_ready(
        4001,
        familiar_social::cheer::Passphrase::from_random([3; 16]),
    );
    pet.pet.alive = false;
    pet.update(pet.now_ms + 20, false, false, None);
    assert_eq!(pet.link(), None);
    assert!(pet.nest.links.phone.is_none());
    pet.update(pet.now_ms + 120_000, false, false, None);
    assert_eq!(pet.display().0, Display::Off);
}

#[test]
fn timer_sleep_requires_three_minutes_of_actual_uninterrupted_blanking() {
    let mut pet = Session::new(7);
    pet.update(180_000, false, false, None);
    assert!(!pet.extended_rest());
    pet.screen_off(true);
    pet.update(359_999, false, false, None);
    assert!(!pet.extended_rest());
    pet.update(360_000, false, false, None);
    assert!(pet.extended_rest());
    pet.update(360_040, true, false, None);
    assert!(!pet.extended_rest());
    pet.screen_off(false);
    assert!(!pet.extended_rest());
}
