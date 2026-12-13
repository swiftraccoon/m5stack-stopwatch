//! Optional care feedback. The main loop services deadlines on every input
//! pass, including frames where the screen does not need a redraw.

mod codec;
mod sound;
mod stream;

use crate::println;
use embedded_hal::i2c::I2c;
use esp_hal::i2c::master::I2c as Master;
use esp_hal::peripherals::{DMA_CH0, GPIO15, GPIO16, GPIO17, GPIO18, GPIO21, I2S0};
use esp_hal::time::{Duration, Instant};
use familiar_app::{Display, Session};
use familiar_drivers::{acceleration::BusSpeed, audio::speech_bytes, ioe};

use crate::bringup::with_standard_bus;
use codec::{Codec, Request};

#[derive(Clone, Copy)]
enum Cue {
    Greet,
    Pet,
    Sleep,
    Win,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    Blow,
    Trick(u64),
}

#[derive(Clone, Copy)]
struct Controls {
    audio: bool,
    input: Option<Input>,
    speech: Option<u64>,
}

enum Prompt {
    Closed,
    Waiting(Input, Instant),
    Served(Input),
}

impl Prompt {
    fn follow(&mut self, input: Option<Input>) {
        match (input, &*self) {
            (None, _) => *self = Self::Closed,
            (Some(input), Self::Waiting(current, _) | Self::Served(current))
                if input == *current => {}
            // Let a preceding pulse decay and give the player time to respond.
            (Some(input), _) => {
                *self = Self::Waiting(input, Instant::now() + Duration::from_millis(100))
            }
        }
    }
}

pub struct Feedback {
    speed: BusSpeed,
    next_cue: Option<Instant>,
    motor_until: Option<Instant>,
    heartbeat: Option<Instant>,
    codec: Codec,
    prompt: Prompt,
    last_speech: Option<u64>,
}

impl Feedback {
    pub fn new(
        i2s: I2S0<'static>,
        dma: DMA_CH0<'static>,
        mclk: GPIO18<'static>,
        bclk: GPIO17<'static>,
        ws: GPIO15<'static>,
        data: (GPIO21<'static>, GPIO16<'static>),
        speed: BusSpeed,
    ) -> Self {
        Self {
            speed,
            next_cue: None,
            motor_until: None,
            heartbeat: None,
            codec: Codec::new(i2s, dma, mclk, bclk, ws, data),
            prompt: Prompt::Closed,
            last_speech: None,
        }
    }

    /// Service output deadlines on every input pass. Defer board readings
    /// while the shared codec or motor is busy.
    pub fn service(
        &mut self,
        bus: &mut Master<'_, esp_hal::Blocking>,
        session: &mut Session,
        action: Option<familiar_core::CareAction>,
        pickup: bool,
        before: (u16, bool, bool),
    ) -> bool {
        let (previous_stars, asleep, dark) = before;
        let cue = if session.pet().asleep {
            (!asleep && !dark).then_some(Cue::Sleep)
        } else if pickup {
            Some(Cue::Greet)
        } else if action == Some(familiar_core::CareAction::Pet) {
            Some(Cue::Pet)
        } else if !dark && session.pet().progress.stars > previous_stars {
            Some(Cue::Win)
        } else {
            action.map(|_| Cue::Greet)
        };
        self.update(bus, session, cue);
        self.busy()
    }

    /// Defer optional board measurements while an output is active.
    fn busy(&self) -> bool {
        self.motor_until.is_some()
            || self.heartbeat.is_some()
            || self.codec.busy()
            || matches!(self.prompt, Prompt::Waiting(..))
    }

