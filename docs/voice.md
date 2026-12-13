# Voice and rhythm

The [dialogue model](mind.md) runs on the watch. Each species has its
own recording of every possible sentence. The watch looks up the exact
text, changes the playback rate with age and temperament, and moves the
mouth with the sound level. With SOUND off, captions and animation still
work. Missing recordings fall back to captions.

## Why render sentences ahead of time?

The [tiny-voca ESP32-S3 port](https://github.com/ngxson/tiny-voca-esp32s3)
reports about a second to start a short line on its target board. A
Familiar reaction needs to begin with the gesture. The grammar is finite,
so the host can synthesize complete lines with natural pauses. The watch
reads only the chosen take from flash. It cannot speak arbitrary input.

The [voice bank](../assets/voices.bin) holds 289 lines in two voices.
Its 5,748,810 bytes include the sorted text index. Each record has 38 bytes
of zero-padded ASCII and two pairs of little-endian 32-bit offsets and
lengths, first F2, then M2. The header is `VOX1` and a little-endian 32-bit
record count. Audio uses signed square-root companding at 8 kHz. The
[decoder](../crates/familiar-app/src/voice.rs) interpolates between samples
without allocating a decoded sentence. The [DMA service](driver-notes.md#audio-and-haptics)
uses internal RAM for both speech and short rhythm checks.

The baker checks the bank before replacing the file. The app build repeats
the checks for sorted, unique sentences and contiguous recordings with
1,200 through 39,999 samples per take. Playback checks the selected byte
range and leaves the caption visible if lookup fails.

## Listen and inspect

```sh
cargo +1.96.0 run --release --locked -p familiar-app --example talk -- motion
```

Open `target/preview/talk.apng` and play `cuddle.wav` and `remember.wav`
in the same directory. The WAV files contain the samples that feed the
watch before the amplifier ramps. For the physical check, see the
[voice replay](development.md#watch-checks).

## Regenerate the bank

Normal builds, tests and previews use the checked-in bank. Rebuild only
after changing the sentence set, voice model or encoding. The
[Rust baker](../crates/familiar-mind/examples/bake_voice.rs) calls the
upstream C and C++ command-line tools. Run from the repository root with
Git, curl, Make, a C11 compiler and a C++17 compiler.

```sh
voice=target/tiny-voca
git clone https://github.com/ngxson/tiny-voca-esp32s3 "$voice"
git -C "$voice" checkout 272c24d6842925e659009912ba405b3bc7fb0fa2
mkdir -p "$voice/out"
base=https://huggingface.co/ngxson/tiny-voca-esp32s3/resolve/40b9e14bbd88497addf431e078231e96500e81e7
curl -fsSL "$base/tvoca.bin" -o "$voice/out/tvoca.bin"
curl -fsSL "$base/phonemizer.bin" -o "$voice/out/phonemizer.bin"
shasum -a 256 "$voice/out/tvoca.bin" "$voice/out/phonemizer.bin"
```

Check the hashes before running inference.

| File | SHA-256 |
| --- | --- |
| tvoca.bin | `c09db3a800cfc1c1a966908f131dc2c0dd908fe418d341bc6986cb2d9518d769` |
| phonemizer.bin | `4a7b6da12506e902295e7509a1962d97cf3163ab17b46c46dea031524d680573` |

```sh
make -C "$voice/engine/host"
c++ -std=c++17 -O2 -I"$voice/third_party/dizione" "$voice/tools/dizione_cli.cpp" "$voice"/third_party/dizione/*.cpp -o "$voice/out/dizione_cli"
cargo +1.96.0 run --locked --release -p familiar-mind --example bake_voice -- "$voice" assets/voices.bin
cargo +1.96.0 test --locked -p familiar-app --lib voice::
```

The host tools use floating point. Different builds can change individual
samples. Check coverage of every line, audition both species and inspect
the reported app size before flashing. The bank distributes synthesized
audio only. The [model card and licenses](https://huggingface.co/ngxson/tiny-voca-esp32s3/tree/40b9e14bbd88497addf431e078231e96500e81e7)
cover the upstream model and pronunciation data.

## Clap recognition

[TEACH and REPEAT](ux.md#talk) compare **timing**. Each tap allows one
960 ms window. The [detector](../crates/familiar-app/src/tricks/pattern.rs)
discards the first 20 ms, compares peak-to-peak levels against background
noise and rejects sustained sound. It accepts two to four distinct claps.
Only the gaps in 10 ms units can reach flash. A match needs the same clap
count with each gap within 50 ms or 20%, whichever is greater. The pet
echoes the pattern twice. No voice recognition or speaker identity is
involved.
