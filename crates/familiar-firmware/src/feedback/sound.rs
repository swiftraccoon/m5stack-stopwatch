//! Short pitch sweeps for each pet response.

use familiar_app::Species;

use super::Cue;
use familiar_drivers::audio::fill_tone;

pub(super) fn synthesize(buffer: &mut [u8], species: Species, cue: Cue) {
    // Each pair is one continuous pitch sweep in Hz. Separate fades give
    // the kitten's lower petting notes a pulsing, purr-like rhythm.
    let notes: &[(u16, u16)] = match (species, cue) {
        (Species::Fox, Cue::Greet) => &[(660, 790), (880, 1175)],
        (Species::Fox, Cue::Sleep) => &[(554, 440), (440, 330)],
        (Species::Kitten, Cue::Sleep) => &[(392, 294), (294, 196)],
        (Species::Fox, Cue::Pet) => &[(523, 660), (660, 495)],
        (Species::Fox, Cue::Win) => &[(659, 784), (988, 988), (1175, 1319)],
        (Species::Kitten, Cue::Greet) => &[(440, 698), (698, 587)],
        (Species::Kitten, Cue::Pet) => &[(220, 196), (233, 208), (220, 175)],
        (Species::Kitten, Cue::Win) => &[(523, 587), (659, 784), (988, 1047)],
    };
    let bytes_per_note = buffer.len() / notes.len();
    for (chunk, &(from, to)) in buffer.chunks_exact_mut(bytes_per_note).zip(notes) {
        fill_tone(chunk, from, to);
    }
}
