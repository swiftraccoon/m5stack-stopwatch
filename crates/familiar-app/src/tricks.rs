//! An opt-in call and response. A successful match makes the pet dance
//! back the same rhythm. No audio or samples enter the pet journal.

mod pattern;
use crate::{
    Session,
    hud::{COLORS, GOLD, LABEL, NIGHT, TRACK, pill, text},
    nest::Page,
};
use familiar_drivers::audio::TRICK_MS;
use familiar_render::Framebuffer;

#[derive(Default)]
pub(super) struct Tricks {
    attempt: Option<Attempt>,
    message: Option<&'static str>,
    dance: Option<u64>,
}

struct Attempt {
    start: u64,
    teach: bool,
    recorder: pattern::Recorder,
}

const READY_MS: u64 = 620;
const TIMEOUT_MS: u64 = READY_MS + 1600;

impl Session {
    pub(super) fn show_claps(&mut self) {
        self.nest.page = Page::Beat;
        self.tricks = Tricks::default();
    }

    pub(super) fn start_claps(&mut self, teach: bool) {
        if teach || pattern::valid(self.rhythm()) {
            self.tricks.attempt = Some(Attempt {
                start: self.now_ms,
                teach,
                recorder: pattern::Recorder::default(),
            });
            self.tricks.message = None;
        }
    }

    pub(super) fn trick_input(&mut self, pressed: bool) -> bool {
        let Some(attempt) = &self.tricks.attempt else {
            return false;
        };
        if pressed || !self.can_play() || self.now_ms - attempt.start >= TIMEOUT_MS {
            self.tricks.attempt = None;
            self.tricks.message = Some(if pressed { "CANCELLED" } else { "TRY AGAIN" });
            self.nest.cancel();
            self.nest.held = pressed;
        }
        true
    }

    /// A single capture request after a released TEACH or REPEAT tap and a
    /// short ready signal. A touch, timeout or low battery cancels it.
    pub fn recording(&self) -> Option<u64> {
        let attempt = self.tricks.attempt.as_ref()?;
        (self.can_play()
            && self.nest.page == Page::Beat
            && (READY_MS..TIMEOUT_MS).contains(&(self.now_ms - attempt.start)))
        .then_some(attempt.start)
    }

    /// Feed whole 10 ms windows of signed 8 kHz stereo little-endian PCM.
    /// Samples outside an explicit capture are ignored.
    pub fn record(&mut self, stereo: &[u8]) {
        if self.recording().is_some()
            && let Some(attempt) = &mut self.tricks.attempt
        {
            attempt.recorder.push(stereo);
        }
    }

    /// End one microphone check. Failed attempts keep the old rhythm.
    pub fn finish_recording(&mut self, success: bool) {
        if self.recording().is_none() {
            return;
        }
        let Some(attempt) = self.tricks.attempt.take() else {
            return;
        };
        let Some(pattern) = attempt.recorder.pattern().filter(|_| success) else {
            self.tricks.message = Some("TRY AGAIN");
            return;
        };
        if attempt.teach {
            self.learn_rhythm(pattern);
            self.tricks.message = Some("GOT IT!");
        } else if pattern::matches(self.rhythm(), pattern) {
            self.tricks.dance = Some(self.now_ms);
            self.last_activity = self.now_ms;
            self.nest.close();
            self.controls.consume();
        } else {
            self.tricks.message = Some("DIFFERENT BEAT");
        }
    }

    pub(super) fn update_dance(&mut self) {
        if self.tricks.dance.is_some()
            && (self.dance().is_none() || self.touch.is_some() || self.showing_details())
        {
            self.tricks.dance = None;
        }
    }

    pub(super) fn dance(&self) -> Option<u64> {
        let elapsed = self.now_ms - self.tricks.dance?;
        (elapsed < 2900
            && self.play.home()
            && !self.nest.open
            && self.pet.alive
            && !self.pet.asleep)
            .then_some(elapsed)
    }
}

// Echo the player's accents twice, first rising then falling. Each note
// fits even the shortest accepted gap. Its rounded envelope avoids clicks.
pub(super) fn note(gaps: [u8; 3], index: usize) -> i16 {
    const BAR: usize = 1400 * 8;
    let mut age = index % BAR;
    let mut pitch = 0;
    for gap in gaps {
        let samples = usize::from(gap) * 80;
        if samples == 0 || age < samples {
            break;
        }
        age -= samples;
        pitch += 1;
    }
    if age >= 800 {
        return 0;
    }
    let hz = [523, 659, 784, 1047][if index < BAR { pitch } else { 3 - pitch }];
    let phase = (age * hz % 8000) as i32;
    let triangle = 2000 - (phase - 4000).abs();
    let gain = (age.min(60) * (800 - age)) as i32;
    (triangle * gain / 16_000) as i16
}

pub(super) fn dance_lights(fb: &mut Framebuffer<'_>, session: &Session) {
    let Some(elapsed) = session.dance() else {
        return;
    };
    let mut at = 0;
    for gap in session.rhythm().into_iter().chain([0]) {
        let x = 28 + at as usize / 10;
        let blink = (elapsed % 1400).checked_sub(at).is_some_and(|ms| ms < 200);
        if blink {
            crate::hud::sparkle(fb, x, 15);
        } else {
            pill(fb, x, 15, 6, 3, COLORS[3]);
        }
        if gap == 0 {
            break;
        }
        at += u64::from(gap) * 10;
    }
}

pub(super) fn draw(fb: &mut Framebuffer<'_>, session: &Session) {
    text(fb, "CLAPS", 80, 6, 2, GOLD);
    if let Some(attempt) = &session.tricks.attempt {
        let elapsed = session.now_ms - attempt.start;
        if elapsed < READY_MS + 160 {
            text(fb, "READY", 80, 58, 2, LABEL);
        } else {
            text(fb, "CLAP NOW", 80, 58, 2, COLORS[2]);
            pill(fb, 80, 90, 110, 4, TRACK);
            let width =
                ((elapsed - READY_MS - 160).min(TRICK_MS as u64) * 110 / TRICK_MS as u64) as usize;
            if width >= 8 {
                pill(fb, 25 + width / 2, 90, width, 4, GOLD);
            }
        }
        text(fb, "TAP TO CANCEL", 80, 118, 1, LABEL);
        return;
    }
    text(fb, "1 SECOND MIC CHECK", 80, 29, 1, LABEL);
    text(fb, "CLAP 2 TO 4 TIMES", 80, 41, 1, LABEL);
    let rhythm = session.rhythm();
    let known = pattern::valid(rhythm);
    let message = if session.power_saving() {
        "POWER SAVE"
    } else {
        session
            .tricks
            .message
            .unwrap_or(if known { "YOUR BEAT" } else { "TEACH A BEAT" })
    };
    text(fb, message, 80, 57, 1, GOLD);
    if !session.can_play() {
        return;
    }
    pill(fb, 80, 85, 116, 11, COLORS[2]);
    text(
        fb,
        if known { "TEACH NEW" } else { "TEACH" },
        80,
        82,
        1,
        NIGHT,
    );
    if known {
        pill(fb, 80, 113, 116, 11, GOLD);
        text(fb, "REPEAT", 80, 110, 1, NIGHT);
        let mut x = 28;
        pill(fb, x, 130, 4, 2, COLORS[3]);
        for gap in rhythm.into_iter().take_while(|n| *n != 0) {
            x += usize::from(gap);
            pill(fb, x, 130, 4, 2, COLORS[3]);
        }
    }
}
