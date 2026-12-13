//! Play Starcatch as a fox, equip Blossom, then choose the kitten.

use crate::println;
use familiar_app::{Session, Species};

use super::{Frame, Inputs, Timings};

pub const NAME: &str = "Starcatch";
const BLOSSOM: u8 = 2;

#[derive(Default)]
enum Phase {
    #[default]
    Waiting,
    PressB(u64),
    Round(u64),
    Wardrobe(u64),
    Pets(u64),
    Fittings {
        since: u64,
        remaining: u8,
    },
    Done,
}

#[derive(Default)]
pub struct Replay {
    phase: Phase,
    timings: Timings,
    captured: bool,
    preview: Option<u8>,
    previewed_kitten: bool,
}

impl Replay {
    pub fn inputs(&mut self, session: &Session, now: u64, live: Inputs) -> Inputs {
        // A startup panel capture can run past the intended button press.
        if matches!(self.phase, Phase::Waiting) && now >= 900 {
            self.phase = Phase::PressB(now);
        }
        let contact = match self.phase {
            Phase::Waiting => None,
            Phase::PressB(start) => return (false, now - start < 120, None),
            Phase::Round(_) => session
                .next_lane()
                .map(|lane| (56 + 60 * u16::from(lane), 145)),
            Phase::Wardrobe(start) => match now.saturating_sub(start) {
                450..570 => Some((116, 128)),
                950..1070 => Some((116, 116)),
                _ => None,
            },
            Phase::Pets(start) => match now.saturating_sub(start) {
                200..320 => Some((116, 26)),      // Name
                500..620 => Some((145, 23)),      // Pets
                800..920 => Some((211, 116)),     // Next
                1_100..1_220 => Some((116, 116)), // Choose on release
                _ => None,
            },
            Phase::Fittings { since, remaining } => {
                let pressing = (150..265).contains(&now.saturating_sub(since));
                if remaining == 8 {
                    pressing.then_some((116, 26))
                } else {
                    return (false, pressing, None);
                }
            }
            Phase::Done => return live,
        };
        (false, false, contact)
    }

    /// Readback blocks the panel. Schedule menu touches from its return time
    /// and exclude the deliberate mid-round pause from the worst frame gap.
    pub fn presented(
        &mut self,
        session: &Session,
        frame: Frame,
        readback: impl FnOnce(&str) -> u64,
    ) {
        let now = frame.now;
        if matches!(self.phase, Phase::PressB(_)) && session.playing() {
            self.phase = Phase::Round(now);
            self.timings = Timings::default();
            println!(
                "Starcatch start, outfit {}, species {:?}",
                session.outfit(),
                session.species()
            );
        }
        match self.phase {
            Phase::PressB(start) if now - start > 1_000 => {
                println!("Starcatch test failed to start");
                self.phase = Phase::Done;
            }
            Phase::Round(start) if session.playing() => {
                self.timings.record("STAR", &frame);
                if cfg!(feature = "panel-capture") && !self.captured && now - start >= 10_200 {
                    self.captured = true;
                    self.timings.pause();
                    readback("round");
                }
            }
            Phase::Round(_) if session.results() => {
                let progress = session.pet().progress;
                println!(
                    "Starcatch test complete: {} frames, {} us max gap, {} sync misses, best {}, stars {}",
                    self.timings.frames,
                    self.timings.max_gap_us,
                    frame.misses - self.timings.initial_misses,
                    progress.best,
                    progress.stars
                );
                if self.preview.is_some() {
                    self.phase = Phase::Done;
                } else {
                    self.phase = Phase::Wardrobe(readback("results"));
                }
            }
            Phase::Round(_) => {
                println!("Starcatch test ended without results");
                self.phase = Phase::Done;
            }
            Phase::Wardrobe(start) => {
                let elapsed = now.saturating_sub(start);
                if self.preview.is_none()
                    && let Some(outfit) = session.preview()
                {
                    self.preview = Some(outfit);
                    println!("Starcatch trying outfit {outfit}");
                }
                if elapsed >= 1_300 {
                    let outfit = session.pet().progress.outfit;
                    let home =
                        session.preview().is_none() && !session.playing() && !session.results();
                    if home
                        && outfit == BLOSSOM
                        && self.preview == Some(outfit)
                        && session.species() == Species::Fox
                    {
                        println!("Starcatch wearing outfit {outfit}");
                        self.phase = Phase::Pets(readback("home"));
                    } else {
                        println!("Starcatch wardrobe test failed, equipped {outfit}");
                        self.phase = Phase::Done;
                    }
                }
            }
            Phase::Pets(start) => {
                let pet = session.pet();
                let species = session.species();
                self.previewed_kitten |= species == Species::Kitten && pet.species == Species::Fox;
                if now.saturating_sub(start) < 1_450 {
                    return;
                }
                if !self.previewed_kitten
                    || species != Species::Kitten
                    || pet.species != species
                    || pet.progress.outfit != BLOSSOM
                    || session.preview().is_some()
                {
                    println!(
                        "Starcatch pet selection failed, preview {}, showing {species:?}, confirmed {:?}, outfit {}",
                        self.previewed_kitten, pet.species, pet.progress.outfit
                    );
                    self.phase = Phase::Done;
                    return;
                }
                println!("Starcatch kitten selected, outfit {BLOSSOM}");
                let since = readback("kitten");
                if cfg!(feature = "panel-capture") {
                    self.phase = Phase::Fittings {
                        since,
                        remaining: 8,
                    };
                } else {
                    // Repeat the benchmark with the kitten wearing Blossom.
                    self.phase = Phase::Waiting;
                }
            }
            Phase::Fittings { since, remaining } if now.saturating_sub(since) >= 400 => {
                if let Some(id) = session.preview() {
                    println!("Starcatch fitting {id}");
                    let since = readback("wardrobe");
                    if remaining > 1 {
                        self.phase = Phase::Fittings {
                            since,
                            remaining: remaining - 1,
                        };
                        return;
                    }
                } else {
                    println!("Starcatch fitting failed");
                }
                self.phase = Phase::Done;
            }
            _ => {}
        }
    }
}
