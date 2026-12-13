#[path = "../examples/train/corpus.rs"]
mod corpus;

use std::collections::BTreeSet;

use familiar_mind::{Context, Input, WORDS, think, visit_sentences};

fn scene(context: Context) -> Input {
    Input {
        context,
        temperament: 0,
        stage: 1,
        bond: 0,
        variant: 0,
        recall: false,
    }
}

#[test]
fn every_legal_path_fits_the_watch_and_uses_known_words() {
    assert!(WORDS.len() <= 120);
    assert!(WORDS.windows(2).all(|pair| pair[0] < pair[1]));
    let mut sentences = BTreeSet::new();
    let mut vocabulary = BTreeSet::new();
    visit_sentences(|line| {
        assert!(line.ends_with(['.', '!', '?']));
        assert!(
            line.bytes()
                .all(|b| b.is_ascii_uppercase() || b" '!?.".contains(&b))
        );
        let words: Vec<_> = line.split(' ').collect();
        assert!((2..=6).contains(&words.len()));
        let mut rows = 1;
        let mut used = 0;
        for word in words {
            assert!(!word.is_empty() && word.len() <= 18);
            if used + word.len() > 18 {
                rows += 1;
                used = 0;
            }
            used += word.len() + 1;
            vocabulary.insert(word.trim_end_matches(['.', '!', '?']).to_owned());
        }
        assert!(rows <= 2, "{line}");
        sentences.insert(line.to_owned());
    });
    assert!(
        vocabulary
            .iter()
            .map(String::as_str)
            .eq(WORDS.iter().copied())
    );
    assert!(sentences.len() >= 250);
}

// Match the original dialogue independently of the trainer's binary encoder.
fn matches(pattern: &str, line: &str) -> bool {
    pattern.as_bytes().last() == line.as_bytes().last()
        && pattern.split(' ').count() == line.split(' ').count()
        && pattern[..pattern.len() - 1]
            .split(' ')
            .zip(line[..line.len() - 1].split(' '))
            .all(|(slot, word)| slot.split('|').any(|option| option == word))
}

#[test]
fn each_scene_has_variety_and_stays_grounded_in_the_right_event() {
    for (recall, lines) in [(false, corpus::EVENTS), (true, corpus::MEMORIES)] {
        let mut scenes = BTreeSet::new();
        let mut matched_tone = 0;
        const TRIALS: usize = 300;
        for &(context, _, _, _) in lines {
            if !scenes.insert(context as usize) {
                continue;
            }
            let mut sentences = BTreeSet::new();
            let mut tone_matches = 0;
            let mut gestures = 0;
            for i in 0..TRIALS {
                let input = Input {
                    context,
                    recall,
                    variant: i as u32,
                    temperament: (i % 3) as u8,
                    stage: [1, 4][i / 3 % 2],
                    bond: [0, 6][i / 6 % 2],
                };
                let thought = think(input);
                let (_, tone, gesture, _) = lines
                    .iter()
                    .find(|(topic, _, _, pattern)| {
                        *topic == context && matches(pattern, thought.text())
                    })
                    .unwrap_or_else(|| panic!("{input:?} gave {}", thought.text()));
                tone_matches += usize::from(*tone as u8 == input.temperament);
                gestures += usize::from(*gesture == thought.gesture());
                if !recall {
                    assert!(
                        !thought.text().contains("REMEMBER") && !thought.text().contains("AGAIN")
                    );
                }
                sentences.insert(thought.text().to_owned());
            }
            assert!(
                sentences.len() >= if recall { 4 } else { 7 },
                "{context:?} {sentences:?}"
            );
            matched_tone += tone_matches;
            assert!(tone_matches * 5 > TRIALS * 2, "{context:?} {tone_matches}");
            assert!(gestures * 3 > TRIALS * 2, "{context:?} {gestures}");
        }
        assert!(matched_tone * 100 > TRIALS * scenes.len() * 55);
    }
}

#[test]
fn model_can_combine_words_withheld_from_training() {
    // Only MAY ... THIS, MAY ... THAT and CAN ... THIS are training readings.
    assert!((0..1024).any(|variant| {
        think(Input {
            variant,
            ..scene(Context::Bloom)
        })
        .text()
            == "CAN I WEAR THAT BLOOM?"
    }));
}

#[test]
fn growing_up_and_bonding_change_the_voice() {
    let mut short = [0; 2];
    let mut warm = [0; 2];
    let mut scenes = BTreeSet::new();
    for &(context, _, _, _) in corpus::EVENTS {
        if !scenes.insert(context as usize) {
            continue;
        }
        for variant in 0..120 {
            let input = Input {
                variant,
                temperament: (variant % 3) as u8,
                ..scene(context)
            };
            for i in 0..2 {
                let thought = think(Input {
                    stage: [1, 4][i],
                    ..input
                });
                short[i] += usize::from(thought.text().split(' ').count() <= 3);
                let thought = think(Input {
                    bond: [0, 6][i],
                    ..input
                });
                warm[i] += usize::from(corpus::EVENTS.iter().any(|&(topic, tone, _, pattern)| {
                    topic == context
                        && tone == corpus::Tone::Warm
                        && matches(pattern, thought.text())
                }));
            }
        }
    }
    assert!(short[0] > short[1] + 6 * scenes.len(), "{short:?}");
    assert!(warm[1] > warm[0] + 6 * scenes.len(), "{warm:?}");
}

#[test]
fn replay_is_repeatable_at_numeric_limits() {
    let input = Input {
        context: Context::Sleep,
        temperament: u8::MAX,
        stage: u8::MAX,
        bond: u16::MAX,
        variant: u32::MAX,
        recall: true,
    };
    assert_eq!(
        think(input),
        think(Input {
            temperament: 2,
            stage: 4,
            ..input
        })
    );
}
