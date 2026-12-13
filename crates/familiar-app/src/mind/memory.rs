//! Six preferences, three recent events and one learned clap pattern.
//! The order here fixes the persistent IDs regardless of model changes.

use super::{Context, Session};

pub(super) const EVENTS: [Context; 14] = [
    Context::Cuddle,
    Context::Walk,
    Context::Rock,
    Context::Balance,
    Context::Stars,
    Context::Hop,
    Context::Berry,
    Context::Bloom,
    Context::Firefly,
    Context::Moth,
    Context::Friend,
    Context::Snack,
    Context::Wash,
    Context::Sleep,
];

impl Session {
    pub(crate) const MEMORY_SCHEMA: u8 = 1;

    pub(crate) fn memory_bytes(&self) -> [u8; 16] {
        self.mind.memory
    }

    pub(crate) fn load_memory(&mut self, bytes: [u8; 16]) {
        if bytes[0] != Self::MEMORY_SCHEMA {
            return;
        }
        // IDs must be distinct, newest first, with unoccupied slots last.
        let mut seen = 0u16;
        let mut age = self.pet.age_ticks.min(u32::from(u16::MAX)) as u16;
        for &[id, lo, hi] in bytes[4..13].as_chunks::<3>().0 {
            let stamp = u16::from_le_bytes([lo, hi]);
            if usize::from(id) > EVENTS.len()
                || stamp > age
                || (id == 0 && stamp != 0)
                || (id != 0 && seen & (1 | (1 << id)) != 0)
            {
                return;
            }
            seen |= 1 << id;
            age = stamp;
        }
        self.mind.memory = bytes;
    }

    pub(crate) fn rhythm(&self) -> [u8; 3] {
        self.mind.memory[13..].try_into().unwrap()
    }

    pub(crate) fn learn_rhythm(&mut self, pattern: [u8; 3]) {
        self.mind.memory[0] = Self::MEMORY_SCHEMA;
        self.mind.memory[13..].copy_from_slice(&pattern);
    }

    pub(crate) fn memory(&self, slot: usize) -> Option<(Context, u16)> {
        let &[id, lo, hi] = self.mind.memory[4..13].as_chunks::<3>().0.get(slot)?;
        Some((
            EVENTS[usize::from(id.checked_sub(1)?)],
            u16::from_le_bytes([lo, hi]),
        ))
    }

    pub(crate) fn favorite_activity(&self) -> Option<Context> {
        // No favorite until the player chooses an activity at least twice.
        let mut best = 1;
        let mut favorite = None;
        for (i, &event) in EVENTS[..6].iter().enumerate() {
            let count = self.mind.memory[1 + i / 2] >> (4 * (i % 2)) & 15;
            if count > best {
                best = count;
                favorite = Some(event);
            }
        }
        favorite
    }

    pub(super) fn remember(&mut self, event: Context) {
        let Some(i) = EVENTS.iter().position(|&e| e == event) else {
            return;
        };
        let memory = &mut self.mind.memory;
        memory[0] = Self::MEMORY_SCHEMA;
        // Halve all six scores together on saturation. Even after a long
        // streak a new game can become a favorite in a few sessions.
        if i < 6 {
            let shift = (i % 2) * 4;
            if (memory[1 + i / 2] >> shift) & 15 == 15 {
                for n in &mut memory[1..4] {
                    *n = (*n >> 1) & 0x77;
                }
            }
            memory[1 + i / 2] += 1 << shift;
        }
        let id = i as u8 + 1;
        let events = memory[4..13].as_chunks_mut::<3>().0;
        let end = events.iter().position(|e| e[0] == id).unwrap_or(2);
        events[..=end].rotate_right(1);
        let [lo, hi] = (self.pet.age_ticks.min(u32::from(u16::MAX)) as u16).to_le_bytes();
        events[0] = [id, lo, hi];
    }
}
