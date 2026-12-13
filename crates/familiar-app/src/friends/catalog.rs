//! Album order, milestones and artwork. A visitor follows the pet's existing
//! achievements, so adding a card does not change the checkpoint format.

use familiar_core::{BABY_TICKS, Pet};
use familiar_render::Rgb565;

use crate::critters::{BAT, BEE, BIRD, BUTTERFLY, DRAGON, FIREFLY, Sprite};
use crate::hud::{COLORS, GOLD, LABEL};

pub(crate) const MINT: Rgb565 = Rgb565(0x7ff9);

enum Milestone {
    Hatch,
    Bond(u16),
    GroveMedal,
    Starcatch(u8),
    Child,
    AllGold,
}

pub(crate) struct Friend {
    pub name: &'static str,
    pub species: &'static str,
    milestone: Milestone,
    pub hint: &'static str,
    pub poses: &'static [Sprite; 3],
    pub beat_ms: u64,
    /// Flower center in the home viewport and petal color.
    pub flower: (usize, usize, Rgb565),
}

impl Friend {
    pub fn unlocked(&self, pet: &Pet) -> bool {
        match self.milestone {
            Milestone::Hatch => true,
            Milestone::Bond(required) => pet.bond >= required,
            Milestone::GroveMedal => pet.progress.medals[0] > 0,
            Milestone::Starcatch(score) => pet.progress.best >= score,
            Milestone::Child => pet.age_ticks >= BABY_TICKS,
            Milestone::AllGold => pet.progress.medals == [3; 3],
        }
    }
}

// Honey is always available. Append cards to preserve existing album indices.
pub(crate) const FRIENDS: &[Friend] = &[
    Friend {
        name: "HONEY",
        species: "BEE",
        milestone: Milestone::Hatch,
        hint: "",
        poses: &BEE,
        beat_ms: 42,
        flower: (28, 128, GOLD),
    },
    Friend {
        name: "POPPY",
        species: "BUTTERFLY",
        milestone: Milestone::Bond(6),
        hint: "REACH 6 BOND",
        poses: &BUTTERFLY,
        beat_ms: 104,
        flower: (130, 126, COLORS[3]),
    },
    Friend {
        name: "SKYE",
        species: "BLUEBIRD",
        milestone: Milestone::GroveMedal,
        hint: "WIN GROVE",
        poses: &BIRD,
        beat_ms: 76,
        flower: (117, 132, COLORS[2]),
    },
    Friend {
        name: "SPARK",
        species: "FIREFLY",
        milestone: Milestone::Starcatch(40),
        hint: "40 IN STARCATCH",
        poses: &FIREFLY,
        beat_ms: 62,
        flower: (39, 132, MINT),
    },
    Friend {
        name: "ECHO",
        species: "BAT",
        milestone: Milestone::Child,
        hint: "REACH CHILD",
        poses: &BAT,
        beat_ms: 90,
        flower: (137, 134, COLORS[1]),
    },
    Friend {
        name: "NOVA",
        species: "DRAGON",
        milestone: Milestone::AllGold,
        hint: "3 GOLD MEDALS",
        poses: &DRAGON,
        beat_ms: 111,
        flower: (22, 135, LABEL),
    },
];

// Eight markers fit on the album strip. The visitor rotation needs a
// guaranteed first guest even before the pet earns its first milestone.
const _: () = {
    assert!(matches!(FRIENDS[0].milestone, Milestone::Hatch));
    assert!(FRIENDS.len() <= 8, "widen or paginate the album strip");
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_the_display_and_have_distinct_names_and_flowers() {
        for (index, friend) in FRIENDS.iter().enumerate() {
            let name = friend.name;
            let (x, y, _) = friend.flower;
            assert!(friend.beat_ms > 0, "{name} needs a wing period");
            assert!(
                (20..=140).contains(&x) && (3..=137).contains(&y),
                "{name} flower"
            );
            for other in &FRIENDS[..index] {
                assert_ne!(name, other.name);
                let (other_x, other_y, _) = other.flower;
                assert!(
                    x.abs_diff(other_x) > 6 || y.abs_diff(other_y) > 6,
                    "{name} flower overlaps {}",
                    other.name
                );
            }

            // Five columns plus a space per glyph. The name is double size.
            let hint = (!matches!(friend.milestone, Milestone::Hatch)).then_some((friend.hint, 20));
            for (text, limit) in [(name, 8), (friend.species, 17)].into_iter().chain(hint) {
                assert!(
                    !text.trim().is_empty() && text.len() <= limit,
                    "{name} label {text:?}"
                );
                assert!(
                    text.bytes()
                        .all(|byte| matches!(byte, b'A'..=b'Z' | b'0'..=b'9' | b' ' | b'+')),
                    "{name} uses an unsupported glyph in {text:?}"
                );
            }
        }
    }
}
