# Contributing to Familiar

Start with the [host preview](README.md#try-it-on-your-computer).
You can add a [pet](#change-the-3d-pet), [visitor](#add-a-woodland-friend) or [game](#add-a-game) without a watch.
Use [development.md](docs/development.md) for checks and hardware setup.

## Follow a tap through the code

1. [`Session::update`](crates/familiar-app/src/lib.rs) advances time in
   milliseconds since boot. Pass button levels and one optional contact
   in **233×233** coordinates. Pass `None` on release.
2. [`Controls::update`](crates/familiar-app/src/input.rs) turns a home
   gesture into one command. A swipe awards play on release. Tapping the
   ball starts Starcatch and defers the reward.
3. [`Pet::apply`](crates/familiar-core/src/lib.rs) changes needs and bond.
   Menus, poses and unfinished rounds live only in the session.
4. [`Screen::render`](crates/familiar-app/src/scene.rs) returns changed
   windows in **466×466** panel coordinates. The [watch loop](crates/familiar-firmware/src/main.rs)
   sends them to the display. The [preview](crates/familiar-app/examples/preview.rs)
   samples the same image for PNG files.
5. After display transfers, [`Journal::update`](crates/familiar-app/src/save.rs)
   decides when to write a checkpoint.

See [drivers](crates/familiar-drivers/src) for register access, [render](crates/familiar-render/src)
for rasterization and [assets](crates/familiar-assets/src) for the mesh codec.
The [display policy](crates/familiar-power/src/display.rs) and
[mutual visit verification](crates/familiar-social/src/verification.rs) run in the watch
loop and host tests.

## Add a watch interaction

Start with [Nest](crates/familiar-app/src/nest.rs). Give the session an
explicit request and a way to consume the result once. Draw its state in
[the watch menu](crates/familiar-app/src/nest/view.rs). Model cancellation,
power reserve and missing data in [tests](crates/familiar-app/src/nest/tests.rs).
Feed synthetic readings through the [Nest preview](crates/familiar-app/examples/nest.rs)
before connecting hardware in the [watch loop](crates/familiar-firmware/src/main.rs).
Keep rail control and DMA ownership on the firmware side.

| To extend | Start with | Replay |
| --- | --- | --- |
| Dialogue and gestures | [Edit and train](docs/mind.md), then [bake the voices](docs/voice.md) | `talk -- motion` |
| Memories and rhythms | [Event IDs](crates/familiar-app/src/mind/memory.rs) and [clap detector](crates/familiar-app/src/tricks/pattern.rs) | `talk` |
| Motion games | [Activity rules](crates/familiar-app/src/companionship.rs) and [sample filters](crates/familiar-app/src/companionship/motion.rs) | `together` |
| Timed invitations | [Calendar](crates/familiar-app/src/calendar.rs) | `calendar` |
| Idle watch face | [Visible state and layout](crates/familiar-app/src/ambient.rs) | `ambient` |
| Wireless activities | [Menu requests](crates/familiar-app/src/nest/links.rs) and [transport lifetimes](crates/familiar-firmware/src/nearby.rs) | `wireless` |

Use the [preview command](docs/development.md#host-checks-and-preview)
with the replay name. Keep gift and phone rules in
[familiar-social](crates/familiar-social/src). Test cancellation, retries
and expiration before changing the watch driver.

## Add a woodland friend

For a first experiment, append this entry to
[`FRIENDS`](crates/familiar-app/src/friends/catalog.rs). It reuses Poppy’s
wings and adds a lock that opens at twelve bond.

```rust
Friend {
    name: "LUMI",
    species: "MOTH",
    milestone: Milestone::Bond(12),
    hint: "REACH 12 BOND",
    poses: &BUTTERFLY,
    beat_ms: 82,
    flower: (47, 136, MINT),
},
```

```sh
cargo +1.96.0 test --locked -p familiar-app
cargo +1.96.0 run --locked --release -p familiar-app --example friends -- album
```

Open the last `friend-*.png` printed by the command. You can preview a
locked card. For original art, copy a three-pose sprite in
[`critters.rs`](crates/familiar-app/src/critters.rs), change its
[paint layers](docs/assets.md#woodland-friends) and reference it in the entry.

- Keep Honey first. The strip fits eight cards. The flower uses the
  161×161 home viewport. Tests check spacing, glyphs and poses.
- Use a milestone that stays true once earned. Existing saves determine
  eligibility on load. Test just below and at the threshold in
  [friends/tests.rs](crates/familiar-app/src/friends/tests.rs).
- Update the [unlock table](docs/ux.md#woodland-friends) when shipping a card.

## Change the 3D pet

To recolor a pet, change `COAT` in [fox.rs](tools/asset-bake/src/fox.rs)
or `LILAC` in [kitten.rs](tools/asset-bake/src/kitten.rs). The new art
applies to every save using that species.

### Add a playable species

The next free ID is 2. To try it on the host, copy the fox as `Dusk`.

1. Append `Dusk = 2` to [`Species`](crates/familiar-core/src/lib.rs) and
   extend `Species::ALL` to three entries in ID order. Never renumber a pet.
2. In the [checkpoint tests](crates/familiar-core/src/checkpoint.rs), add
   `Species::Dusk => 0x7f - bits,` beside the kitten’s expected tag. The
   codec reserves 64 tags per species. A fourth species needs a new format.
3. Map `Species::Dusk` to `"dusk.fpet"` in [`asset_file`](crates/familiar-rig/src/lib.rs).
   Copy `fox.rs` to `dusk.rs`, change its colors and register `mod dusk;`
   and `Species::Dusk => dusk::build(),` in the [baker](tools/asset-bake/src/main.rs).
4. Add `Species::Dusk => "DUSK",` to the [wardrobe label](crates/familiar-app/src/hud.rs).
   The arrows and renderer follow `Species::ALL`. For a custom gesture,
   use `session.species()` in [`Pose::sample`](crates/familiar-app/src/animation.rs)
   so it works in previews too.
5. Choose an existing voice and playback rate in [voice.rs](crates/familiar-app/src/voice.rs)
   and a chirp in [sound.rs](crates/familiar-firmware/src/feedback/sound.rs).
   A different pitch can share the existing recordings.

```sh
cargo +1.96.0 run --locked -p asset-bake -- --all assets
cargo +1.96.0 test --locked
cargo +1.96.0 run --locked --release -p familiar-app --example pets
```

Inspect `target/preview/pet-2.png`. Commit the source and new asset together.
For original geometry follow the [rig and camera limits](docs/assets.md#geometry-and-animation).
Check [save compatibility](docs/development.md#pet-saves) before testing on a watch.

## Add a game

Follow one row from its rules to the screen. All three use elapsed time
and can replay the same inputs on a host or a watch.

| Game | Rules | Input and rewards | Drawing | Host example |
| --- | --- | --- | --- | --- |
| Find Me | [seek](crates/familiar-app/src/seek.rs) | [friends](crates/familiar-app/src/friends.rs) | [garden](crates/familiar-app/src/garden.rs) | [friends](crates/familiar-app/examples/friends.rs) |
| Fox Trails | [trail](crates/familiar-app/src/trail.rs) | [outing](crates/familiar-app/src/outing.rs) | [outdoors](crates/familiar-app/src/outdoors.rs) | [trails](crates/familiar-app/examples/trails.rs) |
| Starcatch | [starcatch](crates/familiar-app/src/starcatch.rs) | [play](crates/familiar-app/src/play.rs) | [arcade](crates/familiar-app/src/arcade.rs) | [starcatch](crates/familiar-app/examples/starcatch.rs) |

1. Test the rules with fixed seeds, held input and skipped frames.
2. Add a [`Mode`](crates/familiar-app/src/play.rs). Route the entry gesture
   through `Session::handle_input` or `select_label`. Use `Play::open` for
   transitions and `play_input` for in-game controls.
3. Capture the active wish after opening the round. Award care and stars
   once on success. Test quitting, timeouts and a care tick mid-round.
4. Add the renderer to `Screen::draw_game`. Start with `Spans::FULL`.
   Give different backgrounds distinct `Backdrop` values. Before narrowing
   the bounds, compare incremental updates against a complete frame as in
   the [screen tests](crates/familiar-app/src/scene.rs).

## Before submitting

Run the [host checks](docs/development.md#host-checks-and-preview).
Keep device code allocation-free and project tools in Rust. Use
[Conventional Commits](.rust-reference/docs/commits-and-releases.md).
Explain observable changes and what you tested.

Check [storage compatibility](docs/development.md#pet-saves) before extending
progress. Outfit and wish indices each use three bits. The three medals use
two bits each. A ninth outfit or fourth trail needs a storage decision.
