use super::*;
use crate::{Species, TICK_MS, starcatch::DURATION_MS};
use familiar_core::checkpoint::Checkpoint;
use familiar_drivers::display::Window;

fn tap(session: &mut Session, x: u16, y: u16) -> Option<CareAction> {
    let down = session.now_ms + 60;
    assert_eq!(session.update(down, false, false, Some((x, y))), None);
    session.update(down + 60, false, false, None)
}

fn start(session: &mut Session) {
    assert_eq!(tap(session, 193, 166), None);
    assert!(session.playing());
    assert!(session.next_lane().is_some());
}

fn lane(session: &Session) -> u8 {
    let Mode::Starcatch(round) = &session.play.mode else {
        panic!("expected Starcatch");
    };
    round.target()
}

#[test]
fn tilt_learns_the_resting_angle_and_ignores_bumps_and_threshold_jitter() {
    let mut game = Session::new(7);
    start(&mut game);
    let start = game.now_ms;
    for (elapsed, y, expected) in [
        (0, 300, 1),
        (50, 310, 1),
        (100, 300, 1),
        (140, 502, 1), // A single odd reading cannot steer.
        (180, 300, 1),
        (220, 510, 1),
        (260, 505, 2),
        (300, 430, 2), // Keep the right lane below the entry threshold.
        (340, 420, 2),
        (380, 376, 2),
        (420, 350, 1),
        (460, 85, 1),
        (500, i16::MIN, 1),
        (540, 80, 1),
        (580, 95, 0),
        (900, 450, 0), // Recalibrate after losing the sensor.
        (940, 450, 0),
        (1010, 450, 0),
        (1080, 450, 0),
    ] {
        game.update(start + elapsed, false, false, None);
        game.tilt([0, y, 940]);
        assert_eq!(lane(&game), expected, "at {elapsed} ms");
    }
}

#[test]
fn manual_steering_lasts_until_a_fresh_deliberate_tilt() {
    let mut game = Session::new(7);
    start(&mut game);
    let start = game.now_ms;
    for ms in (0..=1200).step_by(40) {
        let touch = (320..=400).contains(&ms).then_some((56, 150));
        let b = (920..1000).contains(&ms);
        game.update(start + ms, false, b, touch);
        let y = match ms {
            0..160 => 0,
            160..520 => 300,
            520..920 => -300,
            _ => 300,
        };
        game.tilt([0, y, 955]);
        if ms >= 320 {
            assert!(!game.wants_turn_assist());
        }
        let expected = match ms {
            0..200 => 1,
            200..320 => 2,
            320..920 => 0,
            _ => 1,
        };
        assert_eq!(lane(&game), expected, "at {ms} ms");
    }
    for ms in (1240..=1600).step_by(40) {
        game.update(start + ms, false, false, None);
        game.tilt([0, if ms < 1500 { 300 } else { 0 }, 955]);
    }
    assert_eq!(lane(&game), 0);
}

#[test]
fn only_a_fresh_roll_in_the_direction_of_travel_can_advance_a_lane_change() {
    for (z, rate, age, early) in [
        (950, -145, 0, true),
        (-950, 145, 33, true),
        (950, 145, 0, false),
        (950, -145, 55, false),
        (950, -65, 0, false),
    ] {
        let mut game = Session::new(7);
        assert!(!game.wants_turn_assist());
        start(&mut game);
        let start = game.now_ms;
        for (ms, y) in [(0, 0), (100, 0), (140, 245), (180, 250)] {
            game.update(start + ms, false, false, None);
            assert!(!game.wants_turn_assist());
            assert!(!game.sample_acceleration([0, y, z]));
        }
        assert!(game.wants_turn_assist());
        game.update(start + 270 - age, false, false, None);
        game.turn(rate);
        assert_eq!(lane(&game), 2);
        game.update(start + 270, false, false, None);
        assert!(!game.sample_acceleration([0, -220, z]));
        assert_eq!(lane(&game), if early { 0 } else { 2 });
        game.update(start + 310, false, false, None);
        assert!(!game.sample_acceleration([0, -235, z]));
        assert_eq!(lane(&game), 0);
        for ms in (350..=1750).step_by(100) {
            game.update(start + ms, false, false, None);
            game.tilt([0, -220, z]);
        }
        assert!(!game.wants_turn_assist());
    }
}

