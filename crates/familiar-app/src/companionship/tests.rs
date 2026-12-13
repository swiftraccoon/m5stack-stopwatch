use super::*;
use crate::{Display, Screen, Supply};
use familiar_drivers::display::Window;

fn tilt(y: i16) -> [i16; 3] {
    [0, y, (1_000_000 - i32::from(y).pow(2)).isqrt() as i16]
}

fn sample(pet: &mut Session, ms: u64, mg: [i16; 3]) {
    assert_eq!(pet.update(ms, false, false, None), None);
    assert!(!pet.sample_acceleration(mg));
}

#[test]
fn only_explicit_activities_capture_motion() {
    let mut pet = Session::new(7);
    assert!(!pet.companion_active());
    pet.start_walk();
    assert!(pet.companion_active());
    assert!(!pet.wants_turn_assist());
    pet.update(10, true, false, None);
    assert!(!pet.companion_active());
    pet.update(80, false, false, None);
    assert_eq!(pet.pet().bond, 0);
    pet.pet.apply(CareAction::Rest);
    pet.start_balance();
    pet.start_rock();
    pet.start_walk();
    assert!(!pet.companion_active());
}

#[test]
fn each_activity_can_be_opened_and_canceled_without_leaking_a_care_gesture() {
    for row in [74, 101, 128] {
        let mut pet = Session::new(7);
        let initial = *pet.pet();
        for (i, y) in [205, 185, 166, row].into_iter().enumerate() {
            let at = i as u64 * 200;
            assert!(!pet.companion_active());
            pet.update(at, false, false, Some((116, y)));
            pet.update(at + 80, false, false, None);
        }
        assert!(pet.companion_active());
        pet.update(1000, false, false, Some((116, 185)));
        assert!(!pet.companion_active());
        pet.update(1080, false, false, None);
        assert_eq!(*pet.pet(), initial);
    }
}

#[test]
fn walk_blanks_between_peeks_and_saves_the_reward_on_the_next_update() {
    let mut pet = Session::new(7);
    let original = *pet.pet();
    pet.start_walk();
    for ms in (0..=16_000).step_by(40) {
        let tap = (6600..6680).contains(&ms).then_some((116, 185));
        pet.update(ms, false, false, tap);
        if matches!(pet.companion.activity, Some(Activity::Result { .. })) {
            break;
        }
        let dark = (6000..6600).contains(&ms) || ms >= 12_640;
        assert_eq!(pet.display().0 == Display::Off, dark, "at {ms} ms");
        let vertical = match ms % 640 {
            0..160 => 860,
            240..400 => 1160,
            _ => 1000,
        };
        assert!(!pet.sample_acceleration([vertical, 0, 0]));
        assert_eq!(*pet.pet(), original);
        assert!(!pet.wants_turn_assist());
    }
    assert_eq!(pet.display().0, Display::Active);
    assert_eq!(pet.pet().progress.stars, 5);
    assert_eq!(pet.pet().bond, 2);
    assert_eq!(pet.pet().progress.wish, original.progress.wish);
    for ms in [17_000, 20_000, 26_000] {
        sample(&mut pet, ms, [0, 0, 1000]);
    }
    assert!(!pet.companion_active());
    assert_eq!(pet.pet().progress.stars, 5);
    assert_eq!(pet.display().0, Display::Off);
}

#[test]
fn bumps_shakes_stationary_readings_and_long_gaps_never_earn_steps() {
    let mut walk = Walk::default();
    for ms in (0..10_000).step_by(40) {
        let z = match ms {
            0..1000 => 1000,
            1000..3000 if ms % 640 < 320 => 300,
            1000..3000 => 2200,
            3000..6000 if ms % 240 < 120 => 870,
            3000..6000 => 1150,
            _ if ms % 800 == 0 => 900,
            _ if ms % 800 == 320 => 1100,
            _ => continue,
        };
        walk.sample(ms, [0, 0, z]);
    }
    assert_eq!(walk.steps, 0);
    let mut pet = Session::new(42);
    pet.start_walk();
    pet.update(7000, false, false, None);
    pet.update(90_000, false, false, None);
    assert!(!pet.companion_active());
    assert_eq!(pet.display().0, Display::Off);
    assert_eq!(pet.pet().progress.stars, 0);
    pet.update(90_100, false, false, Some((116, 116)));
    assert_eq!(pet.display().0, Display::Active);
}

#[test]
fn rocking_needs_alternating_gentle_sways_and_can_fulfill_a_nap_wish() {
    let mut pet = Session::new(7);
    pet.pet.needs.energy = 25;
    pet.start_rock();
    for ms in (0..=5000).step_by(40) {
        let t = (ms - 400).max(0) % 1440;
        let y = match t {
            0..360 => -t * 230 / 360,
            360..1080 => -230 + (t - 360) * 460 / 720,
            _ => 230 - (t - 1080) * 230 / 360,
        };
        sample(&mut pet, ms as u64, tilt(y as i16));
        assert!(!pet.wants_turn_assist());
    }
    assert!(pet.pet().asleep);
    assert_eq!(pet.pet().needs.energy, 45);
    assert_eq!(pet.pet().progress.stars, 6);
    let mut rock = Rock::default();
    for ms in (0..16_000).step_by(40) {
        let y = if ms % 640 < 320 { 320 } else { -320 };
        rock.sample(ms, tilt(y));
    }
    assert_eq!(rock.sways, 0);
}

#[test]
fn balance_needs_a_quiet_hold_after_a_turn_and_after_a_sensor_dropout() {
    let mut game = Balance::default();
    for ms in (0..=1000).step_by(40) {
        game.turn(ms, 70);
        game.sample(ms, tilt(if ms < 400 { 0 } else { -240 }));
    }
    assert_eq!(game.reached, 0);
    for ms in (1040..=1600).step_by(40) {
        game.sample(ms, tilt(-240));
    }
    assert_eq!(game.reached, 0);
    game.sample(1890, tilt(-240));
    assert_eq!(game.held_ms(1890), 0);
    assert!(!game.roll.ready(1890));
    assert_eq!(game.reached, 0);
}

#[test]
fn balance_works_with_or_without_the_gyro_and_can_render_at_each_crossing() {
    for reserve in [true, false] {
        let mut pet = Session::new(7);
        if reserve {
            for _ in 0..2 {
                pet.observe_watch(Some(Supply::new(false, Some(3400))), None);
            }
        }
        pet.start_balance();
        let mut screen = Screen::BLANK;
        assert!(screen.render(&pet).eq([Window::FULL]));
        for ms in (0..4400).step_by(40) {
            let index = (ms as usize / 960).min(3);
            let y = if ms < 280 { 0 } else { Balance::TARGETS[index] };
            sample(&mut pet, ms, tilt(y));
            if ms == 480 {
                assert_eq!(pet.wants_turn_assist(), !reserve);
            }
            if pet.wants_turn_assist() {
                pet.turn(0);
            }
            if ms % 160 == 0 || ms > 3600 {
                assert!(screen.render(&pet).all(|w| w != Window::FULL));
                assert!(screen.render(&pet).next().is_none());
            }
        }
        assert_eq!(pet.pet().progress.stars, 4);
        assert_eq!(pet.pet().bond, 2);
        assert!(!pet.wants_turn_assist());
    }
}
