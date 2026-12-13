//! Match the spacing of two to four claps. Only the gaps survive an attempt.

use familiar_drivers::audio::{BLOCK_MS, FRAME_BYTES, SAMPLE_RATE, TRICK_MS, peak_range};

// One tick is 10 ms. Each 30 ms DMA block contributes three ticks.
const TICK_BYTES: usize = SAMPLE_RATE as usize / 100 * FRAME_BYTES;
const TICKS: usize = TRICK_MS / 10;
const SETTLING: usize = 2;
const MAX_SPAN: usize = TICKS - SETTLING - 1;
const MIN_GAP: u8 = 10;
const _: () = assert!(BLOCK_MS.is_multiple_of(10) && MAX_SPAN <= u8::MAX as usize);

pub(super) struct Recorder {
    levels: [u8; TICKS],
    used: usize,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            levels: [0; TICKS],
            used: 0,
        }
    }
}

impl Recorder {
    /// Accept whole 10 ms windows of signed 16-bit little-endian stereo.
    /// Keep only peak-to-peak levels. Either channel can be silent or biased.
    pub(super) fn push(&mut self, stereo: &[u8]) {
        for (level, window) in self.levels[self.used..]
            .iter_mut()
            .zip(stereo.as_chunks::<TICK_BYTES>().0)
        {
            *level = (peak_range(window) >> 8) as u8;
            self.used += 1;
        }
    }

    /// Skip codec startup once per recording. A clap must clear 3% of full
    /// scale and three times the mean level of the quietest 30 ms.
    pub(super) fn pattern(&self) -> Option<[u8; 3]> {
        let levels = self.levels.get(SETTLING..self.used)?;
        let threshold = levels
            .windows(3)
            .map(|window| window.iter().copied().map(u16::from).sum::<u16>())
            .min()?
            .max(8);
        let mut onset = None;
        let mut quiet = 0;
        let mut gaps = [0; 3];
        let mut count = 0;
        for (tick, &level) in levels.iter().enumerate() {
            if u16::from(level) < threshold {
                quiet += 1;
                continue;
            }
            let tick = tick as u8;
            if let Some(start) = onset {
                let gap = tick - start;
                // Group short echoes. Require 30 ms of quiet to rearm and
                // reject sustained sounds even if they pause and start again.
                if quiet < 3 || gap < MIN_GAP {
                    if gap >= 12 {
                        return None;
                    }
                    quiet = 0;
                    continue;
                }
                *gaps.get_mut(count)? = gap;
                count += 1;
            }
            onset = Some(tick);
            quiet = 0;
        }
        (count > 0).then_some(gaps)
    }
}

/// Nonzero gaps in 10 ms units, followed by zero padding.
pub(super) fn valid(pattern: [u8; 3]) -> bool {
    pattern[0] != 0
        && (pattern[1] != 0 || pattern[2] == 0)
        && pattern.iter().all(|&gap| gap == 0 || gap >= MIN_GAP)
        && pattern.into_iter().map(usize::from).sum::<usize>() <= MAX_SPAN
}

/// Allow 50 ms of jitter or 20% for longer gaps, with the same clap count.
pub(super) fn matches(first: [u8; 3], second: [u8; 3]) -> bool {
    valid(first)
        && valid(second)
        && first
            .into_iter()
            .zip(second)
            .all(|(a, b)| a.abs_diff(b) <= (a.max(b) / 5).max(5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use familiar_drivers::audio::{BLOCK_BYTES, TRICK_BLOCKS};

    fn record(channel: usize, amplitude: impl Fn(usize) -> i16) -> Option<[u8; 3]> {
        let mut recorder = Recorder::default();
        let mut block = [0u8; BLOCK_BYTES];
        for index in 0..TRICK_BLOCKS {
            for (tick, window) in block.as_chunks_mut::<TICK_BYTES>().0.iter_mut().enumerate() {
                let peak = amplitude(index * (BLOCK_MS / 10) + tick);
                for (i, frame) in window
                    .as_chunks_mut::<FRAME_BYTES>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let mut stereo = [i16::MIN, i16::MAX];
                    stereo[channel] = if i % 2 == 0 { peak } else { -peak };
                    frame[..2].copy_from_slice(&stereo[0].to_le_bytes());
                    frame[2..].copy_from_slice(&stereo[1].to_le_bytes());
                }
            }
            recorder.push(&block);
        }
        recorder.pattern()
    }

    #[test]
    fn both_channels_and_claps_across_block_boundaries_work() {
        for channel in 0..2 {
            let result = record(channel, |tick| match tick {
                0..=1 => i16::MAX, // Startup transient
                11..=14 | 41..=42 => 12_000,
                17 | 46 => 4_000, // Early reflections
                61..=63 => 2_000,
                85 => i16::MAX,
                _ => 140,
            });
            assert_eq!(result, Some([30, 20, 24]));
        }
    }

    #[test]
    fn spacing_survives_a_different_start_time_volume_and_background() {
        let first = record(0, |tick| match tick {
            5 | 24 | 65 => 8_000,
            _ => 0,
        });
        let second = record(1, |tick| match tick {
            22 | 44 | 79 => 20_000,
            _ => 2_000 + (tick % 8) as i16 * 300,
        });
        assert_eq!(first, Some([19, 41, 0]));
        assert_eq!(second, Some([22, 35, 0]));
        assert!(matches(first.unwrap(), second.unwrap()));
    }

    #[test]
    fn empty_silent_and_sustained_input_never_learn_a_trick() {
        let mut recorder = Recorder::default();
        recorder.push(&[0xff; TICK_BYTES - 1]);
        assert_eq!(recorder.pattern(), None);
        assert_eq!(record(0, |_| 0), None);
        assert_eq!(record(0, |_| i16::MAX), None);
        assert_eq!(record(0, |i| (i % 9) as i16 * 170 + 12_000), None);
        assert_eq!(
            record(1, |i| if matches!(i, 5..=29 | 60..=80) {
                8_000
            } else {
                0
            }),
            None
        );
    }

    #[test]
    fn reject_isolated_echoes_and_excess_claps_instead_of_truncating() {
        for ticks in [&[17, 24][..], &[12, 24, 36, 48, 60]] {
            assert_eq!(
                record(0, |i| if ticks.contains(&i) { 4_000 } else { 0 }),
                None
            );
        }
        assert_eq!(
            record(0, |i| if i == 2 || i == 95 { 4_000 } else { 0 }),
            Some([93, 0, 0])
        );
    }

    #[test]
    fn ignore_padding_but_require_the_same_count_and_rhythm() {
        assert!(matches([20, 0, 0], [25, 0, 0]));
        assert!(matches([50, 0, 0], [40, 0, 0]));
        assert!(!matches([20, 0, 0], [20, 20, 0]));
        assert!(!matches([20, 40, 0], [40, 20, 0]));
        assert!(!matches([20, 0, 0], [45, 0, 0]));
        for invalid in [[0; 3], [5, 0, 0], [20, 0, 20], [40, 40, 40], [255; 3]] {
            assert!(!matches(invalid, invalid));
        }
    }
}