#[test]
fn resting_at_an_angle_cannot_farm_prizes() {
    let mut game = Session::new(7);
    let original = *game.pet();
    start(&mut game);
    let start = game.now_ms;
    for ms in (0..=DURATION_MS).step_by(40) {
        assert_eq!(game.update(start + ms, false, false, None), None);
        game.tilt([0, 410, 910]);
        assert!(!game.wants_turn_assist());
    }
    assert!(game.results());
    assert_eq!(*game.pet(), original);
}

// Follow visible prizes using touch, optionally sitting out the opening waves.
fn finish(session: &mut Session, wait_ms: u64) -> Results {
    let start = session.now_ms;
    let before = *session.pet();
    session.update(start + wait_ms, false, false, None);
    if session.next_lane() == Some(1) {
        // A late start can face a center prize. Steer away and back so the
        // pickup is earned even though the fox started in the right place.
        session.update(start + wait_ms + 10, false, false, Some((56, 165)));
    }
    for elapsed in (wait_ms + 40..DURATION_MS).step_by(80) {
        let touch = session
            .next_lane()
            .map(|lane| (56 + 60 * u16::from(lane), 165));
        assert_eq!(session.update(start + elapsed, false, false, touch), None);
    }
    assert_eq!(*session.pet(), before);
    assert_eq!(
        session.update(start + DURATION_MS, false, false, None),
        Some(CareAction::Play)
    );
    assert_eq!(session.next_lane(), None);
    let Mode::StarcatchResults(result) = session.play.mode else {
        panic!("expected a completed round");
    };
    result
}

fn restored(session: &Session) -> Session {
    let bytes = Checkpoint {
        pet: *session.pet(),
        elapsed_ms: session.tick_ms,
        generation: 1,
    }
    .encode()
    .unwrap();
    let saved = Checkpoint::decode(&bytes).unwrap();
    let loaded = Session::resume(saved.pet, saved.elapsed_ms);
    assert_eq!(loaded.pet(), session.pet());
    assert_eq!(loaded.tick_ms, session.tick_ms);
    assert!(loaded.play.home());
    loaded
}

#[test]
fn wish_then_perfect_game_unlocks_two_outfits_and_only_confirmed_choices_persist() {
    let mut session = Session::new(7);
    for _ in 0..2 {
        assert_eq!(tap(&mut session, 116, 116), Some(CareAction::Pet));
        assert_eq!(session.pet().progress.stars, 3);
        assert_eq!(session.pet().progress.wish, 1);
    }
    let mut expected = *session.pet();
    start(&mut session);
    let result = finish(&mut session, 0);
    assert_eq!(
        (result.score, result.best_combo, result.earned),
        (124, 25, 40)
    );
    assert!(result.record && result.wish);
    assert_eq!(result.unlock, Some(2));
    expected.apply(CareAction::Play);
    expected.progress = Progress {
        stars: 43,
        best: 124,
        outfit: 1,
        wish: 2,
        medals: [0; 3],
    };
    assert_eq!(*session.pet(), expected);

    session.update(session.now_ms + 400, false, false, None);
    assert_eq!(tap(&mut session, 116, 125), None);
    assert_eq!(session.preview(), Some(2));
    assert_eq!(session.outfit(), 2);
    assert_eq!(restored(&session).outfit(), 1);
    assert_eq!(tap(&mut session, 116, 116), None);
    assert_eq!(session.preview(), None);
    expected.progress.outfit = 2;
    assert_eq!(*restored(&session).pet(), expected);
}

#[test]
fn a_catch_wish_requires_the_requested_count_in_a_single_round() {
    let mut session = Session::new(9);
    assert_eq!(tap(&mut session, 116, 116), Some(CareAction::Pet));
    start(&mut session);
    // In the closing seconds, the last three arrivals are at 18.54, 19.08 and 19.60 s.
    for (wait, catches, wish) in [(18_800, 2, false), (18_800, 2, false), (18_200, 3, true)] {
        let result = finish(&mut session, wait);
        assert_eq!(result.best_combo, catches);
        assert_eq!(result.wish, wish);
        assert_eq!(session.pet().progress.wish, if wish { 2 } else { 1 });
        assert_eq!(result.earned, if wish { 7 } else { 2 });
        if !wish {
            session.update(session.now_ms + 400, false, true, None);
            assert!(session.playing());
        }
    }
    assert_eq!(session.pet().progress.stars, 14);
}

