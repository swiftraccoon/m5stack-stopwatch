use super::*;
use crate::TICK_MS;
use familiar_core::{BABY_TICKS, Progress, checkpoint::Checkpoint};

fn tap(s: &mut Session, x: u16, y: u16) -> Option<CareAction> {
    let a = s.update(s.now_ms + 50, false, false, Some((x, y)));
    let b = s.update(s.now_ms + 60, false, false, None);
    assert!(a.is_none() || b.is_none());
    a.or(b)
}

fn start(s: &mut Session) {
    tap(s, 116, 213);
    assert!(s.friend_card().is_some());
    tap(s, 116, 180);
    assert!(s.seeking());
}

fn unlocked(pet: &Pet, name: &str) -> bool {
    FRIENDS
        .iter()
        .find(|friend| friend.name == name)
        .unwrap()
        .unlocked(pet)
}

#[test]
fn friends_arrive_at_their_own_milestones() {
    let mut pet = Session::new(7).pet;
    pet.bond = 5;
    pet.progress.best = 39;
    pet.advance(BABY_TICKS - 1);
    assert!(unlocked(&pet, "HONEY"));
    assert!(!unlocked(&pet, "POPPY"));
    pet.bond += 1;
    assert!(unlocked(&pet, "POPPY"));
    assert!(!unlocked(&pet, "SPARK"));
    pet.progress.best += 1;
    assert!(unlocked(&pet, "SPARK"));
    assert!(!unlocked(&pet, "SKYE"));
    pet.progress.medals = [1, 0, 0];
    assert!(unlocked(&pet, "SKYE"));
    assert!(!unlocked(&pet, "ECHO"));
    pet.advance(1);
    assert!(unlocked(&pet, "ECHO"));
    pet.progress.medals = [3, 3, 2];
    assert!(!unlocked(&pet, "NOVA"));
    pet.progress.medals[2] = 3;
    assert!(unlocked(&pet, "NOVA"));
}

#[test]
fn milestones_survive_a_checkpoint_and_rehatching_clears_the_album() {
    let mut pet = Session::new(7).pet;
    pet.bond = 6;
    pet.progress.best = 40;
    pet.advance(BABY_TICKS);
    pet.progress.medals = [3; 3];
    let bytes = Checkpoint {
        pet,
        generation: 3,
        elapsed_ms: 4500,
    }
    .encode()
    .unwrap();
    let restored = Checkpoint::decode(&bytes).unwrap();
    let mut s = Session::resume(restored.pet, restored.elapsed_ms);
    for friend in FRIENDS {
        assert_eq!(
            friend.unlocked(&s.pet),
            friend.unlocked(&pet),
            "{}",
            friend.name
        );
    }
    s.update(TICK_MS * 1000, true, true, None);
    s.update(TICK_MS * 1000 + 3000, true, true, None);
    assert!(s.pet.alive);
    assert!(
        FRIENDS
            .iter()
            .skip(1)
            .all(|friend| !friend.unlocked(&s.pet))
    );
    assert_eq!(s.play.visit.guest(&s.pet), 0);
}

#[test]
fn album_arrows_visit_every_card_and_wrap_in_both_directions() {
    let mut session = Session::new(7);
    tap(&mut session, 116, 213);
    for index in 0..FRIENDS.len() {
        assert_eq!(session.friend_card(), Some(index as u8));
        tap(&mut session, 205, 107);
    }
    assert_eq!(session.friend_card(), Some(0));
    for index in (0..FRIENDS.len()).rev() {
        tap(&mut session, 27, 107);
        assert_eq!(session.friend_card(), Some(index as u8));
    }
}

#[test]
fn visitor_hit_follows_the_wings_and_does_not_capture_a_stroke_or_lost_touch() {
    for t in [0, 1960, 3810, 5000, 8200, 10900] {
        let mut s = Session::new(7);
        let pos = crate::garden::flight(t);
        let point = Some((36 + pos.x as u16, 36 + pos.y as u16));
        s.update(t, false, false, point);
        s.update(t + 400, false, false, None);
        assert_eq!(s.friend_card(), Some(0), "flight at {t}");
    }
    let mut s = Session::new(7);
    s.update(0, false, false, Some((65, 52)));
    s.cancel_touch();
    s.update(50, false, false, None);
    assert!(s.play.home());
    s.update(100, false, false, Some((116, 116)));
    s.update(250, false, false, Some((65, 107)));
    assert_eq!(s.update(300, false, false, None), Some(CareAction::Pet));
    assert!(s.play.home());
    assert_eq!(tap(&mut s, 39, 66), Some(CareAction::Feed));
}

