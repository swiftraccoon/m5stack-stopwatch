//! Compile legal word transitions and derive next-token targets for each prefix.

use std::collections::BTreeMap;

use familiar_mind::{Gesture, Input, WORDS};

use crate::corpus::{self, Line, Tone};
use crate::features::{CONTEXTS, ENDINGS, GESTURES, MAX_CHOICES, START, features, root};

struct Reading {
    words: Vec<usize>,
    ending: u16,
    gesture: Gesture,
    tone: Tone,
    train: bool,
}

fn expand((_, tone, gesture, line): Line) -> Vec<Reading> {
    assert!(line.is_ascii(), "{line}");
    let (sentence, punctuation) = line.split_at(line.len() - 1);
    let ending = ENDINGS
        .iter()
        .position(|&mark| mark == punctuation.as_bytes()[0])
        .expect("ending") as u16;
    let mut variants = vec![(Vec::new(), 0)];
    for group in sentence.split(' ') {
        let previous = std::mem::take(&mut variants);
        for (index, word) in group.split('|').enumerate() {
            let token = WORDS
                .iter()
                .position(|&entry| entry == word)
                .unwrap_or_else(|| panic!("unknown {word}"));
            for (prefix, changes) in &previous {
                let mut words = prefix.clone();
                words.push(token);
                variants.push((words, changes + usize::from(index > 0)));
            }
        }
    }
    variants
        .into_iter()
        .map(|(words, changes)| {
            let text = words
                .iter()
                .map(|&id| WORDS[id])
                .collect::<Vec<_>>()
                .join(" ")
                + punctuation;
            let mut rows = 1;
            let mut length = 0;
            for word in text.split(' ') {
                assert!(word.len() <= 18, "{word} is too wide");
                if length + word.len() > 18 {
                    rows += 1;
                    length = 0;
                }
                length += word.len() + 1;
            }
            assert!((2..=6).contains(&words.len()) && rows <= 2, "{text}");
            Reading {
                words,
                ending,
                gesture,
                tone,
                train: changes <= 1,
            }
        })
        .collect()
}

pub(super) struct Example {
    pub(super) active: [usize; 7],
    pub(super) targets: Vec<(usize, f32)>,
}

fn example(input: Input, depth: usize, readings: &[&Reading]) -> Option<Example> {
    let prefix = &readings[0].words[..depth];
    let first = prefix.first().copied().unwrap_or(START);
    let last = prefix.last().copied().unwrap_or(START);
    let mut counts = BTreeMap::new();
    if readings[0].words.len() == depth {
        if !readings[0].train {
            return None;
        }
        for i in 0..GESTURES {
            let preference = if i == readings[0].gesture as usize {
                20.0
            } else {
                1.0
            };
            counts.insert(WORDS.len() + i, preference);
        }
    } else {
        for reading in readings.iter().filter(|r| r.train) {
            let count = counts.entry(reading.words[depth]).or_insert(0.0);
            // Favor matching temperament, tenderness at Poppy's bond milestone,
            // and short phrases before the teen stage.
            let mut weight = if reading.tone as u8 == input.temperament {
                6.0
            } else {
                1.0
            };
            if input.bond >= 6 && reading.tone == Tone::Warm {
                weight *= 2.5;
            }
            if (input.stage < 3) == (reading.words.len() <= 3) {
                weight *= 2.0;
            }
            *count += weight;
        }
    }
    let total: f32 = counts.values().sum();
    if total == 0.0 || counts.len() == 1 {
        return None;
    }
    Some(Example {
        active: features(input, first, last),
        targets: counts
            .into_iter()
            .map(|(token, count)| (token, count / total))
            .collect(),
    })
}

pub(super) struct Dataset {
    pub(super) grammar: Vec<u8>,
    pub(super) examples: Vec<Example>,
}

impl Dataset {
    pub(super) fn new() -> Self {
        assert!(WORDS.len() <= 120);
        assert!(WORDS.windows(2).all(|pair| pair[0] < pair[1]));
        let mut data = Dataset {
            grammar: vec![0; CONTEXTS * 4],
            examples: vec![],
        };
        for (recall, lines) in [(false, corpus::EVENTS), (true, corpus::MEMORIES)] {
            for topic in 0..CONTEXTS {
                let mut scene = lines
                    .iter()
                    .copied()
                    .filter(|line| line.0 as usize == topic)
                    .peekable();
                let context = scene.peek().expect("missing scene").0;
                let readings: Vec<_> = scene.flat_map(expand).collect();
                let input = Input {
                    context,
                    recall,
                    temperament: 0,
                    bond: 0,
                    stage: 0,
                    variant: 0,
                };
                let start = data.node(input, 0, &readings.iter().collect::<Vec<_>>());
                data.grammar[root(input)..][..2].copy_from_slice(&start.to_le_bytes());
            }
        }
        data
    }

    // A node starts with its branch count. Each edge holds a one-byte
    // word ID and a little-endian offset. Offsets 0..3 encode punctuation
    // at the end of a line, below the root table's first possible child.
    fn node(&mut self, scene: Input, depth: usize, readings: &[&Reading]) -> u16 {
        if readings.iter().any(|r| r.words.len() == depth) {
            assert_eq!(
                readings.len(),
                1,
                "duplicate or ambiguous prefix at {:?}",
                readings[0].words
            );
        }
        for temperament in 0..3 {
            for stage in [1, 4] {
                for bond in [0, 6] {
                    let input = Input {
                        temperament,
                        stage,
                        bond,
                        ..scene
                    };
                    self.examples.extend(example(input, depth, readings));
                }
            }
        }
        if readings[0].words.len() == depth {
            return readings[0].ending;
        }

        let mut children = BTreeMap::<usize, Vec<_>>::new();
        for &reading in readings {
            children
                .entry(reading.words[depth])
                .or_default()
                .push(reading);
        }
        assert!(children.len() <= MAX_CHOICES);
        let mut edges = vec![children.len() as u8];
        for (word, suffixes) in children {
            edges.push(word as u8);
            edges.extend(self.node(scene, depth + 1, &suffixes).to_le_bytes());
        }
        let offset = u16::try_from(self.grammar.len()).expect("grammar too large");
        self.grammar.extend(edges);
        offset
    }
}