#[test]
fn an_arcade_game_cannot_fulfill_a_swipe_wish_and_stars_saturate() {
    let mut session = Session::new(8);
    session.pet.progress = Progress {
        stars: Progress::MAX_STARS - 1,
        best: 124,
        outfit: 5,
        wish: 6,
        medals: [0; 3],
    };
    start(&mut session);
    let result = finish(&mut session, 0);
    assert!(!result.record && !result.wish);
    assert_eq!((result.earned, result.unlock), (1, None));
    assert_eq!(session.pet().progress.wish, 6);
    let end = session.now_ms;
    session.update(end + 400, true, false, None);
    session.update(end + 460, false, false, None);
    assert!(session.play.home());
    session.update(end + 600, false, false, Some((116, 140)));
    session.update(end + 660, false, false, Some((116, 85)));
    assert_eq!(
        session.update(end + 720, false, false, None),
        Some(CareAction::Play)
    );
    assert!(session.play.home());
    assert_eq!(session.pet().progress.wish, 7);
    assert_eq!(session.pet().progress.stars, Progress::MAX_STARS);
    assert_eq!(restored(&session).outfit(), 5);
}

#[test]
fn locked_previews_wrap_and_time_out_without_equipping_or_granting_care() {
    let mut session = Session::new(4);
    let original = *session.pet();
    assert_eq!(tap(&mut session, 116, 25), None);
    assert_eq!(session.preview(), Some(0));
    assert_eq!(tap(&mut session, 36, 116), None);
    assert_eq!(session.preview(), Some(7));
    assert_eq!(tap(&mut session, 116, 116), None);
    assert_eq!(session.preview(), Some(7));
    assert_eq!(restored(&session).outfit(), 0);
    let last = session.last_activity;
    session.update(last + 14_999, false, false, None);
    assert_eq!(session.preview(), Some(7));
    session.update(last + 15_000, false, false, None);
    assert_eq!(session.preview(), None);
    assert_eq!(session.outfit(), 0);
    assert_eq!(*session.pet(), original);
    // The timeout sample itself was idle. The next contact is a fresh tap.
    assert_eq!(tap(&mut session, 39, 66), Some(CareAction::Feed));
}

fn open_pets(session: &mut Session) {
    assert_eq!(tap(session, 116, 26), None);
    assert_eq!(session.preview(), Some(session.pet().progress.outfit));
    assert_eq!(tap(session, 145, 23), None);
    assert_eq!(session.preview(), None);
    assert_eq!(
        session.wardrobe_selection(),
        Some(Selection::Pet(session.pet().species))
    );
}

#[test]
fn choosing_a_species_is_reversible_and_keeps_the_same_sleeping_pet() {
    let mut session = Session::new(7);
    session.pet.advance(4);
    session.pet.progress = Progress {
        stars: 64,
        best: 98,
        outfit: 3,
        wish: 5,
        medals: [3, 2, 0],
    };
    assert_eq!(tap(&mut session, 193, 66), Some(CareAction::Rest));
    assert!(session.pet().asleep);
    let original = *session.pet();
    for (arrow, y, species) in [(211, 189, Species::Kitten), (21, 116, Species::Fox)] {
        open_pets(&mut session);
        assert_eq!(tap(&mut session, arrow, 116), None);
        assert_eq!(session.species(), species);
        assert_eq!(session.outfit(), original.progress.outfit);
        assert_eq!(restored(&session).species(), session.pet().species);
        assert_ne!(session.pet().species, species);
        assert_eq!(tap(&mut session, 116, y), None);
        assert!(session.play.home());
        session = restored(&session);
        let expected = Pet {
            species,
            ..original
        };
        assert_eq!(*session.pet(), expected);
    }
}

#[test]
fn changing_tabs_discards_unconfirmed_choices_and_repaints_the_header() {
    let mut session = Session::new(7);
    let mut screen = crate::Screen::BLANK;
    let original = *session.pet();
    for (x, y, expected) in [
        (116, 26, Selection::Outfit(0)),
        (21, 116, Selection::Outfit(7)),
        (145, 23, Selection::Pet(Species::Fox)),
        (211, 116, Selection::Pet(Species::Kitten)),
        (87, 23, Selection::Outfit(0)),
        (145, 23, Selection::Pet(Species::Fox)),
    ] {
        assert_eq!(tap(&mut session, x, y), None);
        assert_eq!(session.wardrobe_selection(), Some(expected));
        assert_eq!(*session.pet(), original);
        if matches!(expected, Selection::Pet(_)) {
            assert_eq!(session.outfit(), original.progress.outfit);
        }
        assert!(screen.render(&session).eq([Window::FULL]));
        assert_eq!(screen.render(&session).count(), 0);
    }
}