#[test]
fn only_inviting_an_unlocked_friend_changes_the_visit() {
    let mut s = Session::new(7);
    let original = s.pet;
    tap(&mut s, 116, 213);
    tap(&mut s, 27, 107);
    let last = (FRIENDS.len() - 1) as u8;
    assert_eq!(s.friend_card(), Some(last));
    tap(&mut s, 116, 99);
    tap(&mut s, 116, 180);
    assert_eq!(s.friend_card(), Some(last));
    tap(&mut s, 59, 33);
    assert!(s.play.home());
    assert_eq!(s.pet, original);
    for _ in 0..2 {
        tap(&mut s, 116, 116);
    }
    assert_eq!(s.play.visit.guest(&s.pet), 1);
    assert!(s.play.visit.arriving(s.now_ms));
    tap(&mut s, 116, 213);
    assert_eq!(s.friend_card(), Some(1));
    tap(&mut s, 27, 107);
    let before = s.pet;
    tap(&mut s, 116, 205);
    assert!(s.play.home());
    assert_eq!(s.play.visit.guest(&s.pet), 0);
    assert_eq!(s.pet, before);
    s.update(TICK_MS, false, false, None);
    assert_eq!(s.play.visit.guest(&s.pet), 1);
}

#[test]
fn an_early_held_press_cannot_count_and_a_quit_or_idle_game_is_read_only() {
    let mut s = Session::new(7);
    let before = s.pet;
    start(&mut s);
    let start_ms = s.play.since;
    s.update(start_ms + 2000, false, true, None);
    s.update(start_ms + 4000, false, true, None);
    assert!(s.hideout().is_some());
    s.update(start_ms + 4050, false, false, None);
    let slot = s.hideout().unwrap();
    tap(&mut s, 54 + 62 * u16::from(slot), 143);
    assert!(s.hideout().is_none());
    tap(&mut s, 59, 33);
    assert!(s.play.home());
    assert_eq!(s.pet, before);
    start(&mut s);
    s.update(s.now_ms + 39000, false, false, None);
    assert_eq!(s.found(), Some(0));
    s.update(s.now_ms + 12500, false, false, None);
    assert!(s.play.home());
    assert_eq!(s.pet, before);
}

#[test]
fn only_successful_finds_pay_once_and_the_wish_is_fixed_at_start() {
    for hits in 0..=3 {
        let mut s = Session::new(7);
        s.pet.progress.wish = 4;
        s.pet.needs.fullness = familiar_core::NEED_OK;
        s.tick_ms = (TICK_MS - 2000) as u32;
        tap(&mut s, 116, 190);
        assert_eq!(s.friend_card(), Some(0));
        tap(&mut s, 116, 181);
        for round in 0..3 {
            while s.hideout().is_none() {
                assert!(s.seeking());
                s.update(s.now_ms + 80, false, false, None);
            }
            let slot = (s.hideout().unwrap() + u8::from(round >= hits)) % 3;
            tap(&mut s, 54 + 62 * u16::from(slot), 143);
            tap(&mut s, 54 + 62 * u16::from(slot), 143);
        }
        let action = s.update(s.now_ms + 1500, false, false, None);
        assert_eq!(action, (hits > 0).then_some(CareAction::Play));
        assert_eq!(s.found(), Some(hits));
        assert_eq!(s.pet.progress.stars, [0, 6, 9, 15][usize::from(hits)]);
        assert_eq!(s.pet.bond, if hits > 0 { 2 } else { 0 });
        assert_eq!(s.pet.progress.wish, if hits > 0 { 5 } else { 4 });
        let pet = s.pet;
        assert!(s.update(s.now_ms + 500, false, false, None).is_none());
        assert_eq!(s.pet, pet);
    }
}

#[test]
fn buttons_can_pick_every_slot_and_replay_without_exceeding_the_star_cap() {
    let mut s = Session::new(7);
    s.pet.progress.stars = Progress::MAX_STARS - 2;
    start(&mut s);
    for _ in 0..3 {
        while s.hideout().is_none() {
            assert!(s.seeking());
            s.update(s.now_ms + 100, false, false, None);
        }
        for _ in 0..(s.hideout().unwrap() + 2) % 3 {
            s.update(s.now_ms + 80, true, false, None);
            s.update(s.now_ms + 80, false, false, None);
        }
        s.update(s.now_ms + 80, false, true, None);
        s.update(s.now_ms + 80, false, false, None);
    }
    s.update(s.now_ms + 2400, false, false, None);
    assert_eq!(s.found(), Some(3));
    assert_eq!(s.pet.progress.stars, Progress::MAX_STARS);
    // Discard presses while the result is appearing. A fresh press replays.
    s.update(s.now_ms + 80, false, true, None);
    assert_eq!(s.found(), Some(3));
    s.update(s.now_ms + 90, false, false, None);
    s.update(s.now_ms + 300, false, true, None);
    assert!(s.seeking());
    s.update(s.now_ms + 100, true, true, None);
    s.update(s.now_ms + 700, true, true, None);
    assert!(s.play.home());
    assert_eq!(s.pet.bond, 2);
}
