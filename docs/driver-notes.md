# Driver notes and register maps

[Portable drivers](../crates/familiar-drivers/src) handle I²C registers
and CO5300 framing. [Firmware](../crates/familiar-firmware/src) owns the
esp-hal peripherals, startup, retries and optional bench diagnostics.
See the [board reference](hardware.md) for pins and datasheets.

## System I²C addresses

| Address | Device | Driver |
| --- | --- | --- |
| 0x15 | CST820B touch | `touch.rs` |
| 0x18 | ES8311 audio codec | `feedback/codec.rs` and `audio_bringup.rs` |
| 0x32 | RX8130CE RTC | `rtc.rs` |
| 0x4F | M5IOE1 IO expander | `ioe.rs` |
| 0x68 | BMI270 IMU | `acceleration.rs` and `imu_bringup.rs` |
| 0x6E | M5PM1 PMIC | `pmic.rs` |

### Enabling a GPIO output

Both [`set_pin_output`](../crates/familiar-drivers/src/ioe.rs) and
[`set_gpio_output`](../crates/familiar-drivers/src/pmic.rs) verify the
latch on every call. They check it before enabling an output and verify
any direction change. The PMIC rejects pins assigned to another function.

Run `cargo +1.96.0 test --locked -p familiar-drivers output` to check write
order, stuck latches and I²C failures. A bus error leaves the physical level
uncertain. On the bench, check IO3 and IO10 during startup and audio shutdown.

### Recovery shutdown

