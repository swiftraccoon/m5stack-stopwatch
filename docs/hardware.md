# M5Stack StopWatch hardware notes

Familiar targets the M5Stack StopWatch Dev Kit (SKU C152). Use this pin
map with the [driver notes](driver-notes.md) for board bring-up.

## Verified specifications

| Item | Value | Source |
| --- | --- | --- |
| SoC | ESP32-S3R8, dual-core Xtensa LX7 up to 240 MHz | [1], [2], [5] |
| Flash | 16 MB | [1], [2] |
| PSRAM | 8 MB, octal/OPI (R8 part) | [1], [2], [3], [4] |
| Display | 1.75" round AMOLED, 466x466, CO5300 over QSPI | [1], [2] |
| Touch | CST820B, I2C | [1], [2], [4] |
| IMU | Bosch BMI270, 6-axis, I2C | [1], [2], [4] |
| RTC | Epson RX8130CE, I2C | [1], [2], [4] |
| Audio codec | Everest ES8311, I2C control + I2S | [1], [2], [4] |
| Microphone | MEMS mic | [1], [2] |
| Speaker | AW8737A amplifier, 1 W at 8 ohm | [1], [2], [4] |
| Haptics | Built-in vibration motor, PWM via M5IOE1 IO9 | [1], [2], [4] |
| Power management | M5PM1 PMIC; M5IOE1 IO expander | [1], [2], [4] |
| Battery | 450 mAh | [1], [2] |
| Expansion | HY2.0-4P (PORT.A), rear 2.54 mm 7P + 6P bus | [1], [2] |
| Body | 52 x 52 x 15.5 mm, 39 g, lanyard hole, rear magnetic attachment | [1], [2] |
| Input power | USB Type-C, 5 V DC | [1], [2] |

