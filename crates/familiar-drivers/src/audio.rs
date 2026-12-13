//! Integer audio processing for the StopWatch ES8311. Both I²S directions
//! use the same 8 kHz, signed 16-bit little-endian stereo format.

/// Stereo frames per second.
pub const SAMPLE_RATE: u32 = 8_000;
/// Bytes occupied by one stereo frame.
pub const FRAME_BYTES: usize = 2 * size_of::<i16>();
/// Duration of one descriptor shared by speech and rhythm capture.
pub const BLOCK_MS: usize = 30;
/// Stereo PCM bytes in one complete descriptor.
pub const BLOCK_BYTES: usize = SAMPLE_RATE as usize / 1_000 * BLOCK_MS * FRAME_BYTES;
/// Number of descriptors in the shared DMA buffer.
pub const BUFFER_BLOCKS: usize = 8;
/// Finite microphone window for learning or matching a rhythm.
pub const TRICK_MS: usize = 960;
/// Number of complete descriptors in one rhythm.
pub const TRICK_BLOCKS: usize = TRICK_MS / BLOCK_MS;
const _: () = assert!(TRICK_MS.is_multiple_of(BLOCK_MS * BUFFER_BLOCKS));

/// Peak-to-peak amplitude across complete stereo frames, measured per
/// channel to reject DC offsets and tolerate a silent channel.
pub fn peak_range(buffer: &[u8]) -> u16 {
    let mut low = [i16::MAX; 2];
    let mut high = [i16::MIN; 2];
    let mut range = 0;
    for frame in buffer.as_chunks::<FRAME_BYTES>().0 {
        for (channel, bytes) in frame.as_chunks::<2>().0.iter().enumerate() {
            let sample = i16::from_le_bytes(*bytes);
            low[channel] = low[channel].min(sample);
            high[channel] = high[channel].max(sample);
            range = range.max(high[channel].abs_diff(low[channel]));
        }
    }
    range
}

/// Peak-to-peak amplitude as a percentage of full scale. Ignore 20 ms of
/// codec startup and any incomplete trailing frame. Measure each channel
/// independently to reject DC offsets and tolerate a silent channel.
/// An empty or too-short recording has level zero.
pub fn peak_percent(buffer: &[u8]) -> u8 {
    let start = SAMPLE_RATE as usize / 50 * FRAME_BYTES;
    let range = buffer.get(start..).map_or(0, peak_range);
    (u32::from(range) * 100 / u32::from(u16::MAX)) as u8
}

/// One rhythm sample block and whether to return it to the DMA chain.
pub struct RhythmBlock<'a> {
    /// One complete block of stereo PCM.
    pub samples: &'a [u8],
    /// Returning a descriptor extends the capture by one block.
    pub recycle: bool,
}

/// Take block `index` from the contiguous bytes visible at the head of DMA.
/// Recycle only enough descriptors to cover the requested window. The last
/// eight stay contiguous until shutdown so a late poll never extends capture.
pub fn rhythm_block(index: usize, available: &[u8]) -> Option<RhythmBlock<'_>> {
    if index >= TRICK_BLOCKS {
        return None;
    }
    const RECYCLE: usize = TRICK_BLOCKS - BUFFER_BLOCKS;
    let offset = index.saturating_sub(RECYCLE) * BLOCK_BYTES;
    Some(RhythmBlock {
        samples: available.get(offset..offset + BLOCK_BYTES)?,
        recycle: index < RECYCLE,
    })
}

const LEAD_MS: usize = 20;
const TAIL_MS: usize = 10;
const FADE_FRAMES: usize = 32;
const FRAMES_PER_MS: usize = SAMPLE_RATE as usize / 1_000;

/// Length of a spoken line with amplifier settling time and a silent tail.
/// A trailing partial descriptor would never rejoin an active DMA chain.
/// Returns zero if the requested duration is outside 1–3200 ms.
pub fn speech_bytes(duration_ms: u32) -> usize {
    if !(1..=3200).contains(&duration_ms) {
        return 0;
    }
    (LEAD_MS + duration_ms as usize + TAIL_MS).div_ceil(BLOCK_MS) * BLOCK_BYTES
}

