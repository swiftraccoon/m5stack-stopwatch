# Development

[Host checks and previews](#host-checks-and-preview) · [Firmware](#firmware-build-and-flash) · [Saves](#pet-saves) · [Watch checks](#watch-checks) · [Replays](#measure-animation) · [Panel capture](#capture-display-memory)

## Toolchains

Use Git and rustup. For host work, install Rust 1.96.0 and run commands
from the repository root. The first build needs crates.io and GitHub
access for the pinned Xtensa dependencies, even on the host.

```sh
rustup toolchain install 1.96.0 --component rustfmt,clippy
```

If Cargo reports a missing `esp` toolchain, use the explicit `+1.96.0`
prefix. [rust-toolchain.toml](../rust-toolchain.toml) selects `esp` for the
watch. For a host-only editor, launch it with `RUSTUP_TOOLCHAIN=1.96.0` in
its environment. The workspace defaults to all host packages.

## Host checks and preview

```sh
cargo +1.96.0 fmt --all -- --check
cargo +1.96.0 clippy --locked --workspace --exclude familiar-firmware --all-targets -- -D warnings
cargo +1.96.0 test --locked
cargo +1.96.0 doc --locked --no-deps
```

Tests check every spoken line against [both voices](voice.md). To verify
the [language model](mind.md), run
`cargo +1.96.0 run --locked --release -p familiar-mind --example train -- --check`.

Tests compare every baked pet with its checked-in mesh.
[Rebake](assets.md#bake-and-inspect) after changing the artwork.

Run a preview and open the files in `target/preview/`. Use a
browser for APNG playback. Timing is simulated.

```sh
cargo +1.96.0 run --locked --release -p familiar-app --example preview
```

Replace `preview` at the end of that command to choose a scene.

| Example and arguments | Output |
| --- | --- |
| `preview` | PNG stills from the first tap through sleep and GOODBYE |
| `pets` | A wardrobe portrait per species (`pet-0.png`, `pet-1.png`), plus the kitten’s wave and cuddle |
| `pets -- motion` | The same stills and `pets.apng`, from the fox to a kneading kitten |
| `friends -- album` | One PNG for each visitor, including locked cards |
| `friends -- motion` | `friends.apng`, a perfect Find Me game and Poppy’s arrival |
| `talk -- motion` | A cuddle and a memory in `talk.apng`, menu stills, `cuddle.wav` and `remember.wav` |
| `nest` | Watch settings, a simulated playdate, microphone invitation and night find |
| `ambient` | Dim clock face with and without a valid time |
| `calendar` | Daily routines, seasonal scenes and a pet birthday |
| `calendar -- motion` | `birthday.apng`, the first candle and confetti at 30 fps |
| `together` | Walk, Rock to Sleep and Balance with simulated motion, plus each result |
| `wireless` | Gift selection, visitor, fictional Wi-Fi details and a phone cheer |
| `moonrise -- motion` | Day and night views, plus a firefly swarm in `moonrise.apng` |
| `tilt -- motion` | Simulated accelerometer control and a full Starcatch round in `tilt.apng` |
| `starcatch -- motion` | `starcatch.apng`, a complete round and the first flower |
| `trails -- motion` | `trails.apng`, Grove and a picnic, plus stills of all three trails |
| `motion -- 60` | `motion.apng`, care and a pickup at 60 fps |
| `motion -- trio` | `trio.apng`, all three temperaments side by side |

Omit `-- motion` for stills only. Host previews use no watch or radio.
For a first change, follow the [contributor guide](../CONTRIBUTING.md).

## Firmware build and flash

These commands target a development watch. Use the [production guide](production.md)
for an unsigned candidate with encrypted storage and restricted interactions.

Install the Xtensa fork for ESP32-S3. Only flashing needs `espflash` 4.x.

```sh
cargo +1.96.0 install espup --version 0.19.0 --locked
espup install --targets esp32s3 --toolchain-version 1.100.0.0
cargo +1.96.0 install espflash --version 4.7.0 --locked
```

Use `wireless` for the complete playable image. On Unix, source the
generated export file in each firmware shell. These commands type-check
and link the release image without writing to a device.

```sh
. "$HOME/export-esp.sh"
cargo +esp -Zbuild-std=core,alloc check --locked -p familiar-firmware --target xtensa-esp32s3-none-elf --features wireless
cargo +esp firmware --locked --features wireless
```

The playable image starts its radio only when you select a visit under
**WATCH → NEARBY**. Flash the same compiled image to both development
watches. The [visit check](social-protocol.md#which-watches-can-meet)
compares the ELF fingerprints and displays TEST BUILD.

| Cargo option | Playable radio modes |
| --- | --- |
| `--features wireless` | All three modes below |
| `--features nearby` | [ESP-NOW playdates and gifts](social-protocol.md) |
| `--features bluetooth` | ESP-NOW and [Bluetooth gift swaps](bluetooth.md) |
| `--features lan` | ESP-NOW and [Wi-Fi phone cheers](phone.md) |
| Omit `--features` | Default offline image |

The [Cargo aliases](../.cargo/config.toml) target `xtensa-esp32s3-none-elf`
and compile `core` and `alloc` from source. The workspace pins
`xtensa-lx` and `xtensa-lx-rt` to a revision with the
[reset fix](https://github.com/esp-rs/esp-hal/pull/6497). A split reset
routine can link and still skip `main`. Retest startup when changing the pin.

**Flashing replaces the firmware and installs the partition table.**
Run from the repository root. Check [pet saves](#pet-saves) before flashing
a watch with a different layout.

```sh
cargo +esp flash --locked --features wireless
```

Look for the M5IOE1 identity, touch probe, panel status, first frame and
readback mismatch count in the serial monitor. Press Ctrl+C to close it.
See the [driver notes](driver-notes.md) to interpret the readings.

## Pet saves

Flash from the repository root so `espflash` loads [espflash.toml](../espflash.toml)
and [partitions.csv](../partitions.csv). On a 16 MB StopWatch the table keeps
NVS at `0x9000`, PHY data at `0xf000` and the factory app at `0x10000`. The
`familiar` data partition occupies sixteen 4 KiB sectors at `0xfb0000` immediately
after the app partition. A normal firmware update preserves this region. A
full chip erase destroys it. Check the layout and back up any existing data
before migrating a watch with a different partition table.

The original 8 KiB journal also works. Before expanding it, check that
`0xfb2000..0xfc0000` is erased and unallocated. Never shrink the table
after expanding it. Older builds would silently miss newer records in the
extra sectors.

Look for `New fox` or `Resumed generation`, followed by `Saved generation`.
To test recovery, wait for a save, reset in the monitor with Ctrl+R, then
compare the generation, tick count, elapsed milliseconds, bond, stars,
best score, species, outfit and medals. Normal builds only read the RTC. Growth pauses while powered off.
Each session starts with fresh controls and no pending gestures.

- A 32-byte record carries the pet, partial tick, generation and CRC-32.
  Saves append to fresh slots, program the header last and read back the
  result. On rotation the newest valid record stays in a different sector.
  Each sector holds 128 slots. A full circuit has 2,048 slots. A checkpoint
  uses one slot or two when it includes [pet memories](memory-storage.md).
- The [checkpoint codec](../crates/familiar-core/src/checkpoint.rs) keeps
  fox saves byte-compatible. Version 1 has no play progress. Version 2
  adds stars, best score, wish and outfit. Version 3 adds trail medals.
  Version 4 keeps the same payload for kittens. The final `FAM` header byte
  stores inverted species and medal bits in versions 3 and 4. Foxes with
  medals use `0xC0..=0xFE`. Kittens use `0x80..=0xBF`, even without medals.
- The watch saves at hatch and each care tick. Changes from gestures are
  grouped within five seconds of the last save. A living pet also gets a
  checkpoint after a minute without a save. Writes occur between transfers.
- A mismatched or missing partition, unsupported format or failed boot read
  leaves the watch running in RAM with a NOT SAVED warning. Inspect the
  serial error and the partition before taking recovery action. A failed
  write triggers a rescan and retry after one minute. During that boot the
  journal can skip an incomplete first write to a known blank partition.
  After power loss, a partial first payload without a valid checksum or any
  older record is indistinguishable from unrecognized data. The firmware
  then leaves the contents untouched.
- Builds with `voice-test`, `motion-test`, `star-test`, `trail-test`, `friends-test`,
  `rest-test`, `sleep-test`, `wireless-test`, `watchdog-test`, `clock-sync`, `panel-capture`, `palette-test`
  or `diagnostics` leave the pet partition untouched.

**Back up before upgrading** if you may downgrade. Older builds refuse to
save after encountering a memory record. Fox-only builds also refuse
journals containing a kitten, even after switching back. For the partition
table above, stop the serial monitor and choose a fresh filename.

```sh
espflash read-flash --chip esp32s3 0xfb0000 0x10000 ../familiar-fox.bin
```

## Watch checks

### Recover a stalled watch

An independent RTC watchdog starts after HAL setup. It allows eight seconds
of awake time without progress. A completed display pass or dark input
poll refreshes it. Light sleep pauses the counter. Panics request an immediate
reset. A minute of healthy service clears the fault history.

Three closely spaced failures pause startup before radio, audio and saves.
Press and release blue to retry, even if the prompt has gone dark. A further
failure skips panel setup. A disconnected expander can prevent rail shutdown.

```sh
cargo +esp flash --locked --features watchdog-test
```

This isolated build deliberately stalls, panics on the next boot and
stalls again. Expect fault counts 1, 2 and 3, then `Recovery paused`.
[Restore normal firmware](#firmware-build-and-flash) to finish.
The test repeats if restarted.

### Check speech and wireless play

The `voice-test` replay uses a temporary fox, enables SOUND and plays a
cuddle followed by its memory. It leaves the microphone off.

```sh
cargo +esp flash --locked --features wireless,voice-test
```

Expect two lines with update times, two completed DMA transfers and
amplifier shutdowns, a matching panel readback between lines, and
`Voice test complete`. Compare adjacent presentation timestamps (third
column of `VOICE`) within each line. The pause for readback separates
the runs. Listen for cutoffs and check the mouth movement. A successful
DMA transfer cannot establish speaker volume or intelligibility.
[Restore play and saving](#firmware-build-and-flash) after testing.

The `wireless-test` replay uses a temporary pet. It plays a chirp, pulses
the motor, exercises the gyro and briefly hosts several password-protected
Wi-Fi networks. The script leaves the microphone off. Use `rest-test`
alone to skip every radio probe.

```sh
cargo +esp flash --locked --features wireless-test
```

Let the [script](../crates/familiar-firmware/src/rest_test.rs) run without
input. Check the serial monitor against these milestones.

| Uptime | Expected result |
| --- | --- |
| Startup and wake | `Power reading` reports the source and available [charge indication](driver-notes.md#charge-indication). |
| About 3–6 s | Screen off, wake at 5.2 s, successful `Wake readback`, `Feedback chirp DMA complete` and `Feedback motor off`. |
| 13–18 s | Gyro runs briefly. Look for a nonzero `BMI270 gyro samples` count and final power bytes `[03, 04]`. |
| After 18 s with `wireless-test` | Two `Radio probe true` and `Mutual proof true` pairs, two `BLE receive probe Ok(())` results and five `Phone network ready true` results. |

Each ESP-NOW probe runs two local signers and verifies both receipts
in RAM. No invitation goes on air. The BLE probes scan passively.
Five brief WPA2 access point starts check memory reuse. At 26 seconds
the replay opens WI-FI CHEER through the menu. Look for `Phone screen
hosting true`, a matching readback and `Phone screen closed` around
30 seconds. This last check shows a temporary Wi-Fi QR code on the panel.
It is skipped under `panel-capture` to keep credentials out of recordings.
Compare free heap across repeated releases of each controller. The scheduler stays allocated. A continuing decline
deserves investigation.

Confirm the visible panel, sound and vibration separately. Let the panel
dim and blank, then try a pickup, a quick tap and each key. Check current
with a meter before estimating runtime. Restore the
[playable build](#firmware-build-and-flash) before checking delivery with
[two ESP-NOW watches](social-protocol.md#verification), a
[BLE swap](bluetooth.md#verification) or a [phone](phone.md#verification).

### Check light sleep

`cargo +esp flash --locked --features sleep-test,wireless` runs the
[rest replay](#watch-checks) with a temporary pet. It forces sixteen
40 ms light sleeps while the panel is dark even on USB. USB serial may
stop. Wait at least ten seconds after boot for the wake comparison.
Reset the watch once with Ctrl+R. If the console stays silent, exit
with Ctrl+C, reconnect using `espflash monitor --before usb-reset --chip esp32s3`
and press Ctrl+R.

If reconnecting interrupts the replay, wait for a fresh `Screen off`,
leave it alone for ten seconds and close the monitor. On macOS the
following read-only backup also resets the board. Use a fresh filename.
Start listening immediately so the second boot's report is visible.

```sh
espflash read-flash --chip esp32s3 --port /dev/cu.usbmodem101 0xfb0000 0x10000 ../sleep-backup.bin &&
  stty -f /dev/cu.usbmodem101 115200 raw -echo && cat /dev/cu.usbmodem101
```

Look for `Sleep measurement finished true`, then `Last sleep probe`
with approximately 650,000 µs elapsed and
`wake readback true`. The test stores the result in RTC memory until
the next boot. No flash save is needed. A power cycle can lose it.
Restore the [playable image](#firmware-build-and-flash) after testing.
This check covers timer wake and sampled display memory. Check battery
current, pickup and cable insertion separately during [extended rest](power.md#extended-rest).

### Recover a lost clock

Run this once when Nest shows CLOCK UNSET. Set the host to local time
first. The timestamp lags by the build, flash and boot duration.

```sh
FAMILIAR_LOCAL_CLOCK=$(date +%y%m%d%w%H%M%S) cargo +esp flash --locked --features clock-sync
```

Check for `set and verified` or `retained existing calendar`. Close the
monitor and flash a playable image immediately so a later clock fault
cannot reuse the embedded date. Confirm the time advances across reset.
A valid calendar is preserved. The watch stores local wall time without
time-zone or daylight-saving corrections.

## Measure animation

Each replay starts with a temporary fox. From the repository root, flash one
script, check the serial output, then close the monitor with Ctrl+C.

```sh
cargo +esp flash --locked --features motion-test
```

Replace `motion-test` with any script in the table. When combined, the
first enabled script in table order takes precedence.

| Feature | Log prefix | Successful replay |
| --- | --- | --- |
| `motion-test` | `MOTION` | Two pickups and bond 7 after 15 seconds of care |
| `star-test` | `STAR` | Fox scores 124 and earns 37 stars. `Starcatch kitten selected, outfit 2` precedes round two. |
| `trail-test` | `TRAIL` | 28, 36 and 48 fruit. `Trail favorite berry, bond 6 to 9` and medals `[3, 3, 3]`. |
| `friends-test` | `FIND` | `Find Me complete` with score 3, bond 2 and 12 stars, then `Friends test complete` |

Each timing row gives pose time (ms), transfer start (µs), render time
(µs), combined render and transfer time (µs) and pixels sent. The combined
time excludes sensor work and the wait for scanout.

- Compare consecutive transfer starts within a round against the measured
  panel refresh period. Report full repaints and menu transitions separately.
  The initial full repaint has timestamp zero. A missed sync pulse alone
  cannot tell you whether presentation paused.
- The motion replay feeds scripted acceleration while the sensor runs on
  the shared bus. It forces a fresh BMI270 upload unless capture is enabled.
- For pixel checks, append `,panel-capture` to the feature. Serial readback
  pauses drawing while the game clock runs. Measure pacing in a separate run.

| Script with capture | Frames to inspect |
| --- | --- |
| Motion | Startup, second wave, then the details view |
| Starcatch | Home, round, results, Blossom on the fox, Blossom on the kitten and eight kitten outfit previews in place of round two. |
| Fox Trails | Home, map, run and finish for each course, then picnic and drag |
| Find Me | Startup, album, shuffle, choice, reveal, result and visitor |

**Restore play and saving** with `cargo +esp flash --locked --features wireless` after testing.

## Capture display memory

The normal firmware checks ten logical rows on its first frame. To capture
all 233 rows, build with `panel-capture` and record the serial monitor.

```sh
cargo +esp firmware --locked --features panel-capture
espflash flash --chip esp32s3 --monitor target/xtensa-esp32s3-none-elf/release/familiar | tee target/panel.log
```

After the `CO5300 readback` summary, stop the monitor with Ctrl+C. Decode the
recording and restore the normal build.

```sh
cargo +1.96.0 run --locked -p familiar-app --example capture < target/panel.log
cargo +esp flash --locked --features wireless
```

`target/preview/readback.png` shows the green channel measured in controller
memory, doubled to 466×466. The decoder uses the serial rows alone and rejects
missing or damaged rows. It decodes the first complete frame. To select
another frame, start the input at its log marker.

```sh
sed -n '/Friends readback reveal/,$p' target/panel.log | cargo +1.96.0 run --locked -p familiar-app --example capture
```

| Frame | Marker |
| --- | --- |
| Wave or details | `Motion test complete` or `Inspecting pet details` |
| Starcatch, kitten or outfit | `Starcatch readback round`, `Starcatch readback kitten` or `Starcatch fitting 2` |
| Aurora run | `Trail readback run 2`. Substitute `map` or `finish` for `run`, 0 for Grove or 1 for Shore. |
| Find Me reveal | `Friends readback reveal` |

Compare the result with the host preview. Emitted light, physical
alignment and the other color channels need visual checks.

| Host preview | Watch memory, green shown in grayscale |
| --- | --- |
| <img src="images/familiar.png" width="220" alt="Color preview of the idle fox"> | <img src="images/readback.png" width="220" alt="Fox and care controls from the display memory capture"> |

## Optional bench diagnostics

For artwork checks, run the [RGB565 palette sweep](driver-notes.md#measure-the-palette).
For the motor, speaker and display pattern, build the diagnostics image.

```sh
cargo +esp firmware --locked --features diagnostics
```

Building this image leaves the watch untouched. Running it shows an edge and
color pattern, samples the BMI270, pulses the motor and plays a short 440 Hz
tone before starting the pet. Confirm output on the hardware. DMA completion
only confirms transmission to the codec.

## Dependencies and CI

Asset parsing, geometry generation and lighting run on the host. Mesh
tables live in flash. All firmware builds keep the drawing surface and
DMA buffers in SRAM. Wireless builds use
[80 MHz octal PSRAM](driver-notes.md#rendering-and-timing) for the
retained frame and game scratch space. The default offline build keeps
those buffers in SRAM. Unstable esp-hal interfaces
support quad SPI with DMA, I²S, touch and timer interrupts, RTC light sleep, PSRAM and
[optional radios](driver-notes.md#radio-ownership-and-tests). The first
radio request starts the scheduler and a shared 72 KiB internal heap.

[CI](../.github/workflows/ci.yml) checks formatting, asset reproducibility,
Clippy and API docs. It renders the host examples and tests the workspace
with Rust 1.96.0 and the minimum supported Rust 1.95.0. The firmware job
links the default image and checks that `Reset` references `main`. It also
links the playable and test builds for ESP-NOW alone and all three radios,
each game replay with capture, and the all-feature image.

On pushes and pull requests, CI checks the workspace lockfile against
[RustSec](https://rustsec.org/). Vulnerability advisories fail the job.
Informational warnings remain visible for review. To reproduce the check,
install `cargo-audit` 0.23.0 and run `cargo +1.96.0 audit` at the repository root.
When updating an action, verify its full commit SHA against the upstream
release tag and update the version comment alongside the pin.

Lint each feature combination separately. Selecting every feature at once
can hide code behind conditional compilation.

```sh
for features in wireless nearby lan bluetooth wireless-test wireless,voice-test rest-test,nearby \
    star-test,panel-capture,palette-test trail-test,panel-capture friends-test,panel-capture
do
    cargo +esp clippy -Zbuild-std=core,alloc --locked --release -p familiar-firmware \
        --target xtensa-esp32s3-none-elf --features "$features" -- -D warnings || break
done
cargo +esp clippy -Zbuild-std=core,alloc --locked --release -p familiar-firmware --target xtensa-esp32s3-none-elf --all-features -- -D warnings
```

## Reference pack

Read the policy in [`.rust-reference/AGENTS.md`](../.rust-reference/AGENTS.md)
and its linked guides before editing Rust or documentation. Validate the
vendored snapshots with

```sh
cargo +1.96.0 run --locked --manifest-path .rust-reference/tools/reference-maintenance/Cargo.toml -- sync --check
```
