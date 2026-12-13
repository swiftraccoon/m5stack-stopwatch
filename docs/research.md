# Archived research and launch proposal

**Research-backed product and engineering proposal** · 2026-12-07

> This document preserves early design options, market research and estimates.
> For the running firmware see [product goals](proposal.md),
> [watch controls](ux.md) and [development instructions](development.md).
> The watch uses internal SRAM, pauses care when powered off and supports
> on-device frame timing and display memory checks.

## Executive Summary

Tamagotchi proved that a small, always-present creature with real-time needs can
create a durable emotional bond. Bandai shipped 100 million Tamagotchis by
31 July 2025 across 38 models and more than 50 countries, and the series enters
its 30th anniversary year in 2026 during a fourth boom [14], [15]. The original
craze was driven less by graphics than by five product mechanics: an impulse
price, constant presence, real stakes, visible social play, and collectible
variation [16], [17].

Smartphones buried virtual pets inside app grids. A dedicated wearable restores
the ambient relationship. Tamagotchi Smart put a needy pet on the wrist in 2021,
and Tamagotchi Uni added Wi-Fi, a Tamaverse, and direct device-to-device play in
2023 [18], [19], [20], [21]. Familiar is the next step: a true low-poly 3D pet
that lives on the M5Stack StopWatch, reacts to touch and motion, communicates
through haptics and sound, and meets other pets locally or through scheduled
Wi-Fi events.

The engineering thesis is hyper-efficiency. Familiar renders at 233x233 RGB565
in internal SRAM with a u16 depth buffer, then upscales 2x to the 466x466 AMOLED
buffer in PSRAM. The target is 30 fps ambient play and 60 fps interaction, with
dirty-rectangle display updates and adaptive quality. The care loop is a
deterministic, allocation-free state machine: needs, mood, bond, health, staged
growth, sleep/wake, and a unique temperament seed. Local ESP-NOW playdates and
Wi-Fi seasonal events supply the modern social twist. Launch should ride the
30th-anniversary year at $79-$99, with collectible shells, group hatches, and a
maker-friendly developer story.

## Introduction

### Scope

This proposal covers four decisions:

1. **Product concept.** What the pet is, how it lives on the device, and why it
   can recreate Tamagotchi-style attachment.
2. **Hardware fit.** What the StopWatch provides and which constraints shape the
   firmware.
3. **Hyper-efficient 3D architecture.** How to render a convincing 3D pet at
   interactive frame rates within the ESP32-S3's memory, display bandwidth, and
   450 mAh battery.
4. **Craze mechanics and go-to-market.** Pricing, collectibility, social loops,
   content cadence, launch timing, and success metrics.

### Method and assumptions

The evidence base combines official Bandai/Tamagotchi sources, cultural and
historical reporting, M5Stack product and pin-map documentation, the ESP32-S3
datasheet, Rust embedded crate documentation, and market forecasts. Sales and
cultural claims are triangulated across manufacturer releases and independent
press [14], [15], [16], [17]. Hardware claims are cross-checked across the
product page, official docs, M5GFX board metadata, and a hardware-verified
community reference [1], [2], [3], [4].

Assumptions:

- The board is the StopWatch Dev Kit (SKU C152) with 466x466 AMOLED, 8 MB PSRAM,
  16 MB flash, and 450 mAh battery [1], [2].
