//! Quantized forward pass shared with the training checks.

use crate::features::{HIDDEN, INPUTS, SCALE};

pub(crate) struct Network<'a>(pub(crate) &'a [u8]);

impl Network<'_> {
    fn row(&self, row: usize) -> &[u8] {
        &self.0[row * HIDDEN..(row + 1) * HIDDEN]
    }

    fn encode(&self, features: [usize; 7]) -> [i32; HIDDEN] {
        let mut hidden = [0; HIDDEN];
        for feature in features {
            for (sum, weight) in hidden.iter_mut().zip(self.row(feature)) {
                *sum += i32::from(*weight as i8);
            }
        }
        hidden.map(|sum| sum.clamp(-SCALE, SCALE))
    }

    fn score(&self, hidden: &[i32; HIDDEN], token: usize) -> i32 {
        hidden
            .iter()
            .zip(self.row(INPUTS + token))
            .map(|(activation, weight)| activation * i32::from(*weight as i8))
            .sum()
    }

    // Return the sum of positive integer weights for sampling. The host
    // checks the deployed probabilities through this same path.
    pub(crate) fn distribution(
        &self,
        active: [usize; 7],
        scores: &mut [i32],
        token: impl Fn(usize) -> usize,
    ) -> i32 {
        let hidden = self.encode(active);
        let mut peak = i32::MIN;
        for (index, score) in scores.iter_mut().enumerate() {
            *score = self.score(&hidden, token(index));
            peak = peak.max(*score);
        }

        // exp(-x) scaled by 1024 at quarter-logit steps. Keep a little
        // probability on rare alternatives. No floating point on the watch.
        const WEIGHTS: [u16; 25] = [
            1024, 797, 621, 484, 377, 293, 228, 178, 139, 108, 84, 65, 51, 40, 31, 24, 19, 15, 11,
            9, 7, 5, 4, 3, 3,
        ];
        let mut total = 0;
        for score in scores.iter_mut() {
            let delta = (peak - *score + SCALE * SCALE / 8) / (SCALE * SCALE / 4);
            *score = i32::from(WEIGHTS[(delta as usize).min(WEIGHTS.len() - 1)]);
            total += *score;
        }

        total
    }
}