The [startup fault count](development.md#recover-a-stalled-watch) includes
RTC, timer-group and super watchdog resets. While paused, the watch checks
PWM1 and the sampled motor, amplifier and codec pins. IO8 joins the shutdown
when the 15-second retry prompt ends, or immediately without a prompt.
The driver retries after 250 ms on failure and rechecks every second after
success. Stable outputs need no writes. A disconnected expander can still
prevent shutdown.

Run `cargo +1.96.0 test --locked -p familiar-drivers recovery` to check
retries and rail sequencing. Measure IO3, IO8, IO9 and IO10 on the bench.

## M5IOE1 GPIO expander

Address `0x4F`. The expander owns reset lines, rails, audio power, speaker enable,
and vibration motor PWM.

| Function | IOE1 pin | Register action |
| --- | --- | --- |
| Rear-bus UART/USB mux | IO1 | GPIO output |
| Audio codec/mic power | IO3 | GPIO output |
| Touch reset | IO4 | GPIO output, low pulse |
| Display reset | IO5 | GPIO output, low pulse |
| AMOLED rail | IO8 | GPIO output |
| Vibration motor PWM | IO9 | PWM channel 1 |
| Speaker amp enable | IO10 | GPIO output |

### Display and touch reset

Hold panel CS high and use a 100 kHz system bus. Enable the M5PM1 3V3 supply
bits while preserving charge and boost settings. Disable expander idle sleep,
turn off the amplifier and motor, and configure the rail and resets together.
Preserve the USB mux. Allow 10 ms for the rail, pulse both resets low for 8 ms
and wait 120 ms after release.

An I²C acknowledgement can precede the register change. An immediate second
read-modify-write can overwrite the first change, leaving the display or
touch controller in reset. Poll each masked write until the requested bits
read back. Check the sampled pin levels at 0x07 for IO4, IO5 and IO8 before
sending any panel commands.

### Registers

| Register | Meaning |
| --- | --- |
| 0x03 / 0x04 | GPIO direction for IO1-8 / IO9-14 |
| 0x05 / 0x06 | Output level for IO1-8 / IO9-14 |
| 0x09 / 0x0A | Pull-up control |
| 0x0B / 0x0C | Pull-down control |
| 0x13 / 0x14 | Drive mode (push-pull or open-drain) |
| 0x1B / 0x1C | PWM1 duty low / enable-polarity-duty high |
| 0x25 / 0x26 | PWM frequency |
| 0x29 | Factory reset; write `0x3A` |
| 0x23 | I²C speed, wake type, pull, idle sleep |
| 0x90 | AW8737A pulse control |

The driver maps IO1-8 to low registers and IO9-14 to high registers. `set_pin_output`,
`set_drive_mode`, `set_pull`, and `set_pwm` validate pins and duty ranges. The
motor uses PWM1; duty is 12-bit with enable and polarity bits in the high byte.

## M5PM1 PMIC

Address `0x6E`. The PMIC controls rails, charging, wake timers, GPIO interrupts,
battery thresholds, and the AW8737A pulse output.

| Register | Meaning |
| --- | --- |
| 0x04 | Power source: bit2 battery, bit1 5VINOUT, bit0 5VIN |
| 0x05 | Wake source flags (write 0 clears) |
| 0x06 | Power config: LED bit4, boost bit3, LDO bit2, DCDC bit1, charge bit0 |
| 0x08 | Battery low-voltage threshold; mV = 2000 + n × 7.81 |
| 0x09 | I²C speed and sleep timeout |
| 0x10-0x19 | GPIO mode, output, input, drive, pull, function, wake enable/edge |
| 0x20-0x2A | VREF, VBAT, VIN, 5VINOUT, ADC result, ADC control |
| 0x30-0x35 | PWM0/PWM1 duty and shared frequency |
| 0x38-0x3D | Timer count, config, reload key |
| 0x40-0x42 | IRQ status (write 0 clears) |
| 0x48-0x4A | Button status/config |
| 0x50 | NeoPixel config |
| 0x53 | AW8737A pulse |

PMIC details:

- PWM high byte bits: bit5 polarity, bit4 enable, bits3:0 duty high nibble.
  Confirmed by the official M5PM1 header.
- Timer config bits: bit3 auto-reload, bits2:0 action (stop, wake, reboot, power
  on, power off). Maximum count is 214,748,364 seconds (31 bits).
- System command register 0x0C uses key `0xA0`; commands are power off `0xA1`,
  restart `0xA2`, download `0xA3`.
- GPIO wake config: function bits `01` = IRQ, wake enable bit, edge bit, pull bits
  (`00` none, `01` up, `10` down).
- Battery threshold read rounds to the nearest mV after the 7.81 mV step.
- Wake-source register is documented as `0x05` in the register table; prose also
  mentions `0x2F`. The driver uses `0x05` until hardware verification.

### Charge indication

The [StopWatch pin map](https://docs.m5stack.com/en/core/StopWatch) routes
`CHG_STAT` to PMG2. With both battery and external input present,
[`read_charging`](../crates/familiar-drivers/src/pmic.rs) checks that
`GPIO_FUNC0[5:4]` and `GPIO_MODE[2]` are zero. It then reads bit 2 of
[`GPIO_IN` at 0x12](https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1207/M5PM1_Datasheet_EN.pdf#page=18).
The [board logic](https://github.com/m5stack/M5Unified/blob/fb20bf98cf73416bf15e004cd4b2237972900f7d/src/utility/Power_Class.inl#L4051-L4064)
is active low.

| Input | Watch label | Meaning |
| --- | --- | --- |
| Low | CHARGING | Charger reports active charging |
| High | IDLE | Charger idle, battery fullness unknown |
| Read failed, pin reassigned or no battery reported | EXT | External supply present, charging unknown |

This check never writes PMG2, PMG3 or the charge-enable bit. A failed
charge check preserves a valid source or voltage reading. Test with
`cargo +1.96.0 test --locked -p familiar-drivers charge_status`.

## RX8130CE RTC

Address `0x32`. Time registers use BCD and weekday is one-hot.

| Register | Field |
| --- | --- |
| 0x10 | Second |
| 0x11 | Minute |
| 0x12 | Hour |
| 0x13 | Weekday (one-hot) |
| 0x14 | Day |
| 0x15 | Month |
| 0x16 | Year (two-digit) |
| 0x17-0x19 | Minute/hour/week alarm |
| 0x1A-0x1B | Timer count |
| 0x1C | Extension: timer source and enable |
| 0x1D | Flags |
| 0x1E | Control 0, alarm bit 3, timer bit 4, STOP bit 6, TEST bit 7 |
| 0x1F | Control 1: backup charge bit5 |
| 0x30 / 0x31 | Digital offset / extension 1 |

Normal boot leaves the clock and flags untouched. `read_time` reads `0x10–0x1E`
in one transaction and rejects malformed dates, invalid weekday masks,
STOP, TEST and any recorded oscillator stop (VLF, bit 1). VLF remains set
after oscillation resumes. Never estimate elapsed time from that calendar.

The [Epson manual](https://download.epsondevice.com/td/pdf/app/RX8130CE_en.pdf)
distinguishes three other power indications. RSF (bit 2) records VDD falling
below the reset threshold. VBLF (bit 7) records low backup voltage. VBFF
(bit 0) indicates full backup charge. Writing zero clears latched flags.
Disabling an alarm acknowledges only AF (bit 3), preserving power history
and pending timer (bit 4) and update (bit 5) events.

Extension `0x02` selects 1 Hz and `0x12` enables it. Extension `0x03`
selects 1/60 Hz and `0x13` enables it. Daily alarms use minute/hour BCD,
week alarm `0x80` and control bit 3. The time setter attempts to clear STOP
even if the calendar write fails. Wait 125 ms after a software reset.

[Clock recovery](development.md#recover-a-lost-clock) writes only an invalid
calendar. After VLF, allow startup time and verify the new date before
clearing VLF alone. Retain power history and the backup charge settings.

## BMI270 motion

The [accelerometer driver](../crates/familiar-drivers/src/acceleration.rs)
checks for chip ID `0x24` and an initialized ASIC. A warm start can reuse
the configuration. A cold start sends the Bosch image in even-sized chunks
of up to 24 bytes. The upload cursor counts 16-bit words. Each poll estimates
how many bytes fit before the next display refresh. A skipped poll leaves
the cursor unchanged. During animation, 50 ms without a transaction gives
the next due setup or sampling step priority over the frame deadline. A
single slow scan is preferable to losing pickup or tilt control. Readiness
delays and error backoff still apply.

Power sequencing, touch initialization and diagnostics use 100 kHz.
For the care loop the firmware switches to 400 kHz. If the clock change
fails, the driver keeps the standard-mode budget. The upload reserves
600 µs for overhead, then budgets six address bytes plus the payload at
30 µs per byte in fast mode or 100 µs per byte in standard mode. Check
both the time to the first fresh sample and the transfer gaps during
a [cold start](development.md#measure-animation) when changing this budget.

The low-power setting uses a 50 Hz accelerometer, ±4 g range and a suspended
gyroscope. The driver verifies power, range and filter settings before
converting fresh readings from 8192 counts per g to milli-g. See the
[Bosch data sheet](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmi270-ds000.PDF#page=20).
Pickup compares the gravity vector before and after movement, independent
of watch orientation. Touch and drawing take priority, so the delivered
sample rate varies with frame time.
A missing or unresponsive sensor leaves touch and buttons available. After
a fault the next probe waits two seconds.

Starcatch calibrates the Y acceleration at round start. A deliberate lane
change can request the [X gyro](../crates/familiar-drivers/src/turn.rs)
at 50 Hz and ±500 °/s. Write filter and range separately, verify both, then
enable the gyro without changing the accelerometer settings. Steering
stops requesting it on touch, exit or after 1.4 seconds without a new tilt.
The [rest replay](development.md#watch-checks) checks shutdown independently.

### Motion activities

[Activities](../crates/familiar-app/src/companionship/motion.rs) consume
fresh samples before pickup detection. Only the selected activity counts
movement. No background step log is kept.

| Activity | Sensor use | Bench check |
| --- | --- | --- |
| Walk | Acceleration magnitude at any orientation, including screen-off samples | Three regular steps establish cadence. Check that steps continue after the panel blanks. |
| Rock to sleep | Calibrated Y acceleration | Start steady, then roll slowly from side to side. A jolt restarts calibration. |
| Balance | Calibrated Y acceleration and optional X gyro | Hold each target for 600 ms. A fast pass through a target must not count. |

Only Balance and Starcatch request gyro assistance. A missing rate leaves
Balance using the change in acceleration. Power reserve suppresses gyro
requests.

## Audio and haptics

The [feedback loop](../crates/familiar-firmware/src/feedback.rs) accepts at
most one cue every 650 ms. Each PWM pulse lasts 30–50 ms plus servicing
latency. Petting requests two beats 130 ms apart. Listening or disabling
haptics cancels the second beat. [Voice playback](voice.md) takes priority
over a 120 ms chirp. A confirmed microphone request silences both.

The [DMA stream](../crates/familiar-firmware/src/feedback/stream.rs) shares
7,680 bytes of internal SRAM between input and output. Eight 30 ms blocks
carry 8 kHz signed 16-bit stereo. The main loop returns completed blocks to
the finite chain only while more samples are due. A stalled loop lets the
chain drain. BLOW takes one 120 ms amplitude reading. CLAPS takes 960 ms
and keeps only the timing of distinct peaks. Completion and cancellation
clear the input buffer. Shutdown releases the amplifier and codec rails
and disconnects output clocks.

## CST820B touch

Address `0x15`. Register map:

| Register | Meaning |
| --- | --- |
| 0x01 | Gesture ID |
| 0x02 | Finger count |
| 0x03-0x06 | X/Y high and low bytes |
| 0xA7 / 0xA8 / 0xA9 | Chip ID / project ID / firmware version |
| 0xE5 | Sleep mode; `0x03` enters deep sleep |
| 0xEC | Motion mask: continuous LR bit2, continuous UD bit1, double-click bit0 |
| 0xED | IRQ pulse width |
| 0xF9 | Auto-sleep time |
| 0xFA | IRQ control |
| 0xFC | Long-press time |
| 0xFE | Auto-sleep disable; write `0x01` to disable |

Gesture codes: 0 none, 1 slide up, 2 slide down, 3 slide left, 4 slide right,
5 single click, 0x0B double click, 0x0C long press. Touch event uses bits 7:6 of
XPOS_H: 00 down, 01 up, 10 contact, 11 none. Coordinates combine the high nibble
and low byte. The firmware disables auto-sleep and reads one six-byte report
starting at 0x01. It accepts coordinates 0 through 233 and clamps the endpoint
to 232. Check the physical mapping against known targets on the watch. Three
consecutive failures cancel the gesture without applying care.

The [GPIO13 handler](../crates/familiar-firmware/src/rest.rs) clears a
falling-edge interrupt and sets a pending flag. Short pulses survive long
display transfers. The [main loop](../crates/familiar-firmware/src/main.rs)
consumes the flag and handles all I²C work. It reads every scan while a
contact is active. Without a contact or pending edge it polls after 48 ms
with the panel lit, or 120 ms in the dark. An interrupt also ends the
screen-off wait early. Check both a quick tap during repaint and a held
drag with a clean release.

## CO5300 AMOLED panel

466x466, CO5300 over QSPI. QSPI frames carry an 8-bit instruction and a 24-bit
address formatted `{00h, CMD, 00h}`.

| Mode | Instruction | Address lines | Data lines |
| --- | --- | --- | --- |
| Single | 0x02 | single | single |
| Dual | 0x72 | single | dual |
| Dual address | 0x52 | dual | dual |
| Quad | 0x32 | single | quad |
| Quad address | 0x12 | quad | quad |

### Boot and writes

SPI2 uses mode 0 at 80 MHz for normal writes. Reset must finish before sleep
out. The [command table](../crates/familiar-drivers/src/display.rs) sets up
RGB565 and enables the tearing-effect (TE) output with 0x35. Command 0x44
sets its scanline.

```text
11 (150 ms), C480, 3580, 4401D2, 5320, 20, 3600, 3A55, 51A0
clear all pixels to black, 29 (25 ms), 5190
```

The product surface is 466×466. Add the [M5GFX](https://github.com/m5stack/M5GFX/blob/master/src/M5GFX.cpp#L667-L693)
six-column offset only when forming `CASET`. A full window sends
`2A 00 06 01 D7` and `2B 00 00 01 D1`. Starts and lengths must be even.
Send RGB565 most significant byte first. The application packs each logical
row into doubled pixels and duplicates it vertically. A DMA burst on channel
1 contains as many complete row pairs as fit in 4,092 bytes. Send `RAMWR`
(0x2C) for the first burst of each window and `RAMWRC` (0x3C) for the rest.
Keep CS asserted across the header and data of each transaction. A full frame
contains 434,312 bytes of pixel data.

### Rendering and timing

[`Screen`](../crates/familiar-app/src/scene.rs) draws into a 233×233 RGB565
surface in internal SRAM. Two 161×161 squares fit in that surface for the
home portrait and its depth buffer. Wireless builds reserve a fixed
[80 MHz octal PSRAM region](../crates/familiar-firmware/src/memory.rs)
for the retained 233×233 frame and 161×161 game scratch space. Offline
builds keep the same two buffers in internal SRAM. The CPU
packs changed windows from the retained image into on-chip DMA buffers.
Keep the PSRAM region separate from the heap, interrupts and DMA.

The watch compares changed pixels in eight-row bands. Across frames with
the same backdrop, it scans the union of old and new object bounds. A
backdrop change requires a full comparison, even if no menu frame was
drawn between games. Startup and failed transfers require a full repaint.
Home icons, labels and meter arcs have independent windows.

With the panel on, input runs on each refresh. Idle drawing slows to
every second and then every fourth refresh. On skipped scans a 1 ms
timer wakes the CPU until the final 2.25 ms before the predicted edge.
The optional [ambient face](../crates/familiar-app/src/ambient.rs) skips
both drawing and transfer while its snapshot is unchanged. Pose and care
clocks use elapsed time. See the [power policy](power.md) and
[timing checks](development.md#measure-animation).

### Verify the controller

Read over SIO0 at 4 MHz with instruction 0x03, the command in the middle byte
of the 24-bit address and zero dummy cycles. Restore the write clock afterward.
Observe TE on G38 for 100 ms to allow brightness to latch. Power mode (0x0A)
should have bits 0x1C set, pixel format (0x0C) should return 0x55 and brightness
(0x52) should return 0x90 at startup. TE transitions indicate panel scanning.
The firmware measures the mean rising-edge interval during setup. It accepts
periods from 14 to 20 ms and falls back to a 16,667 µs timer if startup
cannot confirm scanning. A bounded wait near each predicted edge prevents a
stuck signal from blocking input. One edge schedules the entire set of changed
windows. Measure the [actual update intervals](development.md#measure-animation)
separately from the panel frequency.

For this doubled image the [CO5300](https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1242/CO5300_Datasheet.pdf)
memory read (0x2E) has an empirical decoding rule. Select an even row and its
successor, skip the leading byte and read 233 triplets. The first byte of
each triplet usually matches expanded six-bit green. Compare within radius
115 around logical position (116, 116), excluding the clipped rim. A complete
[capture](development.md#capture-display-memory) checks 41,545 samples.
Any mismatch fails the readback check. The pet loop keeps running.
Physical light output, color order and edge alignment require optical
verification.

### Measure the palette

The controller returns a different first byte for some RGB565 shades.
The [mask](../assets/co5300.bin) records 1,456 such codes on the tested watch.
It says nothing about emitted color. The [build-time adjustment](../crates/familiar-app/src/palette.rs)
chooses a nearby green for baked meshes and backgrounds. Readback still
compares every sampled pixel with the exact value the renderer sent.

To repeat the sweep, run from the repository root. Close the monitor
with Ctrl+C after the sixth `SWEEP` line. Restore normal play afterward.

```sh
cargo +esp flash --locked --features palette-test 2>&1 | tee target/palette.log
cargo +1.96.0 run --locked -p familiar-drivers --example palette < target/palette.log
cmp assets/co5300.bin target/preview/co5300.bin
cargo +esp flash --locked
```

Each sweep uses three 160×160 patches to cover all RGB565 values. The
second moves each shade to another location. The decoder checks pass
order, counts and agreement of the raw mismatch triplets. Bit `rgb % 8`
of byte `rgb / 8` marks an affected color. Investigate differences before
replacing the mask.

## Radio ownership and tests

The [radio manager](../crates/familiar-firmware/src/nearby.rs) initializes
the scheduler and 72 KiB heap on the first request. It uses TIMG0 timer 0,
`FROM_CPU_INTR0` and reclaimed bootloader SRAM. TIMG1 remains available
for display pacing. The scheduler and heap persist, but each visit releases
its radio controller before the next mode starts.

| Mode | Driver boundary | Verify |
| --- | --- | --- |
| [ESP-NOW](social-protocol.md) | Channel 6, signed 240-byte v4 playdates and gifts | Use two watches. Verify the chosen gift on each side. |
| [BLE](bluetooth.md) | Passive scanning and 31-byte nonconnectable advertisements | Swap gifts, cancel a search, then switch to ESP-NOW. |
| [Phone](phone.md) | [WPA2 AP](../crates/familiar-firmware/src/lan.rs) plus [DHCP and HTTP](../crates/familiar-social/src/cheer/network.rs) | Join with one phone. Tap the light and check the reaction on the watch. |

Phone mode keeps the access point running with a
[Wi-Fi guard](../vendor/esp-radio/src/wifi/mod.rs). It leaves ESP-NOW
and its callbacks off. Closing the visit drops the network and interface
before stopping Wi-Fi. The temporary password stays out of serial logs.

Run `cargo +1.96.0 test --locked -p familiar-social` for the wire formats,
visit rules and an in-memory browser exchange. The `wireless-test`
[bench build](development.md#watch-checks) uses a temporary pet and
briefly opens protected access points. Compare free heap after repeated
controller releases. Test real delivery separately with the playable
`wireless` build.

## Host test strategy

- `MockI2c` injects read data per register and logs write-only transactions.
- Read probes are not logged as writes, so assertions focus on register writes.
- Tests cover reset sequences, GPIO/PWM bit packing, BCD and weekday masks, touch
  decoding, window validation, and pixel-mode framing.
- `cargo +1.96.0 test --locked -p familiar-drivers` is the register-level verification.

## Open risks

- Panel geometry 466x466 vs M5GFX 468x468.
- M5PM1 wake-source register 0x05 vs prose 0x2F.
- Battery threshold rounding at the 7.81 mV step.
- Touch auto-sleep behavior with polling.
- Motor response to expander PWM duty and polarity.
