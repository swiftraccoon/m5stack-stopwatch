//! The same sparse features and matrix dimensions drive training and inference.

use crate::{Context, Input, WORDS};

pub(crate) const HIDDEN: usize = 24;
pub(crate) const SCALE: i32 = 32;
pub(crate) const GESTURES: usize = 4;
pub(crate) const CONTEXTS: usize = Context::Sleep as usize + 1;
pub(crate) const OUTPUTS: usize = WORDS.len() + GESTURES;
pub(crate) const START: usize = WORDS.len();
pub(crate) const INPUTS: usize = CONTEXTS + 3 + 2 + 2 + 2 + (WORDS.len() + 1) * 2;
pub(crate) const PARAMETERS: usize = (INPUTS + OUTPUTS) * HIDDEN;

pub(crate) fn features(input: Input, first: usize, last: usize) -> [usize; 7] {
    let stage = CONTEXTS + 3;
    let bond = stage + 2;
    let recall = bond + 2;
    let prefix = recall + 2;
    [
        input.context as usize,
        CONTEXTS + usize::from(input.temperament.min(2)),
        stage + usize::from(input.stage >= 3),
        bond + usize::from(input.bond >= 6),
        recall + usize::from(input.recall),
        prefix + first,
        prefix + WORDS.len() + 1 + last,
    ]
}

pub(crate) const MAX_CHOICES: usize = 12;
pub(crate) const ENDINGS: &[u8] = b".!?";

pub(crate) fn root(input: Input) -> usize {
    2 * (input.context as usize * 2 + usize::from(input.recall))
}
