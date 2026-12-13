use super::{Occasion::*, *};
use crate::{Supply, TICK_MS};
use familiar_render::Framebuffer;

const DATE: Date = (26, 12, 24);
const TAP: (u16, u16) = (116, 189);

fn observe(session: &mut Session, date: Date, minute: u16) {
    session.observe_watch(None, Some(minute));
    session.set_calendar(Some(date));
    session.update(session.now_ms, false, false, None);
}

fn tap(session: &mut Session, start: u64, point: (u16, u16)) {
    session.update(start, false, false, Some(point));
    session.update(start + 80, false, false, None);
}

fn invitation(session: &Session) -> Option<Occasion> {
    session
        .calendar
        .current
        .filter(|i| !i.celebrating)
        .map(|i| i.event)
}

#[test]
fn age_crossing_waits_for_an_awake_visit_and_does_not_replay_on_restore() {
    let mut session = Session::new(7);
    session.pet.asleep = true;
    session.update(TICK_MS * u64::from(DAY_TICKS), false, false, None);
    assert!(session.pet.alive);
    assert_eq!(invitation(&session), None);
    let now = session.now_ms;
    session.pet.wake();
    session.last_activity = now;
    session.update(now, false, false, None);
    assert_eq!(invitation(&session), Some(Birthday));
    let before = session.pet;
    tap(&mut session, now + 80, TAP);
    assert!(session.calendar.current.unwrap().celebrating);
    assert_eq!(session.pet, before);
    let mut resumed = Session::resume(session.pet, session.tick_ms);
    resumed.update(100, false, false, None);
    assert_eq!(invitation(&resumed), None);
}

#[test]
fn seasonal_and_daily_animations_are_optional_and_never_pay_for_a_clock_read() {
    for (month, hour, expected) in [
        (12, 7, Sunrise),
        (3, 11, Petals),
        (6, 13, Bubbles),
        (9, 17, Leaves),
        (12, 14, Snow),
        (1, 18, Lanterns),
    ] {
        let mut session = Session::new(3);
        let before = session.pet;
        let date = (26, month, 1);
        observe(&mut session, date, hour * 60);
        assert_eq!(invitation(&session), Some(expected));
        tap(&mut session, 100, TAP);
        assert_eq!(invitation(&session), None);
        assert!(session.calendar.current.unwrap().celebrating);
        session.update(4000, false, false, None);
        assert!(session.calendar.current.is_none());
        session.last_activity = 31_000;
        session.update(31_000, false, false, None);
        observe(&mut session, date, hour * 60 + 1);
        assert_eq!(invitation(&session), None);
        assert_eq!(session.pet, before);
    }
}

#[test]
fn invalid_or_reversed_time_cannot_repeat_a_routine() {
    let mut session = Session::new(5);
    session.observe_watch(None, Some(800));
    session.update(0, false, false, None);
    assert_eq!(invitation(&session), None);
    for date in [(25, 2, 29), (26, 13, 1), (100, 1, 1)] {
        observe(&mut session, date, 800);
        assert_eq!(invitation(&session), None);
    }
    observe(&mut session, DATE, 1440);
    assert_eq!(invitation(&session), None);
    observe(&mut session, DATE, 810);
    assert_eq!(invitation(&session), Some(Snow));
    session.set_calendar(None);
    assert_eq!(invitation(&session), None);
    session.last_activity = 31_000;
    session.update(31_000, false, false, None);
    for (date, minute) in [((26, 12, 23), 1300), (DATE, 500), (DATE, 810), (DATE, 811)] {
        observe(&mut session, date, minute);
        assert_eq!(invitation(&session), None);
    }
    observe(&mut session, (26, 12, 25), 810);
    assert_eq!(invitation(&session), Some(Snow));
}

#[test]
fn bedtime_needs_a_deliberate_tap_and_rocking_to_change_sleep() {
    let mut session = Session::new(2);
    let before = session.pet;
    observe(&mut session, DATE, 1260);
    assert_eq!(invitation(&session), Some(Bedtime));
    tap(&mut session, 100, TAP);
    assert!(session.companion_active());
    assert_eq!(session.pet, before);
    session.update(300, true, false, None);
    assert!(!session.companion_active());
    assert_eq!(session.pet, before);

    let mut reserved = Session::new(2);
    for _ in 0..2 {
        reserved.observe_watch(Some(Supply::new(false, Some(3400))), Some(1260));
        reserved.set_calendar(Some(DATE));
    }
    reserved.update(0, false, false, None);
    assert_eq!(invitation(&reserved), None);
    assert_eq!(reserved.pet, before);
}

#[test]
fn normal_care_wins_and_a_held_invitation_never_opens_the_replacement_wish() {
    let mut session = Session::new(7);
    observe(&mut session, DATE, 1260);
    let before = session.pet;
    session.update(INVITE_MS - 50, false, false, Some(TAP));
    session.update(INVITE_MS + 10, false, false, Some(TAP));
    session.update(INVITE_MS + 80, false, false, None);
    assert_eq!(invitation(&session), None);
    assert!(!session.companion_active());
    assert!(session.play.home());
    assert_eq!(session.pet, before);

    let mut session = Session::new(7);
    observe(&mut session, DATE, 1260);
    tap(&mut session, 80, (116, 116));
    assert_eq!(session.pet.bond, 3);
    assert!(!session.companion_active());
}

#[test]
fn a_find_and_its_reward_take_priority_over_a_daily_invitation() {
    let mut session = Session::new(7);
    session.screen_off(true);
    session.update(300_000, false, false, None);
    session.screen_off(false);
    observe(&mut session, DATE, 740);
    tap(&mut session, 300_100, TAP);
    assert_eq!(session.pet.progress.stars, 3);
    assert_eq!(invitation(&session), None);
    session.update(302_000, false, false, None);
    assert_eq!(invitation(&session), Some(Snow));
}

#[test]
fn decorations_stay_inside_the_viewport_through_each_animation() {
    let mut pixels = [0; 161 * 161];
    let mut fb = Framebuffer::new(161, 161, &mut pixels).unwrap();
    let mut session = Session::new(42);
    for event in [
        Birthday, Sunrise, Petals, Bubbles, Leaves, Snow, Lanterns, Bedtime,
    ] {
        for celebrating in [false, true] {
            session.calendar.current = Some(Invitation {
                event,
                since: 0,
                celebrating,
            });
            for ms in (0..CELEBRATE_MS).step_by(47) {
                session.now_ms = ms;
                draw(&mut fb, &session);
                assert_eq!(prompt(&mut fb, &session), !celebrating);
            }
        }
    }
}
