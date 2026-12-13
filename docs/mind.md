# How a pet chooses its words

The [app](../crates/familiar-app/src/mind.rs) supplies a confirmed event or
a [memory](memory-storage.md). The watch [generates a short line](../crates/familiar-mind/src/lib.rs)
one word at a time, then chooses a gesture. A firefly can prompt
“A STAR WITH WINGS!” or “CAN MY NOSE GLOW TOO?” Only a remembered firefly
can prompt “I REMEMBER OUR FIREFLY.”

The model speaks within a fixed grammar. It has no free-form chat,
microphone input or network dependency. The app owns memory, timing and
[voice playback](voice.md). Model weights stay fixed as the pet grows.

## Change the dialogue

1. Edit [the corpus](../crates/familiar-mind/examples/train/corpus.rs).
   Use `EVENTS` for immediate reactions and `MEMORIES` for real callbacks.
   Tag each line with a temperament and preferred gesture. A slot like
   `TAIL|NOSE` permits either word.
2. Keep every reading to 2–6 words on two 18-character rows. Use uppercase
   letters, apostrophes and a final `.`, `!` or `?`. Within one scene a
   complete line cannot also start a longer line. Keep `WORDS` sorted in
   [lib.rs](../crates/familiar-mind/src/lib.rs).
3. Regenerate and test from the repository root.

```sh
cargo +1.96.0 run --locked --release -p familiar-mind --example train -- --write
cargo +1.96.0 run --locked --release -p familiar-mind --example train -- --check
cargo +1.96.0 test --locked -p familiar-mind
```

4. [Bake the voices](voice.md) if the set of sentences changed.
   Check in the corpus, model and matching audio together.

## Training and inference

The [trainer](../crates/familiar-mind/examples/train/main.rs) builds a
prefix tree per event and recall state. It learns from the base wording
and each single substitution. At inference, choices can combine across
slots. For example, `MAY|CAN I WEAR THIS|THAT BLOOM?` permits
“CAN I WEAR THAT BLOOM?” even though training omits that combination.

[Training targets](../crates/familiar-mind/examples/train/data.rs)
favor the pet's temperament, short lines before the teen stage and warmer
language at six bond. Seeded stochastic gradient descent fits these
probabilities over 80 passes. The trainer rounds the weights to signed
bytes at 32 units per 1.0. `--check` compares the regenerated model byte
for byte and checks mean total variation from those targets before and
after quantization. This measures fit to authored preferences.

The [network](../crates/familiar-mind/src/network.rs) sums seven
embeddings for event, temperament, growth, bond, recall, first word and
last word. It clips 24 hidden activations, scores only legal continuations
and samples with an integer softmax approximation. Single continuations
skip inference. The same input and variant reproduce the same result.

The model stores 9,288 weights and 4,144 bytes of grammar in flash.
Inference needs no heap. [Host tests](../crates/familiar-mind/tests/dialogue.rs)
walk every legal path for text fit and sample each scene for variety,
grounding, personality and gesture choices.
