//! Visit Honey's card, follow three shuffles and bring the bee home.

use crate::println;
use familiar_app::Session;

use super::{Frame, Inputs, Timings};

pub const NAME: &str = "Friends";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Open,
    Album,
    Shuffle,
    Watch,
    Choice(u8),
    Guess(u8),
    Result,
    Visitor,
    Done,
}

#[derive(Default)]
pub struct Replay {
    phase: Phase,
    since: u64,
    guesses: u8,
    bond: u16,
    stars: u16,
    timings: Timings,
}

impl Replay {
    fn enter(&mut self, phase: Phase, now: u64) {
        self.phase = phase;
        self.since = now;
    }

    pub fn inputs(&mut self, _session: &Session, now: u64, live: Inputs) -> Inputs {
        match self.phase {
            Phase::Waiting if now >= 1_000 => self.enter(Phase::Open, now),
            Phase::Choice(slot) if now.saturating_sub(self.since) >= 1_100 => {
                self.guesses += 1;
                self.enter(Phase::Guess(slot), now);
            }
            Phase::Done => return live,
            _ => {}
        }
        let ms = now.saturating_sub(self.since);
        let touch = match self.phase {
            Phase::Open if ms < 100 => Some((116, 213)),
            Phase::Album if ms >= 300 => return (false, true, None),
            Phase::Guess(slot) if ms < 80 => Some((54 + 62 * u16::from(slot), 143)),
            Phase::Result if ms >= 450 => Some((59, 33)),
            _ => None,
        };
        (false, false, touch)
    }

    pub fn presented(
        &mut self,
        session: &Session,
        frame: Frame,
        readback: impl FnOnce(&str) -> u64,
    ) {
        if matches!(self.phase, Phase::Waiting | Phase::Done) {
            return;
        }
        let now = frame.now;
        let pet = session.pet();
        if session.seeking() {
            if self.phase == Phase::Album {
                self.bond = pet.bond;
                self.stars = pet.progress.stars;
                self.enter(Phase::Shuffle, now);
                println!("Find Me start");
            }
            self.timings.record("FIND", &frame);
        }
        let ms = now.saturating_sub(self.since);
        let (phase, view) = match self.phase {
            Phase::Open if session.friend_card() == Some(0) => (Phase::Album, Some("album")),
            Phase::Shuffle if ms >= 2_300 => (Phase::Watch, Some("shuffle")),
            Phase::Watch if let Some(slot) = session.hideout() => {
                (Phase::Choice(slot), (self.guesses == 0).then_some("choice"))
            }
            Phase::Guess(_) if self.guesses < 3 && ms >= 650 => {
                (Phase::Watch, (self.guesses == 1).then_some("reveal"))
            }
            Phase::Guess(_) if let Some(score) = session.found() => {
                println!(
                    "Find Me complete: {} frames, {} us max gap, {} sync misses, score {score}, bond {}, stars {}",
                    self.timings.frames,
                    self.timings.max_gap_us,
                    frame.misses - self.timings.initial_misses,
                    pet.bond,
                    pet.progress.stars
                );
                if score != 3 || pet.bond != self.bond + 2 || pet.progress.stars != self.stars + 12
                {
                    println!("Friends reward check failed");
                    (Phase::Done, Some("result"))
                } else {
                    (Phase::Result, Some("result"))
                }
            }
            Phase::Result
                if ms >= 450
                    && session.found().is_none()
                    && session.friend_card().is_none()
                    && !session.seeking() =>
            {
                (Phase::Visitor, None)
            }
            Phase::Visitor if ms >= 1_800 => (Phase::Done, Some("visitor")),
            _ if ms >= 8_000 => {
                println!("Friends test timed out in {:?}", self.phase);
                self.phase = Phase::Done;
                return;
            }
            _ => return,
        };
        // The choice clock keeps running during a dump. Count the time spent
        // reading that frame toward the delay before making the first guess.
        let since = if cfg!(feature = "panel-capture")
            && let Some(view) = view
        {
            self.timings.pause();
            readback(view)
        } else {
            now
        };
        if self.phase == Phase::Visitor {
            println!("Friends test complete");
        }
        let start = if matches!(phase, Phase::Choice(_)) {
            now
        } else {
            since
        };
        self.enter(phase, start);
    }
}
