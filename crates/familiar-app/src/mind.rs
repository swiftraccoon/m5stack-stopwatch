//! Couple language and gestures to confirmed moments in the game. This
//! layer observes care and rewards. It cannot issue care actions.

mod memory;
#[cfg(test)]
mod tests;
mod view;

use crate::{Session, Speech};
use familiar_mind::{Context, Input, Thought, respond};
pub(super) use view::{bubble, menu};

#[derive(Default)]
pub(super) struct Mind {
    memory: [u8; 16],
    pending: Option<(Context, u64)>,
    reply: Option<Reply>,
    last: Option<Thought>,
    next_auto: u64,
    visits: u32,
    next_greeting: u64,
}

pub(super) struct Reply {
    pub thought: Thought,
    pub voice: Option<Speech>,
    pub start: u64,
    pub recall: bool,
    context: Context,
}

impl Session {
    /// The current speech bubble. Available even with sound turned off.
    pub fn line(&self) -> Option<&str> {
        Some(self.reply()?.thought.text())
    }

    /// The pet's spoken or musical reply, only with sound enabled.
    pub fn speech(&self) -> Option<Speech> {
        if !self.feedback_enabled().0 {
            return None;
        }
        if let Some(elapsed) = self.dance() {
            return Some(Speech::echo(self.now_ms - elapsed, self.rhythm()));
        }
        let reply = self.reply()?;
        let voice = reply.voice?;
        (self.now_ms - reply.start < u64::from(voice.duration_ms) + 300).then_some(voice)
    }

    pub(super) fn reply(&self) -> Option<&Reply> {
        let reply = self.mind.reply.as_ref()?;
        self.can_talk().then_some(reply)
    }

    pub(super) fn invitation(&self) -> Option<Context> {
        let reply = self.reply()?;
        if !reply.recall || self.power_saving() {
            return None;
        }
        match reply.context {
            event @ (Context::Walk | Context::Balance | Context::Rock | Context::Stars) => {
                Some(event)
            }
            _ => None,
        }
    }

    fn can_talk(&self) -> bool {
        self.pet.alive
            && !self.pet.asleep
            && self.play.home()
            && !self.nest.open
            && !self.showing_details()
            && !self.companion_active()
            && !self.dimmed()
    }

    pub(super) fn experience(&mut self, event: Context) {
        self.remember(event);
        self.mind.pending = Some((event, self.now_ms));
    }

    pub(super) fn greet_player(&mut self) {
        if self.now_ms < self.mind.next_auto.max(self.mind.next_greeting)
            || !self.can_talk()
            || self.power_saving()
        {
            return;
        }
        let visits = self.mind.visits;
        self.mind.visits = visits.wrapping_add(1);
        let event = match visits % 3 {
            0 => self.favorite_activity(),
            1 => self.memory(0).map(|(e, _)| e),
            _ => None,
        };
        self.say(event.unwrap_or(Context::Hello), event.is_some());
        self.mind.next_greeting = self.now_ms.saturating_add(20_000);
    }

    pub(super) fn update_mind(&mut self) {
        if let Some(reply) = self.mind.reply.as_ref() {
            let lifetime = reply.voice.map_or(0, |s| u64::from(s.duration_ms)) + 650;
            if (self.now_ms - reply.start >= lifetime.max(3200) && self.touch.is_none())
                || !self.can_talk()
            {
                self.mind.reply = None;
            }
        }
        let Some((event, at)) = self.mind.pending else {
            return;
        };
        if self.now_ms - at > 15_000 || self.pet.asleep || !self.pet.alive {
            self.mind.pending = None;
        } else if self.can_talk() {
            self.mind.pending = None;
            if self.now_ms >= self.mind.next_auto && !self.power_saving() {
                self.say(event, false);
            }
        }
    }

    pub(super) fn say(&mut self, context: Context, recall: bool) {
        self.mind.pending = None;
        if !self.can_talk() {
            return;
        }
        let input = Input {
            context,
            recall,
            temperament: self.pet.temperament as u8,
            stage: self.pet.stage as u8,
            bond: self.pet.bond,
            variant: self.pet.seed ^ (self.now_ms as u32).rotate_left(9) ^ self.pet.age_ticks,
        };
        let thought = respond(input, self.mind.last.as_ref());
        let voice = Speech::compose(thought.text(), &self.pet, self.now_ms);
        self.mind.reply = Some(Reply {
            thought,
            voice,
            start: self.now_ms,
            context,
            recall,
        });
        self.mind.last = Some(thought);
        self.mind.next_auto = self.now_ms.saturating_add(6000);
    }
}
