# Power and quiet visits

A player can tap the stage or heart, then **WATCH → REST NOW** to blank the
screen. Automatic rest works on battery and USB. A pickup, button or touch
brings the screen back. Growth continues while the watch has power.

## Display policy

The [display policy](../crates/familiar-power/src/display.rs) uses elapsed
time since input or a recognized pickup. These are CO5300 brightness register
values. The scan period comes from the panel’s TE pin.

| Time at home | New frame every | Brightness |
| --- | --- | --- |
| First 10 seconds | 1 scan | 144 |
| 10 to 30 seconds | 2 scans | 112 |
| 30 seconds to 2 minutes | 4 scans | 32 |
| After 2 minutes | Screen off | 0 |

- Live games use every scan. A valid clock caps brightness at 88 from 21:00
  through 06:59. The cap has no effect on the dim level.
- The M5PM1 and RX8130CE share a 30-second polling interval. Wake refreshes
  both. Busy audio and Starcatch defer periodic checks. Two battery readings at or below 3,500 mV
  activate reserve. External power or a reading at or above 3,650 mV
  releases it. A missing reading never counts as a low sample.
- Reserve caps brightness at 64, dims after ten seconds and blanks after
  30 seconds. It pauses the microphone, speaker, motor and playdates.
- The portrait and controls shift together every 30 seconds by up to two
  panel pixels per axis. **WATCH → ACTIVITIES → AMBIENT** replaces the
  dim portrait with a black watch face. Its details move every 15 seconds.
  Unchanged frames skip drawing and transfers. The off deadline still applies.
- Between skipped scans the CPU waits for timer interrupts, then checks TE.
  While dark the panel rail, touch controller and accelerometer stay powered.
  A falling edge on GPIO13 flags touch. A fallback reads the controller
  every 120 ms. On wake the renderer repaints and reacquires TE.

## Extended rest

After three continuous minutes with the panel off, the CPU can enter
[light sleep](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/system/sleep_modes.html)
between 40 ms pickup samples. The SoC RTC timer wakes it. The RX8130CE
supplies calendar time. GPIO13 can shorten an interrupt wait. In light
sleep the timer provides the wake, so a short tap can fall between samples.
No alarm wakes the player or turns on the screen.

The watch must report a battery with valid voltage and no external input.
A missing reading, a motion activity or busy feedback keeps the interrupt
waits. USB uses the same fallback because sleep can interrupt the
[serial console](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-guides/usb-serial-jtag-console.html).
Once the radio scheduler starts, it owns timer deadlines and the CPU
uses interrupt waits for the rest of that boot. A sleep outside the
30–60 ms window also selects this fallback. See the
[sleep replay](development.md#check-light-sleep).

## What the game rewards

A confirmed screen-off interval of at least five minutes earns one pending
[find](../crates/familiar-app/src/nest.rs). The player collects it by tapping.
Each kind pays up to three stars. After collection, another qualifying
interval can begin in 25 minutes. Pending finds and cooldowns live in RAM.
Stars use the normal [journal](development.md#pet-saves).

External power normally brings a bloom, battery play a berry and night
a firefly. A moon moth takes priority when the last five minutes have
battery-only readings at or above 3,650 mV. A missing or lower reading,
external power or a gap over 60 seconds resets that streak. The latest
sample must be at most 30 seconds old. Collect the moth to have it fly
beside the pet until the next find or restart.

The threshold reuses the reserve recovery point. It is not a percentage
estimate. Neither cable transitions nor deeper discharge give stars.
The [M5PM1](https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1207/M5PM1_Datasheet_EN.pdf#page=14)
reports the available sources and voltage. [Charge indication](driver-notes.md#charge-indication)
distinguishes charging from idle when available. These readings do not
establish a calibrated 20–80% window. The firmware leaves charger settings
unchanged. The [estimates](../crates/familiar-power/src/estimates.rs) module models
hypothetical loads and never makes decisions for the watch.

## Measure before claiming runtime

Run the [rest replay](development.md#watch-checks), then restore a normal
build. Measure at the battery with USB disconnected. Record average and
peak current for home, a game, dim, ten minutes screen-off, pickup, sound,
vibration, both kinds of gift swap and a phone game. Compare screen-off
before and after radio use. Log voltage and brightness with each trace. Check for missed touches,
unintended wakes, stalled clocks or a powered amplifier after cancellation.
Use a representative day’s activity mix to test the 450 mAh battery.
