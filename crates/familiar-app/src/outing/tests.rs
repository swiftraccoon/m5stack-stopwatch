use super::*;
use familiar_core::checkpoint::Checkpoint;

fn touch(s: &mut Session, point: Option<(u16, u16)>) -> Option<CareAction> {
    s.update(s.now_ms + 60, false, false, point)
}

fn tap(s: &mut Session, x: u16, y: u16) -> Option<CareAction> {
    let down = touch(s, Some((x, y)));
    let up = touch(s, None);
    assert!(down.is_none() || up.is_none());
    down.or(up)
}

fn start(s: &mut Session) {
    tap(s, 209, 116);
    assert!(s.trail_map().is_some());
    tap(s, 116, 181);
    assert!(s.trail_jump().is_some());
}

fn complete(s: &mut Session) {
    while let Some(hold) = s.trail_jump() {
        s.update(s.now_ms + 25, hold, false, None);
    }
    assert!(s.trail_result().is_some());
}

#[test]
fn map_follows_medals_and_a_restart_preserves_snacks_without_replaying_the_run() {
    let mut s = Session::new(7);
    s.pet.progress.wish = 5;
    for (index, total) in [28, 36, 48].into_iter().enumerate() {
        let stars = s.pet.progress.stars;
        tap(&mut s, 209, 116);
        assert_eq!(s.trail_map(), Some(index as u8));
        tap(&mut s, 116, 181);
        complete(&mut s);
        assert_eq!(s.trail_result(), Some((total, 3)));
        assert_eq!(
            s.pet.progress.stars - stars,
            u16::from(total / 2) + 6 + if index == 0 { 3 } else { 0 }
        );
        assert_eq!(s.pet.progress.wish, 6);
        assert_eq!(s.pet.progress.medals[index], 3);
        let bytes = Checkpoint {
            generation: index as u32,
            pet: s.pet,
            elapsed_ms: s.tick_ms,
        }
        .encode()
        .unwrap();
        let restored = Checkpoint::decode(&bytes).unwrap();
        assert_eq!(restored.pet, s.pet);
        s = Session::resume(restored.pet, restored.elapsed_ms);
        assert!(s.play.home());
    }
    assert_eq!(s.pet.bond, 6);
    assert_eq!(s.pet.progress.best, 0);
    let stars = s.pet.progress.stars;
    start(&mut s);
    complete(&mut s);
    assert_eq!(s.pet.progress.stars - stars, 14);
    assert_eq!(s.pet.progress.medals, [3, 3, 3]);
}

#[test]
fn dragging_a_favorite_to_the_fox_awards_one_bite_and_no_extra_stars() {
    let mut s = Session::new(7);
    s.pet.needs.joy = 75;
    s.pet.needs.fullness = 23;
    s.pet.progress.medals = [1, 0, 0];
    s.pet.refresh_mood();
    tap(&mut s, 23, 116);
    assert!(s.picnicking());
    for point in [(97, 180), (89, 148), (116, 110)] {
        assert_eq!(touch(&mut s, Some(point)), None);
    }
    assert_eq!((s.pet.bond, s.pet.progress.stars), (0, 0));
    assert_eq!(touch(&mut s, None), Some(CareAction::Feed));
    assert_eq!((s.pet.bond, s.pet.progress.stars), (3, 3));
    assert_eq!((s.pet.needs.fullness, s.pet.needs.joy), (53, 85));
    assert_eq!(tap(&mut s, 97, 180), None);
    touch(&mut s, None);
    assert_eq!(s.pet.bond, 3);
    s.update(s.now_ms + 1600, false, false, None);
    assert_eq!(tap(&mut s, 59, 180), Some(CareAction::Feed));
    assert_eq!(s.pet.bond, 4);
    assert_eq!(s.pet.progress.medals, [1, 0, 0]);
}

#[test]
fn tapping_a_locked_region_or_fruit_and_losing_contact_are_read_only() {
    let mut s = Session::new(7);
    let original = s.pet;
    tap(&mut s, 209, 116);
    tap(&mut s, 206, 116);
    tap(&mut s, 116, 181);
    assert_eq!(s.trail_map(), Some(1));
    tap(&mut s, 59, 33);
    tap(&mut s, 23, 116);
    assert!(s.picnicking());
    tap(&mut s, 97, 180);
    touch(&mut s, Some((59, 180)));
    touch(&mut s, Some((116, 112)));
    s.cancel_touch();
    touch(&mut s, None);
    touch(&mut s, Some((59, 180)));
    touch(&mut s, Some((200, 114)));
    touch(&mut s, None);
    s.update(s.now_ms + 20000, false, false, None);
    assert!(s.play.home());
    assert_eq!(s.pet, original);
}

#[test]
fn canceled_or_idle_runs_do_not_farm_stars_or_consume_energy() {
    let mut s = Session::new(6);
    let original = s.pet;
    start(&mut s);
    let start_ms = s.now_ms;
    while s.now_ms - start_ms < 3300 {
        let jump = s.trail_jump().unwrap();
        s.update(s.now_ms + 20, jump, false, None);
    }
    touch(&mut s, None);
    tap(&mut s, 59, 33);
    assert!(s.play.home());
    assert_eq!(s.pet, original);
    start(&mut s);
    s.update(s.now_ms + 19000, false, false, None);
    assert_eq!(s.trail_result(), Some((0, 0)));
    s.update(s.now_ms + 12000, false, false, None);
    assert!(s.play.home());
    assert_eq!(s.pet, original);
}

#[test]
fn a_lesser_medal_never_replaces_gold() {
    let mut s = Session::new(7);
    s.pet.progress.medals = [3, 0, 0];
    s.depart(0);
    let start = s.now_ms;
    touch(&mut s, None);
    while s.now_ms - start < 2500 {
        let jump = s.trail_jump().unwrap();
        s.update(s.now_ms + 25, jump, false, None);
    }
    s.update(start + 18000, false, false, None);
    assert_eq!(s.trail_result(), Some((2, 1)));
    assert_eq!(s.pet.progress.stars, 1);
    assert_eq!(s.pet.progress.medals, [3, 0, 0]);
}

#[test]
fn gold_requires_a_clean_run_and_four_fifths_of_the_fruit() {
    assert_eq!(award(1, 28, 7), 1);
    assert_eq!(award(14, 28, 2), 2);
    assert_eq!(award(22, 28, 0), 2);
    assert_eq!(award(23, 28, 1), 2);
    assert_eq!(award(23, 28, 0), 3);
    assert_eq!(award(48, 48, 0), 3);
    assert_eq!(award(43, 54, 0), 2);
    assert_eq!(award(44, 54, 0), 3);
    assert_eq!(award(54, 54, 0), 3);
}
