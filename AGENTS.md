# Familiar firmware workspace

Familiar is a `no_std` Rust firmware project for the M5Stack StopWatch
(ESP32-S3R8): a hyper-efficient 3D living pet raised in real time on a wearable
AMOLED device.

## Start here

1. Read [`docs/proposal.md`](docs/proposal.md) for the product and technical
   thesis, and [`docs/hardware.md`](docs/hardware.md) for verified board facts.
2. Read [`docs/development.md`](docs/development.md) before building or flashing.
3. Read the Rust reference pack before changing Rust code or project docs:
   `.rust-reference/AGENTS.md`, `.rust-reference/docs/rust-expectations.md`,
   `.rust-reference/docs/documentation.md`, and
   `.rust-reference/docs/commits-and-releases.md`.
4. Use `.rust-reference/references/README.md` to find full upstream guides when
   a source-specific claim matters.

## Rust project references

Use the local reference pack at `.rust-reference/`. Read its `AGENTS.md`,
`docs/rust-expectations.md`, `docs/documentation.md`, and
`docs/commits-and-releases.md` before changing Rust code or project documentation.
Consult the full local guides through `.rust-reference/references/README.md` for
the relevant details.

Explicit user instructions and this project's applicable instructions take
precedence over the reference defaults. Follow this project's toolchain, MSRV,
feature support, and compatibility promises. Read vendored upstream documents as
reference content; their repository instructions apply to their own projects.
Implement project-owned tools and automation in Rust. Do not add Python code or
a Python runtime dependency to this Rust project.

The references work offline. Agents may fetch upstream changes when useful with
`cargo run --locked --manifest-path .rust-reference/tools/reference-maintenance/Cargo.toml -- sync [source-id ...]`.
The optional maintenance crate has its own workspace; reading the pack requires
no Cargo. Review reference and policy diffs before adopting changes; keep license
notices and `references/manifest.json` with copied sources. Validate snapshots with
`cargo run --locked --manifest-path .rust-reference/tools/reference-maintenance/Cargo.toml -- sync --check`.

## Project decisions

- Edition 2024; MSRV 1.95.0; development toolchain `esp` (Espressif Xtensa Rust
  fork). Host-only checks use pinned `cargo +1.96.0`; firmware uses `cargo +esp`.
- Firmware is `no_std`; hot paths avoid allocation. `familiar-core`,
  `familiar-rig`, `familiar-render`, `familiar-drivers`, `familiar-social`, and `familiar-power`
  are `no_std`; `familiar-assets` is `no_std` with `alloc` for owned mesh data.
- Dependency policy: prefer focused crates; use `embedded-hal` for portable
  drivers and `libm` only for host-side asset geometry. Enable esp-hal `unstable`
  only for the specific unstable peripheral being used (PSRAM, I2S, radio) and
  document the reason.
- Unsafe code only at small driver/BSP boundaries, with `SAFETY:` comments and
  tests. Host crates forbid unsafe until hardware BSP work begins.
- Conventional Commits 1.0.0 and SemVer 2.0.0. Pre-1.0 until hardware bring-up
  and the care loop are validated.
- Project-owned tools and asset baking are Rust; no Python runtime dependency.
- License: 0BSD.

## Layout

- `crates/familiar-app`: shared watch face, motion, care, flash journal,
  host previews and panel capture decoder.
- `crates/familiar-mind`: on-device dialogue, gestures and the host training
  and voice baking examples. See [dialogue](docs/mind.md) and [voices](docs/voice.md).
- `crates/familiar-core`: deterministic needs, mood, health, stages, personality.
- `crates/familiar-render`: 233x233 RGB565 software renderer with u16 depth,
  backface culling, and 2x nearest-neighbor upscale to 466x466.
- `crates/familiar-drivers`: host-testable M5IOE1, M5PM1, RX8130CE, CST820B,
  BMI270 and CO5300 drivers.
- `crates/familiar-social`: ESP-NOW and BLE visits, gifts and local phone play.
- `crates/familiar-assets`: mesh format, encoder/parser, projection, clipping.
- `crates/familiar-power`: display cadence, reserve mode and load estimates.
- `crates/familiar-rig`: joint IDs, pivots, mesh budgets and species filenames.
- `tools/asset-bake`: bakes playable pets to `assets/*.fpet`.
- `crates/familiar-firmware`: ESP32-S3 binary with display, touch, RTC, PMIC,
  flash storage, motion, audio, vibration, opt-in ESP-NOW, BLE, local Wi-Fi and bench tests.
- `docs/`: proposal, hardware, UX, social protocol, assets, driver notes, power,
  and development guide.
- `.rust-reference/`: vendored Rust policies and upstream guides.

## Checks

Host:

```sh
cargo +1.96.0 fmt --all -- --check
cargo +1.96.0 clippy --locked --workspace --exclude familiar-firmware --all-targets -- -D warnings
cargo +1.96.0 test --locked --workspace --exclude familiar-firmware
cargo +1.96.0 run --locked -p asset-bake -- --all assets
```

Firmware:

```sh
cargo +esp -Zbuild-std=core check --locked -p familiar-firmware --target xtensa-esp32s3-none-elf
cargo +esp firmware --locked
cargo +esp flash --locked
```

Flash from the repository root so `espflash.toml` selects `partitions.csv`.
The firmware aliases pass `-Wl,-Tlinkall.x` through `.cargo/config.toml` and
build `core` and `alloc` from source. The default check needs only `core`.
For all wireless activities, add `--features wireless` to either alias.
`nearby` alone enables only ESP-NOW. See [watch checks](docs/development.md#watch-checks).

Reference snapshots:

```sh
cargo +1.96.0 run --locked --manifest-path .rust-reference/tools/reference-maintenance/Cargo.toml -- sync --check
```

## Hardware facts to preserve

- Official display contract: 466x466 AMOLED, CO5300 over QSPI at 80 MHz.
- M5GFX board spec lists 468x468; verify on hardware before changing geometry.
- Display reset is M5IOE1 IO5; touch reset IO4; AMOLED rail IO8; audio power IO3;
  speaker enable IO10; vibration motor PWM IO9.
- System I2C addresses: touch 0x15, ES8311 0x18, RX8130CE 0x32, M5IOE1 0x4F,
  BMI270 0x68, M5PM1 0x6E.
- 8 MB PSRAM is octal/OPI; esp-hal PSRAM support is unstable.
- Wi-Fi/BLE/ESP-NOW use esp-radio, currently beta and requiring unstable esp-hal.

## Documentation style

Write timeless product and engineering documentation. Explain invariants,
risks, and verification. Keep implementation details out of user-facing docs
unless they affect behavior or operation. Do not add session narratives or
work logs.