#[test]
fn held_controls_and_interrupted_taps_cannot_choose_a_pet() {
    let mut session = Session::new(7);
    let original = *session.pet();
    open_pets(&mut session);
    let center = Some((116, 116));
    for (a, b, touch, species) in [
        (false, true, None, Species::Kitten),
        (true, false, None, Species::Fox),
        (false, false, Some((211, 116)), Species::Kitten),
    ] {
        let start = session.now_ms;
        session.update(start + 60, a, b, touch);
        session.update(start + 700, a, b, touch);
        session.update(start + 750, false, false, center);
        assert_eq!(session.update(start + 810, false, false, None), None);
        assert_eq!(session.species(), species);
        assert_eq!(*session.pet(), original);
    }
    for interruption in [Some((21, 116)), None] {
        let start = session.now_ms;
        session.update(start + 60, false, false, center);
        assert_eq!(*session.pet(), original);
        if interruption.is_none() {
            session.cancel_touch();
        }
        session.update(start + 120, false, false, interruption);
        assert_eq!(session.update(start + 180, false, false, None), None);
        assert_eq!(
            session.wardrobe_selection(),
            Some(Selection::Pet(Species::Kitten))
        );
        assert_eq!(*session.pet(), original);
    }
    assert_eq!(tap(&mut session, 116, 116), None);
    assert_eq!(session.pet().species, Species::Kitten);
}

#[test]
fn back_timeout_and_the_button_chord_leave_the_species_unchanged() {
    fn assert_discarded(exit: impl FnOnce(&mut Session)) {
        let mut session = Session::new(7);
        let original = *session.pet();
        open_pets(&mut session);
        assert_eq!(tap(&mut session, 211, 116), None);
        assert_eq!(session.species(), Species::Kitten);
        exit(&mut session);
        assert!(session.play.home());
        assert_eq!(session.species(), Species::Fox);
        assert_eq!(*session.pet(), original);
    }
    assert_discarded(|session| assert_eq!(tap(session, 116, 214), None));
    assert_discarded(|session| {
        session.update(session.last_activity + 15_000, false, false, None);
    });
    assert_discarded(|session| {
        let start = session.now_ms;
        session.update(start + 60, true, true, None);
        session.update(start + 660, true, true, None);
        session.update(start + 720, false, true, None);
        assert_eq!(session.update(start + 780, false, false, None), None);
    });
}

#[test]
fn held_replay_tap_cannot_steer_and_idle_games_award_nothing() {
    let mut session = Session::new(7);
    let original = *session.pet();
    session.update(0, false, true, None);
    assert_eq!(session.update(80, false, false, None), None);
    assert!(session.playing());
    let end = 80 + DURATION_MS;
    assert_eq!(session.update(end, false, false, None), None);
    assert!(session.results());
    let replay = Some((166, 175));
    for delay in [100, 400] {
        session.update(end + delay, false, false, replay);
        assert!(session.results());
    }
    session.update(end + 460, false, false, None);
    let restart = end + 560;
    session.update(restart, false, false, replay);
    session.update(restart + 1800, false, false, replay);
    let Mode::Starcatch(ref round) = session.play.mode else {
        panic!("expected replay");
    };
    assert_eq!((round.target(), round.caught), (1, 0));
    session.update(restart + 1900, false, false, None);
    let end = restart + DURATION_MS;
    assert_eq!(session.update(end, false, false, None), None);
    session.update(end + 9999, false, false, None);
    assert!(session.results());
    session.update(end + 10_000, false, false, None);
    assert!(session.play.home());
    assert_eq!(*session.pet(), original);
    assert_eq!(tap(&mut session, 116, 116), Some(CareAction::Pet));
}

#[test]
fn results_timeout_consumes_a_contact_held_across_the_transition() {
    let mut session = Session::new(7);
    start(&mut session);
    let end = session.now_ms + DURATION_MS;
    let finger = Some((116, 116));
    session.update(end, false, false, finger);
    assert!(session.results());
    session.update(end + 10_000, false, false, finger);
    assert!(session.play.home());
    session.update(end + 10_060, false, false, finger);
    assert_eq!(session.update(end + 10_120, false, false, None), None);
    assert_eq!(session.pet().bond, 0);
    assert_eq!(tap(&mut session, 116, 116), Some(CareAction::Pet));
}

