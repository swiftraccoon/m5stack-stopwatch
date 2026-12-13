//! Train the pet's tiny, masked next-token model, then bake its grammar and weights.

#![forbid(unsafe_code)]

mod corpus;
mod data;
#[path = "../../src/features.rs"]
mod features;
#[path = "../../src/network.rs"]
mod network;

use std::error::Error;
use std::fs;
use std::path::Path;

use data::{Dataset, Example};
use familiar_mind::{Context, Input, WORDS};
use features::{HIDDEN, INPUTS, MAX_CHOICES, PARAMETERS, SCALE};
use network::Network;

// Approximate exp(x) by repeated squaring. Arithmetic stays reproducible
// across hosts without a dependency on a platform math library.
fn softmax(scores: &mut [f32]) {
    let peak = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    for score in scores.iter_mut() {
        *score = 1.0 + (*score - peak) / 1024.0;
        for _ in 0..10 {
            *score *= *score;
        }
    }
    let total: f32 = scores.iter().sum();
    for score in scores {
        *score /= total;
    }
}

type Row = [f32; HIDDEN];

fn step(weights: &mut [Row], example: &Example, rate: f32) -> f32 {
    let mut sums = [0.0_f32; HIDDEN];
    for i in example.active {
        for (sum, weight) in sums.iter_mut().zip(weights[i]) {
            *sum += weight;
        }
    }
    let hidden = sums.map(|sum| sum.clamp(-1.0, 1.0));
    let mut scores = [0.0; MAX_CHOICES];
    let scores = &mut scores[..example.targets.len()];
    for (score, &(token, _)) in scores.iter_mut().zip(&example.targets) {
        *score = hidden
            .iter()
            .zip(weights[INPUTS + token])
            .map(|(x, y)| x * y)
            .sum();
    }
    softmax(scores);

    // Backpropagate the softmax cross-entropy gradient through hard tanh.
    let mut gradient = [0.0; HIDDEN];
    let mut error = 0.0;
    for (&probability, &(token, target)) in scores.iter().zip(&example.targets) {
        let delta = probability - target;
        error += delta.abs();
        let row = &mut weights[INPUTS + token];
        for i in 0..HIDDEN {
            gradient[i] += delta * row[i];
            row[i] -= rate * delta * hidden[i];
        }
    }
    for feature in example.active {
        for i in 0..HIDDEN {
            if sums[i].abs() < 1.0 {
                weights[feature][i] -= rate * gradient[i];
            }
        }
    }
    error
}

fn train(examples: &mut [Example]) -> Vec<u8> {
    let mut state = 0xF005_BA11_u32;
    let mut random = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state
    };
    let mut weights = vec![[0.0; HIDDEN]; PARAMETERS / HIDDEN];
    for weight in weights.iter_mut().flatten() {
        // Uniform initialization over [-0.1, 0.1].
        *weight = (random() as i32 as f32) / (10.0 * i32::MAX as f32);
    }

    for epoch in 0..80 {
        for i in (1..examples.len()).rev() {
            examples.swap(i, random() as usize % (i + 1));
        }
        let rate = 0.025 * (80 - epoch) as f32 / 80.0;
        for example in examples.iter() {
            step(&mut weights, example, rate);
        }
    }
    let bytes: Vec<_> = weights
        .iter()
        .flatten()
        .map(|w| (w * SCALE as f32).round() as i8 as u8)
        .collect();
    let model = Network(&bytes);
    let (mut error, mut float_error) = (0.0, 0.0);
    for sample in examples.iter() {
        float_error += step(&mut weights, sample, 0.0);
        let mut scores = [0; MAX_CHOICES];
        let scores = &mut scores[..sample.targets.len()];
        let sum = model.distribution(sample.active, scores, |i| sample.targets[i].0);

        error += scores
            .iter()
            .zip(&sample.targets)
            .map(|(p, (_, target))| (*p as f32 / sum as f32 - target).abs())
            .sum::<f32>();
    }
    let scale = 0.5 / examples.len() as f32;
    println!(
        "{} decisions, mean total variation {:.4} float, {:.4} int8",
        examples.len(),
        float_error * scale,
        error * scale
    );
    assert!(error * scale < 0.15 && (error - float_error) * scale < 0.01);
    bytes
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut data = Dataset::new();
    let mut bytes = train(&mut data.examples);
    println!(
        "{} weights, {} bytes of grammar",
        bytes.len(),
        data.grammar.len()
    );
    bytes.extend(data.grammar);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/model.bin");
    match std::env::args().nth(1).as_deref() {
        Some("--write") => fs::write(path, bytes)?,
        Some("--check") if fs::read(path)? == bytes => println!("Model verified"),
        Some("--check") => return Err("stale model".into()),
        _ => return Err("expected --write or --check".into()),
    }
    Ok(())
}
