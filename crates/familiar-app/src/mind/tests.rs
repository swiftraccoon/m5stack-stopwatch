use super::*;
use crate::{Screen, Supply, nest::Page};
use familiar_drivers::audio::{BLOCK_BYTES, TRICK_BLOCKS};

fn tap(session: &mut Session, x: u16, y: u16) {
    let t = session.now_ms;
    session.update(t + 80, false, false, Some((x, y)));
    session.update(t + 160, false, false, None);
    session.update(t + 240, false, false, None);
}

fn talk(session: &mut Session) {
    tap(session, 116, 205);
    tap(session, 150, 185);
    assert_eq!(session.nest.page, Page::Talk);
    assert_eq!(session.recording(), None);
}

#[test]
fn a_cuddle_survives_a_restart_and_recalls_are_free() {
    let mut s = Session::new(7);
    tap(&mut s, 116, 116);
    let first = s.line().unwrap();
    assert!(s.speech().is_none());
    assert_eq!(s.memory(0), Some((Context::Cuddle, 0)));
    let before = s.pet;
    let mut resumed = Session::resume(before, 0);
    resumed.load_memory(s.memory_bytes());
    assert!(resumed.line().is_none());
    talk(&mut resumed);
    tap(&mut resumed, 85, 162);
    tap(&mut resumed, 116, 96);
    assert_ne!(resumed.line().unwrap(), first);
    assert!(resumed.reply().unwrap().recall);
    let speech = resumed.speech().unwrap();
    assert!(speech.duration_ms > 0);
    assert_eq!(resumed.pet, before);
    assert_eq!(resumed.memory_bytes(), s.memory_bytes());
    resumed.update(6_000, false, false, None);
    assert!(resumed.line().is_none());
    assert!(resumed.speech().is_none());
}

#[test]
fn ask_to_play_again_without_claiming_a_second_reward() {
    for event in [
        Context::Stars,
        Context::Walk,
        Context::Balance,
        Context::Rock,
    ] {
        let mut s = Session::new(7);
        s.remember(event);
        let before = s.pet;
        talk(&mut s);
        tap(&mut s, 116, 96);
        assert_eq!(s.invitation(), Some(event));
        tap(&mut s, 116, 190);
        assert_eq!(s.playing(), event == Context::Stars);
        assert_eq!(s.companion_active(), event != Context::Stars);
        assert_eq!(s.pet, before);
        assert!(s.reply().is_none());
    }
}

#[test]
fn old_favorites_fade_and_cannot_displace_newer_memories() {
    let mut s = Session::new(7);
    for _ in 0..16 {
        s.remember(Context::Cuddle);
    }
    assert_eq!(s.favorite_activity(), Some(Context::Cuddle));
    for _ in 0..10 {
        s.remember(Context::Walk);
    }
    assert_eq!(s.favorite_activity(), Some(Context::Walk));
    for e in [
        Context::Berry,
        Context::Moth,
        Context::Berry,
        Context::Friend,
    ] {
        s.remember(e);
    }
    assert_eq!(s.memory(0), Some((Context::Friend, 0)));
    assert_eq!(s.memory(1), Some((Context::Berry, 0)));
    assert_eq!(s.memory(2), Some((Context::Moth, 0)));
    let before = s.memory_bytes();
    s.greet_player();
    assert_eq!(s.invitation(), Some(Context::Walk));
    assert_eq!(s.memory_bytes(), before);
}

#[test]
fn corrupt_future_and_duplicate_memories_are_rejected() {
    let mut s = Session::new(7);
    for (index, value) in [(0, 3), (4, 255), (5, 1), (7, 2), (10, 1)] {
        let mut data = [0; 16];
        data[0] = 1;
        data[4] = 2;
        data[index] = value;
        s.load_memory(data);
        assert_eq!(s.memory_bytes(), [0; 16]);
    }
}

#[test]
fn both_voices_and_all_phrases_fit_the_portrait() {
    let mut s = Session::new(7);
    let mut screen = Screen::BLANK;
    for species in crate::Species::ALL {
        s.pet.species = species;
        for &context in &super::memory::EVENTS {
            for recall in [false, true] {
                s.say(context, recall);
                assert!(s.reply().unwrap().voice.is_some());
                let _ = screen.render(&s).count();
                assert_eq!(screen.render(&s).count(), 0);
            }
        }
    }
}

// One simulated clap in the first 10 ms of selected 30 ms blocks.
fn clap(s: &mut Session, claps: &[usize]) {
    s.update(s.now_ms + 800, false, false, None);
    assert!(s.recording().is_some());
    assert!(s.speech().is_none());
    for i in 0..TRICK_BLOCKS {
        let mut data = [0; BLOCK_BYTES];
        if claps.contains(&i) {
            data[..2].copy_from_slice(&16_000_i16.to_le_bytes());
        }
        s.record(&data);
        s.update(s.now_ms + 30, false, false, None);
    }
    s.finish_recording(true);
    assert_eq!(s.recording(), None);
}

#[test]
fn teach_then_repeat_is_local_bounded_and_musical() {
    let mut s = Session::new(7);
    let before = s.pet;
    talk(&mut s);
    tap(&mut s, 85, 162);
    tap(&mut s, 145, 162);
    assert_eq!(s.nest.page, Page::Beat);
    assert_eq!(s.recording(), None);
    tap(&mut s, 116, 121);
    assert_eq!(s.recording(), None);
    clap(&mut s, &[3, 11, 22]);
    assert_eq!(s.rhythm(), [24, 33, 0]);
    let bytes = s.memory_bytes();
    tap(&mut s, 116, 121);
    clap(&mut s, &[]);
    assert_eq!(s.memory_bytes(), bytes);
    tap(&mut s, 116, 149);
    clap(&mut s, &[5, 12]);
    assert!(s.dance().is_none());
    tap(&mut s, 116, 149);
    clap(&mut s, &[4, 13, 24]);
    assert_eq!(s.dance(), Some(0));
    let tune = s.speech().unwrap();
    for ms in [0, 240, 570, 1400, 1640, 1970] {
        assert_ne!(tune.sample(ms * 8 + 64), 0);
        assert_eq!(tune.sample((ms + 110) * 8), 0);
    }
    assert_eq!(s.pet, before);
    assert_eq!(s.memory_bytes(), bytes);
    s.update(s.now_ms + 3000, false, false, None);
    assert!(s.speech().is_none());
}

#[test]
fn cancelling_or_entering_reserve_disarms_recording() {
    for reserve in [false, true] {
        let mut s = Session::new(7);
        talk(&mut s);
        tap(&mut s, 145, 162);
        tap(&mut s, 116, 121);
        s.update(s.now_ms + 800, false, false, None);
        assert!(s.recording().is_some());
        if reserve {
            for _ in 0..2 {
                s.observe_watch(Some(Supply::new(false, Some(3300))), None);
            }
            assert!(s.power_saving());
        } else {
            tap(&mut s, 116, 121);
        }
        assert_eq!(s.recording(), None);
        s.finish_recording(true);
        s.update(s.now_ms + 2500, false, false, None);
        assert_eq!(s.memory_bytes(), [0; 16]);
        assert_eq!(s.recording(), None);
    }
}
