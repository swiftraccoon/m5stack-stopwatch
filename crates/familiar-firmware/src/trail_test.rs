//! Play each trail through the normal controls, then share a favorite berry.

use crate::println;
use familiar_app::Session;

use super::{Frame, Inputs, Timings};

pub const NAME: &str = "Trail";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Open,
    Select,
    Map,
    Run,
    Finish,
    Picnic,
    Drag,
    Taste,
    Done,
}

#[derive(Default)]
pub struct Replay {
    phase: Phase,
    since: u64,
    region: u8,
    bond: u16,
    timings: Timings,
    captured: bool,
}

impl Replay {
    fn enter(&mut self, phase: Phase, now: u64) {
        self.phase = phase;
        self.since = now;
    }

    pub fn inputs(&mut self, session: &Session, now: u64, live: Inputs) -> Inputs {
        if self.phase == Phase::Waiting && now >= 900 {
            self.enter(Phase::Open, now);
        }
        let ms = now.saturating_sub(self.since);
        let contact = match self.phase {
            Phase::Open if ms < 120 => Some((209, 116)),
            Phase::Select if ms >= 250 => Some((206, 116)),
            Phase::Map if ms >= 300 => return (false, true, None),
            Phase::Run => return (false, session.trail_jump().unwrap_or(false), None),
            Phase::Finish if ms >= 450 => {
                if self.region < 2 {
                    return (true, false, None);
                }
                Some((116, 133))
            }
            // Seed 7 favors the second tray slot. Keep the finger down through
            // readback at the halfway point, then release over the mouth.
            Phase::Picnic if ms >= 300 => {
                let t = (ms - 300).min(300) as u16;
                Some((97 + 10 * t / 300, 180 - 36 * t / 300))
            }
            Phase::Drag if ms < 400 => {
                let t = ms.min(300) as u16;
                Some((107 + 9 * t / 300, 144 - 36 * t / 300))
            }
            Phase::Taste if ms >= 1_700 => return (true, false, None),
            Phase::Done => return live,
            _ => None,
        };
        (false, false, contact)
    }

    pub fn presented(
        &mut self,
        session: &Session,
        frame: Frame,
        readback: impl FnOnce(&str) -> u64,
    ) {
        let now = frame.now;
        // A capture blocks the panel. Start the next gesture after it finishes.
        // The trail clock itself always runs in real time.
        let capture = |view| {
            if cfg!(feature = "panel-capture") {
                readback(view)
            } else {
                now
            }
        };
        if self.phase == Phase::Map && session.trail_jump().is_some() {
            self.enter(Phase::Run, now);
            self.timings = Timings::default();
            self.captured = false;
            println!("Trail start region {}", self.region);
        }
        let elapsed = now.saturating_sub(self.since);
        let index = usize::from(self.region);
        match self.phase {
            Phase::Open | Phase::Select if session.trail_map() == Some(self.region) => {
                self.enter(Phase::Map, capture(["map 0", "map 1", "map 2"][index]));
            }
            Phase::Run if session.trail_jump().is_some() => {
                self.timings.record("TRAIL", &frame);
                // The opening jump is predictable in all three regions.
                if cfg!(feature = "panel-capture") && !self.captured && elapsed >= 1_830 {
                    self.captured = true;
                    self.timings.pause();
                    capture(["run 0", "run 1", "run 2"][index]);
                }
            }
            Phase::Run => {
                let Some((fruit, medal)) = session.trail_result() else {
                    println!("Trail ended without results");
                    self.phase = Phase::Done;
                    return;
                };
                println!(
                    "Trail region {} complete: {} frames, {} us max gap, {} sync misses, {} fruit, medal {}",
                    self.region,
                    self.timings.frames,
                    self.timings.max_gap_us,
                    frame.misses - self.timings.initial_misses,
                    fruit,
                    medal
                );
                let end = capture(["finish 0", "finish 1", "finish 2"][index]);
                if medal == 0 || session.pet().progress.medals[index] != medal {
                    println!("Trail medal check failed");
                    self.phase = Phase::Done;
                } else {
                    self.enter(Phase::Finish, end);
                }
            }
            Phase::Finish if self.region < 2 && session.trail_map() == Some(self.region) => {
                self.region += 1;
                self.enter(Phase::Select, now);
            }
            Phase::Finish if self.region == 2 && session.picnicking() => {
                self.bond = session.pet().bond;
                self.enter(Phase::Picnic, capture("picnic"));
            }
            Phase::Picnic if elapsed >= 600 => self.enter(Phase::Drag, capture("drag")),
            Phase::Drag if elapsed >= 400 => {
                let bond = session.pet().bond;
                if session.picnicking() && bond == self.bond + 3 {
                    println!("Trail favorite berry, bond {} to {bond}", self.bond);
                    self.enter(Phase::Taste, now);
                } else {
                    println!("Trail picnic failed, bond {} to {bond}", self.bond);
                    self.phase = Phase::Done;
                }
            }
            Phase::Taste if elapsed >= 1_700 && !session.picnicking() => {
                println!(
                    "Trail test complete, medals {:?}, bond {}",
                    session.pet().progress.medals,
                    session.pet().bond
                );
                self.phase = Phase::Done;
            }
            Phase::Waiting | Phase::Done => {}
            _ if elapsed >= 3_000 => {
                println!("Trail test timed out in {:?}", self.phase);
                self.phase = Phase::Done;
            }
            _ => {}
        }
    }
}