/// Write whole descriptors of a mono line to both stereo channels. Return
/// bytes written. Pass the running byte total as `offset` at each refill.
/// A misaligned offset, incomplete block or exhausted line writes nothing.
pub fn fill_speech(
    data: &mut [u8],
    offset: usize,
    duration_ms: u32,
    mut sample: impl FnMut(usize) -> i16,
) -> usize {
    if !offset.is_multiple_of(BLOCK_BYTES) {
        return 0;
    }
    let remaining = speech_bytes(duration_ms).saturating_sub(offset);
    let count = data.len().min(remaining) / BLOCK_BYTES * BLOCK_BYTES;
    if count == 0 {
        return 0;
    }
    let frames = duration_ms as usize * FRAMES_PER_MS;
    let samples = data[..count].as_chunks_mut::<FRAME_BYTES>().0;
    for (i, frame) in samples.iter_mut().enumerate() {
        let index = (offset / FRAME_BYTES + i).wrapping_sub(LEAD_MS * FRAMES_PER_MS);
        let value = if index < frames {
            let gain = index.min(frames - 1 - index).min(FADE_FRAMES);
            (i32::from(sample(index)) * gain as i32 / FADE_FRAMES as i32) as i16
        } else {
            0
        };
        let [lo, hi] = value.to_le_bytes();
        *frame = [lo, hi, lo, hi];
    }
    count
}

