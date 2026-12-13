//! Brief invitations on the home screen. Pet birthdays follow saved age.
//! Local time can suggest an activity, never advance care or grant a prize.

use familiar_core::TICK_MINUTES;
use familiar_drivers::rtc::{DateTime, Weekday};

use crate::{Display, Session};

#[cfg(test)]
mod tests;
mod view;

pub(super) use view::{draw, prompt};

const DAY_TICKS: u32 = 24 * 60 / TICK_MINUTES as u32;
const INVITE_MS: u64 = 6_000;
const CELEBRATE_MS: u64 = 3_000;

type Date = (u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Occasion {
    Birthday,
    Sunrise,
    Petals,
    Bubbles,
    Leaves,
    Snow,
    Lanterns,
    Bedtime,
}

fn routine(month: u8, minute: u16) -> Option<Occasion> {
    use Occasion::*;

    match minute / 60 {
        7..=10 => Some(Sunrise),
        11..=17 => Some(match month {
            3..=5 => Petals,
            6..=8 => Bubbles,
            9..=11 => Leaves,
            _ => Snow,
        }),
        18..=20 => Some(Lanterns),
        21..=23 => Some(Bedtime),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Invitation {
    event: Occasion,
    since: u64,
    celebrating: bool,
}

#[derive(Default)]
pub(super) struct Calendar {
    latest: Option<(Date, u16)>,
    routine: Option<Occasion>,
    offered: bool,
    birthday: bool,
    current: Option<Invitation>,
    next_invite: u64,
}

impl Session {
    /// Supply the local (year since 2000, month, day) after [`Self::observe_watch`].
    /// Missing or backward readings suspend daily invitations until the local
    /// clock catches up to the latest trusted minute of this boot.
    pub fn set_calendar(&mut self, date: Option<(u8, u8, u8)>) {
        let stamp = date
            .zip(self.local_minute())
            .filter(|&((year, month, day), _)| {
                DateTime::new(0, 0, 0, Weekday::Sunday, day, month, year).is_some()
            });
        let calendar = &mut self.calendar;
        let previous = calendar.latest;
        calendar.routine = None;
        if let Some((date, minute)) = stamp
            && previous.is_none_or(|last| last <= (date, minute))
        {
            let event = routine(date.1, minute);
            if previous.is_none_or(|(last, time)| last != date || routine(last.1, time) != event) {
                calendar.offered = false;
            }
            calendar.latest = stamp;
            calendar.routine = event;
        }
        if let Some(invite) = calendar.current
            && invite.event != Occasion::Birthday
            && Some(invite.event) != calendar.routine
        {
            calendar.current = None;
        }
    }

    /// Queue birthdays across sleep, menus and games. Crossing the threshold
    /// once matters, so reopening a checkpoint cannot replay the celebration.
    pub(super) fn update_calendar(&mut self, previous_ticks: u32) {
        if self.pet.age_ticks != previous_ticks
            && self.pet.age_ticks / DAY_TICKS > previous_ticks / DAY_TICKS
        {
            self.calendar.birthday = true;
        }
        if self.calendar.current.is_none()
            && !self.calendar.birthday
            && (self.calendar.offered || self.calendar.routine.is_none())
        {
            return;
        }
        let visible = self.pet.alive
            && !self.pet.asleep
            && self.play.home()
            && !self.nest.open
            && !self.companion_active()
            && !self.showing_details()
            && !self.nest.available()
            && self.display().0 == Display::Active
            && self.now_ms >= self.play.hint_until
            && self.feedback().is_none()
            && self
                .play
                .reward
                .is_none_or(|(start, _, _)| self.now_ms - start >= 1450);
        let reserve = self.power_saving();
        let calendar = &mut self.calendar;
        if !visible {
            calendar.current = None;
            return;
        }
        if let Some(invite) = calendar.current {
            let duration = if invite.celebrating {
                CELEBRATE_MS
            } else {
                INVITE_MS
            };
            // A touch begun on an expiring invitation must never launch the
            // wish underneath it. Its release is consumed by calendar_tapped.
            if self.now_ms - invite.since >= duration
                && (invite.celebrating || self.touch.is_none())
                || reserve && invite.event == Occasion::Bedtime
            {
                calendar.current = None;
            }
            return;
        }
        // A prompt never takes over a wish already under the player's finger.
        if self.touch.is_some() || self.now_ms < calendar.next_invite {
            return;
        }
        let event = if calendar.birthday {
            calendar.birthday = false;
            Occasion::Birthday
        } else if let Some(event) = calendar.routine
            && !calendar.offered
            && !(reserve && event == Occasion::Bedtime)
        {
            calendar.offered = true;
            event
        } else {
            return;
        };
        calendar.current = Some(Invitation {
            event,
            since: self.now_ms,
            celebrating: false,
        });
        // Keep the normal wish visible between coincident events.
        calendar.next_invite = self.now_ms.saturating_add(30_000);
    }

    pub(super) fn calendar_tapped(&mut self) -> bool {
        let Some(invite) = self.calendar.current.filter(|invite| !invite.celebrating) else {
            return false;
        };
        self.calendar.current = None;
        if self.now_ms - invite.since >= INVITE_MS {
            return true;
        }
        if invite.event == Occasion::Bedtime {
            if !self.power_saving() {
                self.start_rock();
            }
        } else {
            self.motion.greet(self.now_ms);
            self.calendar.current = Some(Invitation {
                event: invite.event,
                since: self.now_ms,
                celebrating: true,
            });
        }
        true
    }
}
