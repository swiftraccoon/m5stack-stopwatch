# Familiar

Raise a 3D fox or kitten on an M5Stack StopWatch. Pet it, follow its wishes and
unlock woodland visitors. The Rust simulation and renderer run on both
the ESP32-S3 watch and a development machine.

<img src="docs/images/familiar.png" width="230" alt="Miso, Honey and the first flower"> <img src="docs/images/kitten-wave.png" width="230" alt="Miso as a lilac tabby, waving a paw"> <img src="docs/images/grove.png" width="230" alt="Miso leaps over a log to reach the berries">

## Try it on your computer

With Git and rustup installed, run these commands from the repository root.
The first build fetches dependencies from crates.io and GitHub.

```sh
rustup toolchain install 1.96.0 --component rustfmt,clippy
cargo +1.96.0 run --locked -p familiar-app --example preview
cargo +1.96.0 test --locked
```

Open `target/preview/idle.png` and `hop.png`. The preview renders a scripted
session. The tests cover the host workspace, including both checked-in
meshes. Keep the `+1.96.0` prefix because plain Cargo selects the ESP toolchain.

To watch the kitten knead, run the [pets preview](docs/development.md#host-checks-and-preview)
and open `target/preview/pets.apng` in a browser.

```sh
cargo +1.96.0 run --locked --release -p familiar-app --example pets -- motion
```

[Make your first change](CONTRIBUTING.md) · [Preview the games](docs/development.md#host-checks-and-preview) · [Build and flash a watch](docs/development.md#firmware-build-and-flash)

## Play on the watch

| Try this | What happens |
| --- | --- |
| Tap the name, then **PETS** | Pick the fox or kitten with the arrows. Tap the pet to keep the change and all your progress |
| Hold a finger on the kitten | It leans in, closes its eyes and kneads with its paws |
| Pet your companion twice | Poppy the butterfly visits at six bond |
| Tap the bee or **FRIENDS**, then press **B** | Follow a mushroom through three shuffles in Find Me |
| Tap the mountain | Jump for fruit in Fox Trails. Earn a medal to bring a snack to the picnic basket |
| Press **B** at home | Tilt the watch or slide between lanes to catch falling stars |
| Press **A** or hold it for 600 ms | Feed or clean your pet |
| Hold **B** for 600 ms | Put your pet to bed or wake it |
| Tap the stage, then **TALK** | [Recall a moment](docs/ux.md#talk) or turn on **SOUND** to hear your pet |
| Choose **TALK → CLAPS** | Teach a beat, clap it again and watch the pet dance it back |
| Tap the stage, then **WATCH** | Turn on chirps and heartbeat pulses or call fireflies with a puff |
| Choose **ACTIVITIES** | Walk together, rock your pet to sleep, balance a light or turn on the dim clock |
| Choose **NEARBY** on a wireless build | [Meet or swap gifts](docs/social-protocol.md) with another watch or [play Firefly field](docs/phone.md) on a phone |
| Choose **REST NOW** | Return after five minutes for a find. On battery a moon moth can follow your pet |
| Tap a [daily invitation](docs/calendar.md) | Greet the sun, toss leaves, light lanterns or celebrate a birthday |

The watch saves progress to flash. Needs advance every ten minutes of
powered play. Picking up the dimmed watch brightens it and an awake pet
waves. See [all controls, unlocks and save behavior](docs/ux.md).

<img src="docs/images/visitor.png" width="210" alt="A fox and kitten swapping a bloom"> <img src="docs/images/balance.png" width="210" alt="Balancing a light by tilting the watch"> <img src="docs/images/calendar-birthday.png" width="210" alt="A pet celebrating its first full day">

For all four Nearby activities, [flash the wireless build](docs/development.md#firmware-build-and-flash)
with `cargo +esp flash --locked --features wireless`. The radio stays off
until you start an activity.

## Engineering guides

- [Contributor guide and code map](CONTRIBUTING.md) · [Builds, checks and device tests](docs/development.md)
- [Production signing and device protection](docs/production.md)
- [Board and pins](docs/hardware.md) · [Driver notes and panel readback](docs/driver-notes.md)
- [Pet dialogue](docs/mind.md) · [Voices and rhythm](docs/voice.md) · [Saving memories](docs/memory-storage.md)
- [3D mesh, animation and artwork](docs/assets.md) · [Power and quiet visits](docs/power.md)
- [Product goals and research](docs/proposal.md) · [Nearby playdates](docs/social-protocol.md)

Rust 2024 · MSRV 1.95.0 · `no_std` firmware · [0BSD license](LICENSE)