/// Sweep between two pitches with identical stereo channels and a short
/// fade at each end. Equal pitches produce the diagnostic's steady tone.
pub fn fill_tone(buffer: &mut [u8], from_hz: u16, to_hz: u16) {
    const SINE: [i16; 64] = [
        0, 980, 1951, 2903, 3827, 4714, 5556, 6344, 7071, 7730, 8315, 8819, 9239, 9569, 9808, 9952,
        10000, 9952, 9808, 9569, 9239, 8819, 8315, 7730, 7071, 6344, 5556, 4714, 3827, 2903, 1951,
        980, 0, -980, -1951, -2903, -3827, -4714, -5556, -6344, -7071, -7730, -8315, -8819, -9239,
        -9569, -9808, -9952, -10000, -9952, -9808, -9569, -9239, -8819, -8315, -7730, -7071, -6344,
        -5556, -4714, -3827, -2903, -1951, -980,
    ];
    const FADE: usize = 64;
    let (frames, _) = buffer.as_chunks_mut::<FRAME_BYTES>();
    let count = frames.len();
    let mut phase = 0;
    for (i, frame) in frames.iter_mut().enumerate() {
        let index = phase * SINE.len() / SAMPLE_RATE as usize;
        let gain = i.min(count - 1 - i).min(FADE);
        let sample = (i32::from(SINE[index]) * gain as i32 / FADE as i32) as i16;
        let [lo, hi] = sample.to_le_bytes();
        *frame = [lo, hi, lo, hi];
        let hz = (usize::from(from_hz) * (count - i) + usize::from(to_hz) * i) / count;
        phase = (phase + hz) % SAMPLE_RATE as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: usize = SAMPLE_RATE as usize / 50 * FRAME_BYTES;

    #[test]
    fn startup_noise_and_incomplete_frames_are_ignored() {
        let mut data = [0; START + 2 * FRAME_BYTES + 3];
        data[..4].copy_from_slice(&[0xff, 0x7f, 0x00, 0x80]);
        data[START + 8..].copy_from_slice(&[0xff, 0x7f, 0xff]);
        for len in 0..=data.len() {
            assert_eq!(peak_percent(&data[..len]), 0);
        }
    }

    #[test]
    fn opposing_dc_offsets_do_not_count_as_sound() {
        let mut data = [0; START + 3 * FRAME_BYTES];
        for frame in data.as_chunks_mut::<FRAME_BYTES>().0 {
            *frame = [0xff, 0x7f, 0x00, 0x80];
        }
        assert_eq!(peak_percent(&data), 0);
    }

    #[test]
    fn either_channel_can_reach_half_or_full_scale_without_overflow() {
        for channel in [0, 2] {
            let mut data = [0; START + 2 * FRAME_BYTES];
            let start = START + channel;
            data[start..start + 2].copy_from_slice(&i16::MIN.to_le_bytes());
            assert_eq!(peak_percent(&data), 50);
            let end = start + FRAME_BYTES;
            data[end..end + 2].copy_from_slice(&i16::MAX.to_le_bytes());
            assert_eq!(peak_percent(&data), 100);
        }
    }

    #[test]
    fn a_rhythm_stops_after_exactly_960_ms_even_if_the_last_poll_is_late() {
        let mut buffer = [0; BUFFER_BLOCKS * BLOCK_BYTES];
        let mut next = BUFFER_BLOCKS;
        for (i, block) in buffer
            .as_chunks_mut::<BLOCK_BYTES>()
            .0
            .iter_mut()
            .enumerate()
        {
            block.fill(i as u8);
        }
        let mut head = 0;
        for index in 0..TRICK_BLOCKS {
            let end = (index % BUFFER_BLOCKS + 1) * BLOCK_BYTES;
            assert!(rhythm_block(index, &buffer[head..end - 1]).is_none());
            let block = rhythm_block(index, &buffer[head..]).unwrap();
            assert_eq!(block.samples, &[index as u8; BLOCK_BYTES]);
            if block.recycle {
                buffer[head..end].fill(next as u8);
                head = end % buffer.len();
                next += 1;
            }
        }
        assert_eq!(next * BLOCK_MS, 960);
        assert!(rhythm_block(TRICK_BLOCKS, &buffer).is_none());
    }

    #[test]
    fn speech_refills_preserve_every_sample_and_pad_the_last_descriptor() {
        for duration in [1, 30, 209, 210, 211, 2_573, 3_200] {
            let mut buffer = [0; BUFFER_BLOCKS * BLOCK_BYTES];
            let mut written = 0;
            let mut sampled = 0;
            let frames = duration as usize * FRAMES_PER_MS;
            let total = speech_bytes(duration);
            let mut output = std::vec::Vec::new();
            for blocks in [8, 2, 1, 3, 5].into_iter().cycle() {
                buffer.fill(0xa5);
                let count = fill_speech(
                    &mut buffer[..blocks * BLOCK_BYTES],
                    written,
                    duration,
                    |index| {
                        assert_eq!(sampled, index);
                        sampled += 1;
                        if index % 2 == 0 { i16::MIN } else { i16::MAX }
                    },
                );
                assert!(buffer[count..].iter().all(|&b| b == 0xa5));
                if count == 0 {
                    break;
                }
                output.extend_from_slice(&buffer[..count]);
                written += count;
                assert!(written <= total);
            }
            assert_eq!(sampled, frames);
            assert_eq!(written, total);
            let lead = LEAD_MS * FRAMES_PER_MS;
            let end = lead + frames;
            let stereo = output.as_chunks::<FRAME_BYTES>().0;
            assert!(stereo.len() >= end + TAIL_MS * FRAMES_PER_MS);
            assert!(stereo[..=lead].iter().all(|f| *f == [0; 4]));
            assert!(stereo[end - 1..].iter().all(|f| *f == [0; 4]));
            for frame in stereo {
                assert_eq!(frame[..2], frame[2..]);
            }
            if frames > 2 * FADE_FRAMES {
                assert_eq!(stereo[lead + FADE_FRAMES], [0, 128, 0, 128]);
                assert_eq!(stereo[lead + FADE_FRAMES + 1], [255, 127, 255, 127]);
            }
        }
    }

    #[test]
    fn invalid_or_incomplete_speech_requests_cannot_touch_dma() {
        let mut data = [0xa5; BLOCK_BYTES];
        for (offset, duration) in [(0, 0), (0, 3201), (1, 300), (usize::MAX, 300)] {
            assert_eq!(fill_speech(&mut data, offset, duration, |_| panic!()), 0);
        }
        assert_eq!(fill_speech(&mut data[1..], 0, 300, |_| panic!()), 0);
        assert_eq!(data, [0xa5; BLOCK_BYTES]);
    }

    #[test]
    fn chirps_fade_to_silence_and_drive_both_channels_equally() {
        for (from, to) in [(660, 1175), (220, 175)] {
            let mut data = [0xff; 320 * FRAME_BYTES];
            fill_tone(&mut data, from, to);
            let frames = data.as_chunks::<FRAME_BYTES>().0;
            assert_eq!(frames[0], [0; FRAME_BYTES]);
            assert_eq!(frames.last(), Some(&[0; FRAME_BYTES]));
            assert!((29..=31).contains(&peak_percent(&data)));
            for frame in frames {
                assert_eq!(frame[..2], frame[2..]);
            }
        }
    }

    #[test]
    fn diagnostic_tone_has_110_cycles_in_a_quarter_second() {
        let mut data = [0; SAMPLE_RATE as usize / 4 * FRAME_BYTES];
        fill_tone(&mut data, 440, 440);
        let frames = data.as_chunks::<FRAME_BYTES>().0;
        let sample = |[lo, hi, _, _]: [u8; FRAME_BYTES]| i16::from_le_bytes([lo, hi]);
        let crossings = frames
            .windows(2)
            .filter(|pair| sample(pair[0]) <= 0 && sample(pair[1]) > 0)
            .count();
        assert_eq!(crossings, 110);
    }
}