#[test]
fn aborting_with_buttons_or_touch_discards_catches_and_consumes_the_gesture() {
    for buttons in [true, false] {
        let mut session = Session::new(7);
        let original = *session.pet();
        start(&mut session);
        let left = session.next_lane() == Some(0);
        session.update(400, left, !left, None);
        session.update(480, false, false, None);
        session.update(1900, false, false, None);
        assert!(matches!(&session.play.mode, Mode::Starcatch(round) if round.caught == 1));
        assert_eq!(*restored(&session).pet(), original);
        if buttons {
            session.update(2000, true, true, None);
            session.update(2599, true, true, None);
            assert!(session.playing());
            session.update(2600, true, true, None);
            session.update(2700, false, true, None);
        } else {
            session.update(2000, false, false, Some((72, 28)));
            session.update(2100, false, false, Some((116, 116)));
        }
        assert!(session.play.home());
        assert_eq!(session.update(2800, false, false, None), None);
        assert_eq!(*session.pet(), original);
        assert_eq!(tap(&mut session, 39, 66), Some(CareAction::Feed));
    }
}

#[test]
fn a_fatal_tick_ends_a_game_without_issuing_a_reward() {
    let mut session = Session::new(4);
    session.pet.health = 1;
    session.pet.needs.fullness = 0;
    session.pet.refresh_mood();
    session.update(TICK_MS - 5000, false, false, None);
    start(&mut session);
    let lane = session.next_lane().unwrap();
    session.update(
        TICK_MS - 4000,
        false,
        false,
        Some((56 + 60 * u16::from(lane), 165)),
    );
    session.update(TICK_MS - 2000, false, false, None);
    assert!(matches!(&session.play.mode, Mode::Starcatch(round) if round.caught > 0));
    assert_eq!(session.update(TICK_MS, false, false, None), None);
    assert!(session.play.home());
    assert!(!session.pet().alive);
    assert_eq!(session.pet().progress, Progress::default());
}

#[test]
fn urgent_care_rewards_the_meter_that_was_low_before_the_action() {
    let mut session = Session::new(1);
    session.pet.needs = familiar_core::Needs::new(29, 34, 30, 100);
    session.pet.refresh_mood();
    for (x, action, wish, total) in [
        (39, CareAction::Feed, Wish::Snack, 3),
        (39, CareAction::Clean, Wish::Wash, 6),
        (193, CareAction::Rest, Wish::Nap, 9),
    ] {
        assert!(Wish::current(session.pet()) == wish);
        assert_eq!(
            tap(
                &mut session,
                x,
                if action == CareAction::Clean { 166 } else { 66 }
            ),
            Some(action)
        );
        assert_eq!(session.pet.progress.stars, total);
    }
    assert!(session.pet.asleep);
    assert_eq!(tap(&mut session, 193, 66), Some(CareAction::Rest));
    assert!(!session.pet.asleep);
    assert_eq!(session.pet.progress.stars, 9);
}

#[test]
fn hunger_during_a_round_cannot_replace_a_catch_goal() {
    let mut session = Session::new(7);
    session.pet.progress.wish = 1;
    session.pet.needs.fullness = NEED_OK;
    session.update(TICK_MS - 1200, false, false, None);
    start(&mut session);
    session.update(session.now_ms + 1200, false, false, None);
    assert!(Wish::current(session.pet()) == Wish::Snack);
    assert!(session.play.round_wish == Some(Wish::Catch(3)));
    let mut now = session.now_ms;
    while session.playing() {
        now += 70;
        let touch = session
            .next_lane()
            .map(|lane| (56 + 60 * u16::from(lane), 146));
        session.update(now, false, false, touch);
    }
    assert!(matches!(
        session.play.mode,
        Mode::StarcatchResults(Results { wish: true, .. })
    ));
    assert_eq!(session.pet.progress.stars, 40);
}

#[test]
fn the_wish_offers_help_or_opens_the_game_without_free_rewards() {
    let mut session = Session::new(7);
    tap(&mut session, 116, 190);
    assert!(session.play.hint_until > session.now_ms);
    assert_eq!(session.pet.progress.stars, 0);
    tap(&mut session, 116, 116);
    assert_eq!(session.play.hint_until, 0);
    session.update(2000, false, false, None);
    tap(&mut session, 116, 190);
    assert!(session.playing());
    assert_eq!(session.play.round_wish.map(Wish::prompt), Some("CATCH 3"));
    let mut other = Session::new(7);
    tap(&mut other, 193, 166);
    assert!(other.playing());
}

#[test]
fn a_dismissed_or_hidden_friend_hint_cannot_open_the_album() {
    let mut session = Session::new(7);
    session.update(100, false, false, Some((116, 213)));
    session.update(200, false, false, Some((116, 205)));
    session.update(300, false, false, None);
    assert!(!session.showing_details());
    assert!(session.play.home());
    tap(&mut session, 193, 66);
    tap(&mut session, 116, 213);
    assert!(session.pet.asleep && session.play.home());
}