The ESP32-S3 provides 2.4 GHz Wi-Fi, Bluetooth 5 LE and a single-precision
FPU [5]. The [wireless modes](#wireless-modes) share one radio.

## Pin map

### Display: CO5300 over QSPI

| Signal | GPIO | Notes |
| --- | --- | --- |
| OLED_CS | G39 | chip select |
| OLED_SCK | G40 | QSPI clock |
| OLED_TE | G38 | tearing-effect input |
| OLED_D0 | G41 | QSPI data 0 |
| OLED_D1 | G42 | QSPI data 1 |
| OLED_D2 | G46 | QSPI data 2 |
| OLED_D3 | G45 | QSPI data 3 |
| OLED_RST | M5IOE1 IO5 | not an ESP32 GPIO |

M5GFX configures `SPI2_HOST`, mode 0, `spi_3wire = true`, write clock 80 MHz,
read clock 1 MHz, and `bus_shared = false` [3]. The reset line is driven through
the M5IOE1 expander [2], [4]. Familiar uses 80 MHz writes and 4 MHz SIO0
reads. See [display verification](driver-notes.md#verify-the-controller) for
the readback procedure.

### Touch: CST820B

| Signal | GPIO |
| --- | --- |
| SYS_SDA | G47 |
| SYS_SCL | G48 |
| TP_INT | G13 |
| TP_RST | M5IOE1 IO4 |

Touch and motion share the system I²C bus at 400 kHz when available.
Startup, board controls, clock and power readings use 100 kHz. Familiar
disables touch auto-sleep at startup [11]. A falling edge on G13 signals
the main loop to [read the contact](driver-notes.md#cst820b-touch).
Without an edge or active contact, the fallback interval is 48 ms with
the panel on and 120 ms with it off.

### Audio: ES8311, MEMS mic, AW8737A

| Signal | GPIO |
| --- | --- |
| I2S_MCLK | G18 |
| I2S_BCLK | G17 |
| I2S_LRCK / WS | G15 |
| I2S_ASDOUT (codec to ESP32) | G16 |
| I2S_DSDIN (ESP32 to codec) | G21 |
| Codec control | system I2C, ES8311 at 0x18 |
| Codec/mic power | M5IOE1 IO3 (`PYB_AU_EN`) |
| Speaker amp enable | M5IOE1 IO10 (`PYB_SPK_EN`) |

The microphone and speaker share MCLK/BCLK/WS [4]. Familiar uses I²S0
one direction at a time and switches clock routing with the codec off.

### Buttons, IMU, RTC, PMIC

| Signal | GPIO |
| --- | --- |
| KEY A (yellow) | G2 |
| KEY B (blue) | G1 |
| BMI270 SDA/SCL | G47 / G48 |
| RX8130CE SDA/SCL | G47 / G48 |
| M5PM1 SDA/SCL | G47 / G48 |
| M5PM1 interrupt to ESP32 | G12 (`G12_PY_IRQ`) |
| Touch interrupt | G13 |
| BOOT | G0 |

The power button is managed by the PMIC and is not readable as a normal GPIO
[4].

### System I2C addresses

| Address | Device |
| --- | --- |
| 0x15 | CST820B touch |
| 0x18 | ES8311 audio codec |
| 0x32 | RX8130CE RTC |
| 0x4F | M5IOE1 IO expander |
| 0x68 | BMI270 IMU |
| 0x6E | M5PM1 PMIC |

### M5IOE1 functions

| IOE1 pin | Datasheet name | Function |
| --- | --- | --- |
| IO1 | `PYB_MUX_CTR` | rear-bus UART/USB mux |
| IO3 | `PYB_AU_EN` | ES8311 + microphone power |
| IO4 | `PYB_TP_RST` | touch reset |
| IO5 | `PYB_OLED_RST` | display reset |
| IO8 | `PYB_L3B_EN` | AMOLED panel power rail |
| IO9 | `PYB_MT_PWM` | vibration motor PWM (channel 1) |
| IO10 | `PYB_SPK_EN` | speaker amplifier enable |

The IO expander is at 0x4F. Familiar disables expander idle sleep, drives
the reset lines push-pull and pulses both low for 8 ms [4], [29]. Always
verify the register change before modifying related outputs. See
[display and touch reset](driver-notes.md#display-and-touch-reset).

### M5PM1 power rails and wake sources

| PM1 GPIO | Function |
| --- | --- |
| PMG0 | RTC_INT and IMU_INT wake signal |
| PMG1 | `G12_PY_IRQ` interrupt to ESP32 |
| PMG2 | charge status (`CHG_STAT`, low = charging) |
| PMG3 | charge current select (`CHG_PROG`) |
| PMG4 | external-power wake signal (`PORT_INT`) |

The PMIC controls 3V3_L1/L2, Grove 5 V boost, charging and wake timers
[2], [28]. Familiar preserves the charger settings, including the default
185 mA current selection on PMG3 [2]. When the PMIC sees a battery and
external power, the watch [samples PMG2](driver-notes.md#charge-indication)
to distinguish active charging from an idle charger [30]. The signal
cannot establish battery percentage or confirm a full charge.

## Discrepancies and open questions

1. **Display resolution.** The product page and official docs state 466x466.
   M5GFX's board-spec JSON states 468x468 [3]. Treat 466x466 as the product
   contract. The controller accepts a 466×466 window with a six-column
   offset. Check alignment at the physical rim before changing geometry.
2. **PORT.A SDA/SCL assignment.** Arduino `pins_arduino.h` says SCL=G10, SDA=G11;
   M5Unified's external I2C table says SCL=G11, SDA=G10 [4]. Verify with a Grove
   device before relying on the constants.
3. **BAT silkscreen erratum.** On some v1.0 batches the rear pin labeled BAT is
   actually 5 V IN. Never connect a battery to it [2], [4].
4. **Panel visibility.** Timing pulses, register reads and a matching frame
   establish controller operation. Check brightness and color order visually.

## Driver integration

| Device | Firmware path |
| --- | --- |
| CO5300 | SPI2 half-duplex QSPI writes, register and image reads |
| CST820B | G13 interrupt, I²C contact tracking and fallback polling |
| RX8130CE | Local calendar, clock, night scene and [opt-in recovery](development.md#recover-a-lost-clock) [27] |
| M5PM1 | 3V3 rails, power source, cell voltage and charge indication [28], [30] |
| M5IOE1 | Reset, rail, amplifier and motor control [29] |
| BMI270 | Pickup, Starcatch steering, walking, rocking and balance [activities](driver-notes.md#bmi270-motion) |
| ES8311 | [Speech, chirps and short microphone checks](driver-notes.md#audio-and-haptics) via I²S DMA [13] |

Wireless builds use [80 MHz octal PSRAM](../crates/familiar-firmware/src/memory.rs)
for the retained 233×233 RGB565 image and 161×161 scratch space. The live
drawing surface and DMA buffers stay in internal SRAM. The offline build
keeps all three render buffers in SRAM. See
[rendering and timing](driver-notes.md#rendering-and-timing) for the split.
The esp-hal `unstable` feature provides PSRAM, I²S and radio support [7], [9].

### Resources kept idle

- The application runs on one core. A second rendering task would need
  a shared frame handoff. Check [presentation gaps](development.md#measure-animation)
  and current draw before introducing that work.
- External ports have no accessory requirement. PORT.A has conflicting pin
  maps and the rear connector has a [board erratum](#discrepancies-and-open-questions).
- The BMI270 supplies raw samples only. The [activities](ux.md#play-with-motion)
  count movement during play. Separate IMU and calendar alarm wake paths
  through PMG0 still need physical validation. The [RTC timer](power.md#extended-rest)
  on the ESP32-S3 bounds pickup latency during battery rest.

## Wireless modes

The default build runs offline. Build with `--features wireless` for all
three modes. Each starts only after a player chooses an activity under
**WATCH → NEARBY**. The watch runs one mode at a time. ESP-NOW lets
two watches meet without a router. BLE carries a gift in a short beacon
without starting Wi-Fi. The local Wi-Fi network gives a phone browser
a game without a companion app or a home network password.

| Feature | Activity | Radio use |
| --- | --- | --- |
| `nearby` | [ESP playdate or gift swap](social-protocol.md) | ESP-NOW broadcasts on channel 6 for up to 15 seconds |
| `bluetooth` | [BLE gift swap](bluetooth.md) | Passive scanning and nonconnectable advertising for up to 15 seconds |
| `lan` | [Wi-Fi cheer](phone.md) | WPA2 access point on channel 6 for one phone and up to two minutes |

Both `bluetooth` and `lan` include `nearby`. Cancel with a tap or either
button. Sleep and power reserve also end the visit. See
[radio ownership and tests](driver-notes.md#radio-ownership-and-tests).

## Board verification

1. Use the [normal firmware](development.md#firmware-build-and-flash) to
   verify USB serial, expander, PMIC, clock flags and touch identity.
2. Check panel status, TE transitions and the first frame mismatch count.
   Use [panel capture](development.md#capture-display-memory) to inspect
   contents independently of the host preview.
3. Verify all six home icons, center strokes, short presses and holds.
   Try a short hop and a high jump on the trail, then drag a snack to the
   fox. Repeat after the idle transition and after power cycling on battery.
4. After `BMI270 ready`, let the display dim. Turn the watch from a steady
   resting pose and check for a single pickup, a return to active brightness
   and an unchanged bond. Repeat with a sleeping fox.
5. Use the [bench diagnostics](development.md#optional-bench-diagnostics) for
   panel colors and alignment, IMU samples, vibration and the speaker.
6. Compare the power label on battery and USB. Check a known charging
   cell and an idle charger separately. Measure power against the
   [power policy](power.md).
7. For wireless builds, verify both watch-to-watch modes with a second
   watch and the phone game with a browser. Cancel and reopen each mode.

## Sources

[1] M5Stack StopWatch product page:
<https://shop.m5stack.com/products/m5stack-stopwatch-dev-kit-esp32-s3>

[2] M5Stack StopWatch official docs:
<https://docs.m5stack.com/en/core/StopWatch>

[3] M5GFX StopWatch board spec:
<https://raw.githubusercontent.com/m5stack/M5GFX/master/extras/board_spec/boards/m5stopwatch.json>

[4] Community hardware reference:
<https://github.com/jacobe603/m5stack-stopwatch-reference/blob/main/hardware-specs.md>

[5] Espressif ESP32-S3 datasheet v2.2:
<https://www.espressif.com/sites/default/files/documentation/esp32-s3_datasheet_en.pdf>

[7] esp-hal documentation:
<https://docs.espressif.com/projects/rust/esp-hal/main/esp32s3/esp_hal/index.html>

[9] esp-radio README:
<https://github.com/esp-rs/esp-hal/blob/main/esp-radio/README.md>

[11] cst820 crate docs:
<https://docs.rs/cst820/latest/cst820/>

[13] es8311 crate:
<https://crates.io/crates/es8311>

[27] Epson RX8130CE application manual:
<https://download.epsondevice.com/td/pdf/app/RX8130CE_en.pdf>

[28] M5PM1 datasheet:
<https://m5stack-doc.oss-cn-shenzhen.aliyuncs.com/1207/M5PM1_Datasheet_EN.pdf>

[29] M5IOE1 I2C protocol:
<https://m5stack.oss-cn-shenzhen.aliyuncs.com/resource/docs/static/pdf/static/en/protocol/M5IOE1.pdf>

[30] M5Unified StopWatch charge indication:
<https://github.com/m5stack/M5Unified/blob/fb20bf98cf73416bf15e004cd4b2237972900f7d/src/utility/Power_Class.inl#L4051-L4064>