- [Bench checks](development.md#measure-animation) measure frame timing and
  controller memory on the watch. Current draw and battery life still need
  measurement under realistic workloads.
- Market forecasts are third-party estimates and are used for direction, not as
  precise planning inputs [22], [23].
- The official display contract is 466x466; M5GFX metadata lists 468x468, so
  geometry must be verified at bring-up [1], [2], [3].

## Finding 1 — The Tamagotchi craze was a presence-and-stakes product, not a graphics product

Tamagotchi launched in Japan on 23 November 1996 at ¥1,980 tax-excluded, in six
designs. It was conceived as a watch-shaped device, then released as a keychain
egg so it could be carried and cared for constantly [15], [16], [19]. The
original screen was only 32x16 pixels with three buttons [17]. Yet within eight
months Bandai sold 10 million units worldwide, far beyond the industry's
"one million units is a hit" benchmark [14], [15]. In Japan alone, five million
were sold in less than six months [16]. By September 1997, sales exceeded
70 million across Japan, China, Europe, and the United States [16]. By 2021,
Bandai had sold more than 82 million units [17]; by 31 July 2025, cumulative
shipments passed 100 million [14].

Demand was severe enough to create scarcity theater. On the first U.S. sales day,
1 May 1997, San Francisco's F.A.O. Schwartz sold its entire 3,000-unit stock by
3:00 p.m.; the New York flagship sold its initial 10,000 units within 24 hours
[14], [16]. Bandai received more than 10,000 "cannot buy one" inquiries per day
and ran an unusual apology advertisement [15]. The craze later collapsed into
surplus inventory; Bandai recorded about ¥6 billion in special loss in the
FY1999 period [15]. The toy's cultural afterlife nevertheless persisted through
collectors, group hatches, and online communities such as TamaTalk, which grew
to roughly 96,000 members [16].

The mechanics that made the craze work are identifiable:

- **Impulse price.** The original sold for $15-$17 in the U.S., low enough for
  mass purchase [16].
- **Constant presence.** The keychain form kept the pet visible at school,
  recess, and home; the device was not pausable [16], [17].
- **Real stakes.** Neglect produced illness and death. A well-cared-for pet
  averaged about 12 days of life, and children mourned losses [16], [17].
- **Social visibility.** Play was public: shortages, playground comparisons, and
  group hatches created shared narrative [15], [16].
- **Collectible variation.** Bandai released 38 models across infrared (2004),
  color LCD (2008), touch LCD (2021), and Wi-Fi (2023), and more than 50
  countries now carry the brand [14]. The 2018 "Original Tamagotchi" line alone
  sold 11.52 million units by July 2025, driven by fashion collaborations and
  "Heisei retro" nostalgia [14].

WIRED credits Tamagotchi with popularizing "continual play"—a game that does not
pause when the device is off—and with provoking strong emotional attachment
through responsibility [17]. Smithsonian records that some children held
funerals for dead pets and that the toy "creates a real sense of loss and a
mourning process" [16]. The lesson for Familiar is that fidelity is not the
primary driver. The primary drivers are presence, dependency, consequence, and
shared visibility. A 3D pet is valuable only if it strengthens those mechanics.

## Finding 2 — Why the moment is open again

Three signals make a modern revival plausible.

**The category is still growing.** The virtual pet simulator app market was
valued at USD 431.04 million in 2025 and is projected to reach USD 847.23 million
by 2032, a 10.13% CAGR; the same analysis highlights 3D graphics, social hooks,
and live operations as competitive differentiators [22]. The adjacent AI
companion market is much larger—estimated at USD 36.785 billion in 2025 and
USD 317.956 billion by 2033, a 31% CAGR—showing willingness to form bonds with
digital entities [23]. These are different categories, but both point to demand
for persistent, personalized companions.

**Bandai is actively re-expanding the ritual.** Tamagotchi Smart launched in Japan
in 2021 as a wrist-worn smartwatch with a color touchscreen, pedometer, voice
recognition, wireless connectivity, and roughly 30 hours of battery life; it
sold for ¥7,480 (about $68) and used physical keys for extra content [21].
Tamagotchi Uni launched worldwide on 15 July 2023 at ¥8,250 tax-included in 35
countries, adding Wi-Fi, the Tamaverse, unique personalities, direct "Tsūshin"
device-to-device play, and global events [18], [19], [20]. The Uni can also be
worn with a wristband [20]. In 2025, the fourth boom was fueled by Heisei-retro
and "Heisei girls' toy" trends; Tamagotchi-related sales excluding games grew
about 5x compared with 2019, and 51% of cumulative shipments are overseas [15].
The 30th-anniversary year began on 23 November 2025, with a major exhibition
planned for January-February 2026 [15].

**The hardware finally supports the experience.** The ESP32-S3R8 has a
single-precision FPU, 512 KB internal SRAM, 384 KB ROM, 16 KB RTC SRAM, Wi-Fi,
Bluetooth 5 LE, and 7 µA deep-sleep current [5], [6]. The StopWatch adds 16 MB
flash, 8 MB octal/OPI PSRAM, a 466x466 AMOLED, a CST820B touch controller, a
BMI270 IMU, an RX8130CE RTC, ES8311 audio with microphone and speaker, a
vibration motor, M5PM1 power management, and a 450 mAh battery [1], [2], [4].
The Rust ecosystem now covers the board: esp-hal 1.2.3 is a no_std HAL for
ESP32-S3 with MSRV 1.95.0 [8]; esp-radio supports Wi-Fi, BLE, and ESP-NOW on
ESP32-S3 [9]; co5300 provides a no_std CO5300 driver with QSPI framing [10];
cst820 covers the CST820 touch family [11]; oxstack-drivers provides BMI270 and
ES8311 drivers [12]; es8311 is available separately [13].

The gap is specific. Tamagotchi Smart is wrist-worn but pixel-era in visual
fidelity. Tamagotchi Uni is connected but not a true real-time 3D creature with
haptics and motion play. Smartphone pet apps are buried in notification stacks
and lack embodied feedback. Familiar combines a dedicated wearable, true low-poly
3D, haptics, IMU-driven play, voice-reactive sound, and local social encounters
at a price below $100.

## Finding 3 — Product concept: Familiar

Familiar is a pet, not a widget. It lives on the wrist, lanyard, bag, or pocket;
it has a body, a gaze, weight, and a mood you can feel. The product promise is:
"Raise a creature that lives with you, not an app you check."

### Eight design pillars

1. **Embodied 3D presence.** A low-poly creature with a round body, large eyes,
   squash-and-stretch animation, and a toon-shaded outline. Idle behavior includes
   breathing, blinking, looking toward touch, hopping, and investigating motion.
   The pet occupies the round screen as a physical inhabitant, not a flat sprite.
2. **Real-time care.** Four meters—fullness, energy, hygiene, joy—plus health,
   mood, bond, and staged growth from egg to adult. Needs decay in real time;
   neglect causes illness and death; care restores health and bond. The pet
   persists across sleep and power cycles.
3. **Touch and haptics as language.** Tap, stroke, long press, and petting
   gestures trigger responses. The vibration motor encodes mood: a slow heartbeat
   for bond, a soft purr for petting, a double pulse for hunger, a sharp pulse for
   alert. Haptics make the pet feel alive even when the screen is dim.
4. **Motion play.** The BMI270 detects pick-up, tilt, shake, and walking.
   Picking up the device makes the pet dizzy or curious; shaking triggers play;
   step count becomes exploration. IMU interrupts wake the pet from sleep.
5. **Voice-reactive sound.** The MEMS microphone and ES8311 detect voice presence,
   claps, and loud sounds; the pet answers with chirps, purrs, and short
   synthesized calls through the AW8737A speaker. Speech recognition is optional,
   not required for the core loop.
6. **Local-first social play.** ESP-NOW lets two devices meet without a router:
   pets sniff, play, exchange gifts, and form temporary bonds. Wi-Fi enables
   asynchronous "Pet Plaza" visits, seasonal events, cloud backup, and content
   downloads. BLE can pair with an optional phone app for settings and backup.
7. **Unique identity.** A deterministic DNA seed sets temperament (Shy,
   Affectionate, Playful), coat pattern, favorite food, favorite toy, and growth
   branches. Two pets raised differently diverge visibly; rare evolutions emerge
   from social playdates and seasonal events.
8. **Hyper-efficient living.** The pet runs at 30 fps ambient and 60 fps
   interaction, sleeps at night, dims the display when idle, and degrades render
   resolution and frame rate under low battery. The target is at least 12 hours
   of mixed use on the 450 mAh battery.

```mermaid
flowchart LR
  Touch[Touch CST820B] --> Care[Care loop]
  IMU[IMU BMI270] --> Care
  Mic[MEMS mic] --> Care
  Keys[KEY A/B] --> Care
  RTC[RX8130CE] --> Rhythm[Day/night rhythm]
  Rhythm --> Core[Pet core]
  Care --> Core
  Core --> Render[3D renderer]
  Render --> Display[466x466 AMOLED]
  Core --> Haptics[Vibration motor]
  Core --> Audio[ES8311 + speaker]
  Radio[Wi-Fi / BLE / ESP-NOW] --> Social[Pet Plaza / playdates]
  Social --> Core
```

### Anti-features

Familiar deliberately avoids ads, pay-to-win mechanics, a mandatory phone app,
and camera-based surveillance. The pet should feel like a companion, not a
service. Notifications arrive through the device's own haptics and chirps, not
through a phone notification stack.

## Finding 4 — Hardware platform and constraints

The StopWatch is unusually rich for a 52 x 52 x 15.5 mm, 39 g wearable: a round
466x466 AMOLED, touch, IMU, RTC, audio input/output, haptics, Wi-Fi/BLE, and a
PMIC with a 450 mAh battery [1], [2].

| Subsystem | Hardware | Firmware consequence |
| --- | --- | --- |
| Compute | ESP32-S3R8, dual-core LX7, 240 MHz, FPU | f32 math for 3D; dual-core split between render and radio is possible |
| Memory | 16 MB flash, 8 MB OPI PSRAM, 512 KB SRAM, 16 KB RTC SRAM | Render target in SRAM; display buffer and assets in PSRAM/flash |
| Display | 466x466 AMOLED, CO5300, QSPI | Full RGB565 frame is 434,312 bytes; QSPI throughput is the hard limit |
| Touch | CST820B at 0x15 | Shared system I2C; auto-sleep unless disabled [11] |
| Motion | BMI270 at 0x68 | Needs firmware/config load; interrupt wake via PMIC [4], [12] |
| Time | RX8130CE at 0x32 | Custom I2C driver; alarms for sleep/wake [27] |
| Audio | ES8311 at 0x18, MEMS mic, AW8737A | I2S plus codec control; amp enable via M5IOE1 IO10 [4], [13] |
| Haptics | Vibration motor on M5IOE1 IO9 PWM | Custom M5IOE1 driver; patterns encode mood [4], [29] |
| Power | M5PM1 at 0x6E, 450 mAh | Rails, charge status, wake timers, IMU/RTC wake [2], [4], [28] |
| Radio | Wi-Fi + Bluetooth 5 LE | esp-radio 1.0.0-beta.1; unstable esp-hal feature [9] |

### Display and memory constraints

A full 466x466 RGB565 frame is 434,312 bytes. Internal SRAM is 512 KB, so a
full-resolution frame plus a depth buffer does not fit comfortably alongside
stack and hot code. Familiar therefore renders at 233x233:

- RGB565 render target: 233 x 233 x 2 = 108,578 bytes.
- u16 depth buffer: 233 x 233 x 2 = 108,578 bytes.
- Total render state: 217,156 bytes, about 42% of internal SRAM.

The 466x466 display buffer lives in PSRAM: 434,312 bytes. The renderer upscales
2x by nearest-neighbor replication, producing the final frame. PSRAM also holds
asset caches, audio buffers, and the display buffer. The 8 MB OPI PSRAM is
plenty for double buffering if DMA overlap is needed [3], [4].

### Pin and reset control

Display reset is M5IOE1 IO5, touch reset IO4, AMOLED rail IO8, audio power IO3,
speaker enable IO10, and vibration motor PWM IO9 [2], [4]. The display uses
GPIO 39 (CS), 40 (SCK), 41/42/46/45 (QSPI data 0-3), and 38 (TE). Touch uses
GPIO 47/48 for I2C and 13 for interrupt. Audio uses GPIO 18 (MCLK), 17 (BCLK),
15 (LRCK), 16 (ASDOUT), and 21 (DSDIN). Keys are GPIO 2 (A) and 1 (B) [2], [4].

The system I2C bus carries touch (0x15), ES8311 (0x18), RX8130CE (0x32), M5IOE1
(0x4F), BMI270 (0x68), and M5PM1 (0x6E) [4]. The M5PM1 exposes RTC/IMU wake
(PMG0), an ESP32 interrupt (PMG1/G12), charge status (PMG2), charge-current
select (PMG3), and external-power wake (PMG4) [2], [4].

### Driver plan

- CO5300: `co5300` 0.2.0, using its QSPI framing adapted to esp-hal SPI
  half-duplex [10].
- CST820B: `cst820` 0.3.0; disable auto-sleep after reset if polling [11].
- BMI270: `oxstack-drivers` 0.2.1 BMI270 driver, or `bmi270` 0.1.1 [12].
- ES8311: `oxstack-drivers` 0.2.1 ES8311 or `es8311` 0.1.1 [12], [13].
- RX8130CE, M5PM1, M5IOE1: small custom I2C drivers from their register maps
  [27], [28], [29].
- Radio: `esp-radio` 1.0.0-beta.1 with Wi-Fi, BLE, ESP-NOW, and esp-hal's
  `unstable` feature [9].
- Build profile: the esp-generate template uses edition 2024, Rust 1.95, and a
  size-oriented release profile (`opt-level = "s"`, fat LTO), a sensible starting
  point for firmware code size and speed [24].

### Known hardware discrepancies

The official product page and docs say 466x466, while M5GFX's board metadata says
468x468 [1], [2], [3]. The PORT.A SDA/SCL assignment is ambiguous between
Arduino and M5Unified tables [4]. Some v1.0 batches mislabel the rear BAT pin,
which is actually 5 V IN; never connect a battery there [2], [4]. The CO5300
needs vendor panel commands for power, gamma, and timing, so the M5GFX panel
sequence must be ported or captured before trusting the default sequence [10].

## Finding 5 — Hyper-efficient 3D architecture

### Render pipeline

Familiar uses a true low-poly mesh, not a pre-rendered 2D sprite. The pipeline is:

1. **Skeletal animation.** A 12-bone rig drives idle, walk, sleep, react, and
   play clips. Bone transforms are applied on the CPU with f32 math; the ESP32-S3
   FPU makes this practical [5], [6].
2. **Model transform.** A 3x3 rotation plus translation places the pet in the
   scene. The renderer accepts a `Transform` and applies it per vertex.
3. **Camera projection.** Perspective projection to 233x233 screen space with a
   near plane; behind-camera vertices are rejected.
4. **Backface culling.** Face normals are computed from transformed vertices;
   faces pointing away from the camera are skipped.
5. **Z-buffered rasterization.** Screen-space edge functions fill triangles;
   barycentric interpolation supplies depth; a u16 depth buffer rejects hidden
   pixels. Flat vertex colors and a simple directional/ambient lighting model
   give a toon look without texture sampling.
6. **2x nearest-neighbor upscale.** Each 233x233 pixel becomes a 2x2 block in the
   466x466 display buffer. The chunky pixel edge is a deliberate stylization.
7. **Dirty-rectangle display update.** Only changed regions are sent to the
   CO5300; window alignment must be even [10]. Static background and UI chrome
   are cached and skipped.

### Performance budget (engineering estimate, to be benchmarked)

| Budget item | Estimate | Notes |
| --- | --- | --- |
| Render target fill | 54,289 pixels/frame | 233x233 RGB565 |
| Upscale writes | 217,156 pixels/frame | 466x466 nearest-neighbor |
| CPU pixel writes | 271,445 pixels/frame | render + upscale |
| CPU write bytes at 30 fps | ~16.3 MB/s | 542,890 bytes/frame |
| Display bytes at 30 fps | ~13.0 MB/s | 434,312 bytes/frame |
| Display bytes at 60 fps | ~26.1 MB/s | 434,312 bytes/frame |
| QSPI theoretical peak | ~40 MB/s | 80 MHz quad SPI [3] |
| Frame budget at 30 fps | 33.3 ms | raster <8 ms, upscale <4 ms, DMA overlapped |
| Frame budget at 60 fps | 16.7 ms | tight for full-frame DMA; dirty rects required |

The estimates assume roughly 600-1200 triangles, flat shading, and no texture
sampling. At 240 MHz, 54,289 pixels at about 10 cycles each is roughly 2.3 ms of
fill; triangle setup and upscale add a few milliseconds. The QSPI link is the
largest single cost: a full frame takes about 10.8 ms at the theoretical 40 MB/s
peak. At 30 fps, full-frame DMA uses about a third of the link. At 60 fps, it
uses about two-thirds, so dirty rectangles and partial windows are necessary for
comfortable interaction frames.

### Memory and asset plan

- **Internal SRAM:** render target, depth buffer, hot renderer code, stack.
- **PSRAM:** 466x466 display buffer, asset cache, audio buffers, optional second
  display buffer for DMA overlap.
- **Flash (16 MB):** the [firmware layout](../partitions.csv) uses a factory
  app, NVS, PHY data and two dedicated 4 KiB sectors for the pet. An OTA
  design could use two 4 MB app slots and about 6 MB for assets. Any new
  layout must preserve or migrate existing saves.
- **Mesh budget:** 600-1200 triangles, 12 bones, four clips. Raw mesh and
  animation data should stay under 100 KB.
- **Sprite impostor fallback:** for low battery, pre-bake 12 angles x 4 moods x
  6 phases at 64x64 RGB565; this is about 2.4 MB and lets the pet keep moving
  with simple blits instead of rasterization.

### Adaptive quality

Quality scales with state:

- **Ambient/idle:** 10-30 fps, 233x233 render, dimmed display, no audio.
- **Interaction:** 60 fps, 233x233 render, haptics and audio enabled, dirty rects.
- **Low battery:** 160x160 render at 10-15 fps, sprite impostor fallback, display
  brightness reduced.
- **Sleep:** display off or dim, CPU at low clock, RTC/IMU wake armed, pet state
  persisted in RTC SRAM or flash.

### Why CPU upscale, not a hardware accelerator

The ESP32-S3 datasheet lists GDMA, LCD, and camera interfaces but no PPA/DMA2D
image accelerator [5]. The PPA/DMA2D accelerators documented by Espressif belong
to other SoCs. Familiar therefore performs the 2x nearest-neighbor upscale on the
CPU. The operation is simple, bandwidth-bound, and predictable; dirty rectangles
and adaptive resolution keep it within budget. If later measurements show the
upscale is the bottleneck, the fallback is to render at 466x466 only for hero
frames and use sprite impostors for ambient frames.

### Power budget

The battery is 450 mAh. At a nominal 3.7 V, that is about 1.665 Wh. A 140 mW
average load yields about 11.9 hours; 120 mW yields about 13.9 hours; 100 mW
yields about 16.7 hours. The ESP32-S3 datasheet reports 7 µA deep sleep and
Wi-Fi transmit peaks around 283-340 mA, with BLE peaks around 116-335 mA [5].
The design target is an average at or below 140 mW in mixed use, with Wi-Fi
bursts scheduled during charging or idle windows, display brightness capped, and
the pet asleep at night. This target must be validated with current measurements
on the actual board; the 450 mAh battery and AMOLED panel make 12 hours plausible
but not guaranteed.

## Finding 6 — The living care loop

### Tick model

The simulation uses 10-minute ticks. Needs decay each tick; sleep halves decay
and restores energy. Health falls when any meter drops below 10 and rises when
all meters are at least 50. Mood is recomputed after every tick and care action.
A versioned checkpoint holds the pet and elapsed time toward the next tick.
An incubating egg would hatch at tick 12. The watch hatches a baby at the
start of a new life. A surviving fox becomes a child at tick 24, a teen at
tick 48 and an adult at tick 192. Time spent powered off is excluded.

### Needs and mood

The four meters are fullness, energy, hygiene, and joy. Moods are Happy, Content,
Hungry, Sleepy, Dirty, Sick, and Sad. The mood order is deliberate: death and
sleep dominate, then health, then unmet meters, then happiness. This keeps the
display and haptics unambiguous. Bond is a separate counter that rises through
feeding, cleaning, play, and petting; it is the long-term relationship score.

### Interactions

- **Touch:** tap to greet, stroke to pet, long press to open care actions.
- **Buttons:** KEY A feeds or cleans; KEY B plays or rests. The power button is
  PMIC-managed.
- **Motion:** pick-up, tilt, shake, and step count drive curiosity, play, and
  exploration. IMU interrupt wakes the pet.
- **Voice:** clap or speak to call the pet; the microphone detects sound level
  and the pet answers with chirps.
- **Haptics:** heartbeat, purr, hunger pulse, alert pulse, happy double pulse.
- **Audio:** synthesized chirps and purrs through ES8311 and the speaker.

### Daily rhythm

The RX8130CE supplies real time. The pet sleeps at night (for example 22:00-07:00),
wakes on RTC alarm or IMU motion, greets the owner in the morning, and winds down
in the evening. The PMIC arms wake sources and manages rails. This rhythm makes
the pet feel like a living inhabitant rather than a screen that is always on.

### Growth, personality, and lineage

A seed determines temperament and preferences. Shy pets hide during playdates;
Affectionate pets seek petting; Playful pets initiate games. Growth branches
change coat patterns, favorite foods, and toy preferences. Rare evolutions come
from social playdates and seasonal events. Death is possible but not punitive:
the pet can recover from illness, and a lineage record preserves the bond and
seed for a next generation. This preserves Tamagotchi's stakes without turning
care into a guilt-driven notification service.

### Care fairness

Needs should decay slowly enough for school, work and sleep. Resting
restores energy. The watch saves progress and pauses growth while off.

## Finding 7 — Social play and live operations

Tamagotchi Uni proved that connected pets create global ritual: Wi-Fi, Tamaverse,
unique personalities, direct "Tsūshin" play, item exchange, partner evolution,
and world-simultaneous events [18], [19], [20]. Familiar extends this with
local-first social play.

### Local playdates

ESP-NOW lets two StopWatch devices meet without a router. A "playdate mode"
broadcasts a pet signature, exchanges temperament and mood, and runs a short
co-op animation: sniff, chase, groom, gift exchange. The encounter is
asynchronous and low-power; it does not require Wi-Fi credentials. This is the
modern equivalent of the schoolyard Tamagotchi circle, but it works in an office,
maker fair, or commute.

### Wi-Fi Pet Plaza

Wi-Fi is used in scheduled bursts, not continuously. A Pet Plaza service provides
asynchronous visits, seasonal events, gifts, leaderboards, and cloud backup. The
device downloads content and uploads state snapshots. Tamagotchi Uni's Tamaverse
and AWS-backed cloud show the pattern is viable [18], [19]. Familiar should keep
the service optional and local-first: the pet lives fully offline; the cloud adds
events and backup.

### Identity and lineage

Each pet has a DNA seed. The seed produces temperament, coat pattern, favorite
food, and toy. A lineage tree records parent seeds and rare mutations. Players can
share lineage cards and compare pets without exposing personal data. Group
hatches—starting pets at the same time—create shared narrative, as Tamagotchi
collectors already do [16].

### Privacy and safety

The device has a microphone but no camera. Voice presence detection is local;
cloud upload is opt-in. There is no direct user-to-user chat, matching Tamagotchi
Uni's model [19]. Parental controls can cap playdates and cloud access. Data
minimization is a product feature, not an afterthought.

### Live-ops cadence

- Monthly seasonal drop: new coat pattern, toy, or short event.
- Weekly community prompt: group hatch, playdate challenge, or lineage share.
- Annual anniversary event tied to Tamagotchi's 30th year [15].
- Optional paid cosmetic passes; no pay-to-win.
- Developer SDK and open pet format for maker extensions.

## Finding 8 — Go-to-market: how to recreate the craze

### Timing

The Tamagotchi 30th-anniversary year began on 23 November 2025, with a major
exhibition planned for January-February 2026 and touring events afterward [15]. The
fourth boom is active: Tamagotchi-related sales excluding games grew about 5x
versus 2019, and 51% of cumulative shipments are overseas [15]. Launching
Familiar inside this window borrows nostalgia without being a clone.

### Positioning and price

The M5Stack StopWatch Dev Kit costs $45 [1]. Tamagotchi Uni launched at ¥8,250
tax-included, and Tamagotchi Smart at ¥7,480 (about $68) [19], [21]. Familiar
should launch at $79-$99: above the dev kit because it is a finished product,
below the impulse ceiling of a premium toy, and high enough to fund a small
display-bearing wearable. A "Founders Edition" of 1,996 units nods to the 1996
origin and creates scarcity without artificial shortage.

### Craze mechanics to reproduce

1. **Impulse price.** $79-$99 is a giftable, collectible purchase, not a console.
2. **Constant presence.** Wrist, lanyard, bag, or pocket; the pet is visible in
   daily life.
3. **Real stakes.** Needs, illness, death, and lineage; care matters.
4. **Social visibility.** Local playdates, group hatches, lineage cards, and
   office/schoolyard encounters.
5. **Collectible variation.** Shell colorways, magnetic faceplates, charms, and
   seasonal pets. The Original Tamagotchi line sold 11.52 million units through
   design variation and fashion collaboration [14].
6. **Media mix.** Short-form video, maker fairs, M5Stack community, and
   influencer "pet family" content. Tamagotchi Uni used global influencers and a
   World Tama Tour [19].

### Monetization

- Hardware: $79-$99.
- Shells and charms: $15-$25.
- Seasonal content pass: $5-$10.
- Optional cloud backup: $2/month.
- Developer SDK and hackable firmware: free, with a paid "maker kit" shell.

Avoid ads and pay-to-win. The pet's value is emotional, not transactional.

### Launch plan

- **Pilot:** 100-200 units with makers and Tamagotchi collectors; measure D30
  retention and daily care sessions.
- **Founders Edition:** 1,996 numbered units with a launch shell and lineage
  card.
- **Group hatch campaign:** start pets simultaneously across communities;
  compare growth branches.
- **Playdate events:** local ESP-NOW meetups at maker fairs and schools.
- **Seasonal drop:** a winter coat pattern and a short event tied to the 30th
  anniversary.
- **Developer story:** open asset format, Rust firmware, and a documented BLE/Wi-Fi
  protocol.

### Success metrics

| Metric | Target |
| --- | --- |
| Ambient frame rate | 30 fps at 233x233 |
| Interaction frame rate | 60 fps with dirty rects |
| Mixed-use battery life | at least 12 hours |
| Crash-free sessions | at least 99.5% |
| D30 retention (pilot) | at least 40% |
| Daily care sessions | at least 2 per active day |
| Local playdate completion | at least 70% of attempts |
| Shell/accessory attach rate | at least 25% of buyers |

These are pilot targets, not guarantees. They should be measured on the actual
board and with real users.

## Synthesis and insights

The Tamagotchi craze was a product-system achievement: low price, constant
presence, real consequence, social visibility, and collectible variation. Familiar
preserves all five and adds three modern differentiators: true 3D embodiment,
haptic/motion feedback, and local-first social play. The 3D renderer is not the
product; it is the visible body that makes care feel real. Haptics are the
emotional channel that smartphones cannot provide. ESP-NOW playdates are the
schoolyard circle reborn without a router.

The technical thesis is that resolution is the efficiency lever. Rendering at
233x233 and upscaling 2x keeps fill rate and SRAM predictable while still filling
a 466x466 AMOLED. Dirty rectangles and adaptive quality make 30 fps ambient and
60 fps interaction achievable; the QSPI link, not the CPU, is the dominant
bandwidth cost. The 8 MB PSRAM is enough for display buffering and assets, and the
FPU makes f32 vertex math practical.

The economic thesis is a finished wearable at $79-$99 with collectible shells and
optional seasonal content. This is above the dev kit but below a console, and it
matches the price band where Tamagotchi Uni and Smart compete. The pilot should
prove retention before scaling manufacturing.

## Limitations and caveats

- **Performance estimates.** The budgets in this proposal are estimates.
  Use [bench measurements](development.md#measure-animation) for animation
  timing. Battery life needs separate current measurements.
- **Display geometry discrepancy.** Official docs say 466x466; M5GFX metadata
  says 468x468 [1], [2], [3]. Verify the panel before fixing render constants.
- **Panel initialization.** The CO5300 needs vendor panel commands; the M5GFX
  sequence must be ported or captured. The Espressif default sequence is only a
  starting point [10].
- **Rust radio maturity.** esp-radio supports Wi-Fi, BLE, and ESP-NOW on
  ESP32-S3 but is 1.0.0-beta.1 and requires unstable esp-hal [9]. I2S is also
  unstable in esp-hal [7]. Plan fallbacks and test on hardware.
- **Custom drivers.** RX8130CE, M5PM1, and M5IOE1 have no mature Rust crates;
  they require custom drivers from datasheets [27], [28], [29].
- **Battery runtime.** The 450 mAh battery and AMOLED panel make 12 hours
  plausible, but the target is not proven. Wi-Fi transmit peaks and display
  brightness dominate the budget [5].
- **Market forecasts.** The virtual pet app and AI companion market numbers are
  third-party estimates, not hardware toy market data [22], [23].
- **Craze prediction.** Cultural timing is uncertain. The 30th-anniversary year
  is a tailwind, not a guarantee [15].

## Recommendations and roadmap

### Phase 0 — Hardware bring-up (1-2 weeks)

- Flash a minimal esp-hal binary; confirm USB serial and bootloader entry.
- Probe I2C addresses 0x15, 0x18, 0x32, 0x4F, 0x68, 0x6E.
- Reset touch/display through M5IOE1 IO4/IO5; enable AMOLED rail IO8.
- Initialize CO5300 with the M5GFX panel sequence; draw a full-screen test.
- Read touch, BMI270, RX8130CE, and M5PM1 state.
- Drive motor PWM IO9; enable ES8311 and speaker amp.
- Measure current in active, idle, display-on, audio-on, and Wi-Fi burst states.

**Acceptance:** display lights at the correct geometry, touch events arrive, IMU
data streams, RTC time reads, motor responds, and current measurements exist.

### Phase 1 — Host prototype (3-4 weeks)

- Implement `familiar-core` care loop and tests.
- Implement `familiar-render` triangle rasterizer, z-buffer, backface culling,
  and 2x upscale; benchmark on host at 233x233.
- Build the asset bake tool: mesh + animation clips -> compact binary.
- Validate frame budget estimates with a host micro-benchmark.

**Acceptance:** deterministic care tests pass; renderer produces correct frames;
host benchmark supports 30 fps ambient and 60 fps interaction targets.

### Phase 2 — Firmware integration (4-6 weeks)

- Wire CO5300 QSPI display, touch, IMU, RTC, PMIC, haptics, and audio.
- Run the care loop on device; render pet + UI; implement dirty rectangles.
- Add sleep/wake, adaptive quality, and battery-saver mode.
- Measure current and battery life.

**Acceptance:** pet runs for 12 hours mixed use (target), 30 fps ambient, no
crashes over a 24-hour soak, and haptics/audio respond to care actions.

### Phase 3 — Social and live operations (3-4 weeks)

- Implement ESP-NOW playdate mode and local pet exchange.
- Add Wi-Fi Pet Plaza, cloud backup, and content download.
- Implement BLE pairing for optional phone settings.
- Add OTA update path and partition layout.

**Acceptance:** two devices complete a playdate; a seasonal asset downloads;
cloud backup restores state.

### Phase 4 — Productization (4-6 weeks)

- Finalize shell, magnetic faceplates, charms, and packaging.
- Run a 100-200 unit pilot with makers and collectors.
- Measure D30 retention, daily care sessions, and accessory attach rate.
- Prepare certification, manufacturing, and launch during the 30th-anniversary
  year.

**Acceptance:** pilot units ship, metrics meet targets, and the launch plan is
approved.

## Bibliography

[1] M5Stack, "M5Stack Stopwatch Dev Kit (ESP32-S3)," product page, accessed
2026-12-07. <https://shop.m5stack.com/products/m5stack-stopwatch-dev-kit-esp32-s3>.
Credibility: 90/100.

[2] M5Stack, "StopWatch," official documentation, accessed 2026-12-07.
<https://docs.m5stack.com/en/core/StopWatch>. Credibility: 92/100.

[3] M5Stack, "M5GFX StopWatch board spec," JSON metadata, accessed 2026-12-07.
<https://raw.githubusercontent.com/m5stack/M5GFX/master/extras/board_spec/boards/m5stopwatch.json>.
Credibility: 85/100.

[4] jacobe603, "StopWatch (C152) hardware specifications," community
hardware-verified reference, accessed 2026-12-07.
<https://github.com/jacobe603/m5stack-stopwatch-reference/blob/main/hardware-specs.md>.
Credibility: 75/100.

[5] Espressif Systems, "ESP32-S3 Series Datasheet v2.2," 2025.
<https://www.espressif.com/sites/default/files/documentation/esp32-s3_datasheet_en.pdf>.
Credibility: 95/100.

[6] Espressif Developer Portal, "Floating-Point Units on Espressif SoCs: Why
(and when) they matter," 13 October 2025.
<https://developer.espressif.com/blog/2025/10/cores_with_fpu/>. Credibility: 90/100.

[7] Espressif, "esp-hal documentation for ESP32-S3," accessed 2026-12-07.
<https://docs.espressif.com/projects/rust/esp-hal/main/esp32s3/esp_hal/index.html>.
Credibility: 90/100.

[8] crates.io, "esp-hal 1.2.3," accessed 2026-12-07.
<https://crates.io/crates/esp-hal>. Credibility: 88/100.

[9] esp-rs, "esp-radio README," accessed 2026-12-07.
<https://github.com/esp-rs/esp-hal/blob/main/esp-radio/README.md>. Credibility: 85/100.

[10] docs.rs, "co5300 0.2.0: Chipone CO5300 AMOLED Display Controller Driver,"
accessed 2026-12-07. <https://docs.rs/co5300/latest/co5300/>. Credibility: 85/100.

[11] docs.rs, "cst820 0.3.0: Hynitron CST820 touch controller driver," accessed
2026-12-07. <https://docs.rs/cst820/latest/cst820/>. Credibility: 85/100.

[12] docs.rs, "oxstack-drivers 0.2.1: chip drivers for M5Stack hardware,"
accessed 2026-12-07. <https://docs.rs/oxstack-drivers/latest/oxstack_drivers/>.
Credibility: 80/100.

[13] crates.io, "es8311 0.1.1," accessed 2026-12-07.
<https://crates.io/crates/es8311>. Credibility: 80/100.

[14] Bandai, "Tamagotchi cumulative shipments surpass 100 million," press
release, 28 August 2025. <https://www.bandai.co.jp/press/2025/250828.php>.
Credibility: 95/100.

[15] Bandai, "Tamagotchi 30th anniversary initiatives begin," press release,
19 November 2025. <https://www.bandai.co.jp/press/2025/251119.php>.
Credibility: 95/100.

[16] Michelle Delgado, "Keeping Tamagotchi Alive," Smithsonian Magazine,
22 December 2021.
<https://www.smithsonianmag.com/innovation/keeping-tamagotchi-alive-180979264/>.
Credibility: 90/100.

[17] Sebastian Skov Andersen, "The Tamagotchi Was Tiny, but Its Impact Was
Huge," WIRED, 23 November 2021.
<https://www.wired.com/story/tamagotchi-25-year-anniversary-impact/>.
Credibility: 85/100.

[18] Tamagotchi Official Site, "Tamagotchi Uni worldwide simultaneous release,"
news, 6 June 2023.
<https://tamagotchi-official.com/jp/series/uni/news/01_4>. Credibility: 92/100.

[19] Bandai, "Tamagotchi Uni press release," PDF, 8 June 2023.
<https://bandai-a.akamaihd.net/corp/press/100001300646165.pdf>. Credibility: 95/100.

[20] Jay Peters, "The Tamagotchi Uni device features the 'metaverse of the
Tamagotchi world'," The Verge, 6 June 2023.
<https://www.theverge.com/2023/6/6/23749564/tamagotchi-uni-tamaverse-device-metaverse-watch>.
Credibility: 80/100.

[21] Jon Porter, "Tamagotchi's new smartwatch lets you strap a needy digital pet
to your wrist," The Verge, 18 June 2021.
<https://www.theverge.com/2021/6/18/22539826/tamagotchi-smart-watch-digital-pet-25th-anniversary>.
Credibility: 80/100.

[22] 360iResearch via Global Information, "Virtual Pet Simulator Apps Market by
Platform, Monetization Model, Game Type, Pet Type, User Interaction, Graphics
Style, Age Group - Global Forecast 2026-2032," January 2026.
<https://www.giiresearch.com/report/ires1939923-virtual-pet-simulator-apps-market-by-platform.html>.
Credibility: 70/100.

[23] Grand View Research Horizon, "AI Companion Market Outlook, 2033," accessed
2026-12-07.
<https://www.grandviewresearch.com/horizon/outlook/ai-companion-market-size/global>.
Credibility: 75/100.

[24] esp-rs, "esp-generate template Cargo.toml," accessed 2026-12-07.
<https://github.com/esp-rs/esp-generate/blob/main/template/Cargo.toml>.
Credibility: 85/100.

[25] esp-rs, "espup README," accessed 2026-12-07.
<https://github.com/esp-rs/espup>. Credibility: 88/100.

[26] esp-rs, "xtensa-toolchain GitHub Action README," accessed 2026-12-07.
<https://github.com/esp-rs/xtensa-toolchain>. Credibility: 85/100.

[27] Epson, "RX8130CE application manual," accessed 2026-12-07.
<https://download.epsondevice.com/td/pdf/app/RX8130CE_en.pdf>. Credibility: 90/100.

[28] M5Stack, "M5PM1 chip user manual," accessed 2026-12-07.
<https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1207/M5PM1_Datasheet_EN.pdf>.
Credibility: 85/100.

[29] M5Stack, "M5IOE1 I2C control protocol," accessed 2026-12-07.
<https://m5stack.oss-cn-shenzhen.aliyuncs.com/resource/docs/static/pdf/static/en/protocol/M5IOE1.pdf>.
Credibility: 85/100.

## Methodology Appendix

**Research framing.** The question was decomposed into craze anatomy, modern
market signals, hardware capability, render efficiency, care-loop design, social
play, and go-to-market. The scope excluded manufacturing detail, industrial
design, and regulatory certification, which belong to a later product plan.

**Retrieval.** Twenty-nine sources were gathered across five categories: official
manufacturer releases (Bandai, Tamagotchi, M5Stack, Espressif), cultural press
(Smithsonian, WIRED, The Verge), hardware datasheets and pin maps, Rust crate
documentation (crates.io, docs.rs, GitHub READMEs), and market forecasts
(360iResearch/GII, Grand View Research).

**Triangulation.** Sales claims were cross-checked across Bandai's 2025 releases,
Smithsonian's 2021 history, and WIRED's 25th-anniversary article. Hardware claims
were cross-checked across the product page, official docs, M5GFX metadata, the
community hardware reference, and the ESP32-S3 datasheet. Rust capability claims
were cross-checked across crates.io metadata, docs.rs, and GitHub READMEs.

**Credibility scoring.** Official manufacturer sources scored 85-95; independent
cultural press scored 80-90; crate documentation scored 80-85; market forecasts
scored 70-75. Claims supported by a single low-credibility source are treated as
directional, not definitive.

**Scope of estimates.** The proposal records discrepancies in display
geometry, PORT.A wiring and BAT markings. Consult the
[board verification guide](hardware.md) before working with the device.

**Adaptation.** The outline was refined after evidence showed that the craze
mechanics—price, presence, stakes, social visibility, collectibility—were more
important than graphical fidelity. This shifted the technical emphasis toward
embodied feedback (haptics, IMU, audio) and local social play rather than raw
render resolution alone.