    /// Drop repeated gestures during playback and cooldown. Never extend
    /// an active pulse. Each explicit input prompt gets one capture and
    /// suppresses playback and motor activity until the prompt closes.
    fn update(
        &mut self,
        bus: &mut Master<'_, esp_hal::Blocking>,
        session: &mut Session,
        cue: Option<Cue>,
    ) {
        let (audio, haptics) = session.feedback_enabled();
        let input = if session.listening() {
            Some(Input::Blow)
        } else {
            session.recording().map(Input::Trick)
        };
        let listening = input.is_some();
        let speech = session
            .speech()
            .filter(|line| speech_bytes(line.duration_ms) > 0);
        let audio = audio && !listening && session.display().0 != Display::Off;
        let new_line = speech.filter(|line| self.last_speech.is_none_or(|last| line.id > last));
        if !audio && let Some(speech) = new_line {
            // Unmuting or ending a capture should never replay a stale line.
            self.last_speech = Some(speech.id);
        }
        let speech = speech.filter(|_| audio);
        let controls = Controls {
            audio,
            input,
            speech: speech.map(|line| line.id),
        };
        let new_line = new_line.filter(|_| audio);
        if listening || !haptics {
            self.heartbeat = None;
        }
        self.prompt.follow(input);
        if !self.busy() && new_line.is_none() && (cue.is_none() || !(audio || haptics) || listening)
        {
            return;
        }
        let now = Instant::now();
        self.codec.poll(controls, session);
        let speak = new_line.filter(|_| !self.codec.busy());
        let trigger =
            cue.filter(|_| !listening && !self.busy() && self.next_cue.is_none_or(|at| now >= at));
        let stop_motor = self
            .motor_until
            .is_some_and(|at| listening || !haptics || now >= at);
        let measure = matches!(self.prompt, Prompt::Waiting(_, at) if now >= at)
            && self.motor_until.is_none()
            && !self.codec.busy();
        let second_beat = self.heartbeat.is_some_and(|at| now >= at) && self.motor_until.is_none();
        if trigger.is_none()
            && !second_beat
            && !stop_motor
            && !measure
            && speak.is_none()
            && !self.codec.needs_service(now)
        {
            return;
        }

        with_standard_bus(bus, self.speed, |bus| {
            if let Some(cue) = trigger {
                self.next_cue = Some(now + Duration::from_millis(650));
                if haptics {
                    self.pulse(bus, cue);
                    if matches!(cue, Cue::Pet) && self.motor_until.is_some() {
                        self.heartbeat = Some(now + Duration::from_millis(130));
                    }
                }
            }
            if second_beat {
                self.heartbeat = None;
                self.pulse(bus, Cue::Sleep);
            }
            if stop_motor {
                self.stop_motor(bus);
            }
            let request = if let Some(input) = input.filter(|_| measure) {
                self.prompt = Prompt::Served(input);
                Some(Request::Listen(input))
            } else if let Some(speech) = speak {
                self.last_speech = Some(speech.id);
                Some(Request::Speak(speech))
            } else {
                trigger
                    .filter(|_| audio && speech.is_none())
                    .map(|cue| Request::Play(session.species(), cue))
            };
            self.codec.update(bus, request);
            if !self.codec.busy()
                && let Prompt::Served(Input::Trick(id)) = self.prompt
                && session.recording() == Some(id)
            {
                // Codec setup failed before receiving any samples.
                session.finish_recording(false);
            }
        });
    }

    fn pulse(&mut self, bus: &mut impl I2c, cue: Cue) {
        let (duty, ms) = match cue {
            Cue::Greet => (0x0400, 35),
            Cue::Pet => (0x0380, 35),
            Cue::Sleep => (0x0300, 30),
            Cue::Win => (0x0500, 50),
        };
        let mut io = ioe::M5Ioe::new(&mut *bus, ioe::ADDRESS);
        // Record the deadline before writing. An I²C failure can occur after
        // the expander has already received the start command.
        self.motor_until = Some(Instant::now() + Duration::from_millis(ms));
        if let Err(error) = io
            .set_pwm_frequency(1_000)
            .and_then(|()| io.set_pwm(ioe::PwmChannel::One, duty, true, false))
        {
            println!("Motor start failed: {error:?}");
            self.heartbeat = None;
            self.stop_motor(bus);
        }
    }

    fn stop_motor(&mut self, bus: &mut impl I2c) {
        let mut io = ioe::M5Ioe::new(bus, ioe::ADDRESS);
        if io.set_pwm(ioe::PwmChannel::One, 0, false, false).is_ok() {
            self.motor_until = None;
            #[cfg(feature = "rest-test")]
            println!("Feedback motor off");
        } else {
            self.heartbeat = None;
            // Retry on every input pass, even after feedback is disabled.
            self.motor_until = Some(Instant::now());
        }
    }
}
