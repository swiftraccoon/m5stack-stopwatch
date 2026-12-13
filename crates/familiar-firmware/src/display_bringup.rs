//! Blocking SPI2 transport for the StopWatch CO5300.
//!
//! Hardware CS covers each command header and its entire DMA burst.
//! The half-duplex QSPI interface needs esp-hal's `unstable` feature.

use crate::Screen;
use esp_hal::delay::Delay;
use esp_hal::dma::DmaBufError;
use esp_hal::gpio::Input;
use esp_hal::peripherals::{DMA_CH1, GPIO39, GPIO40, GPIO41, GPIO42, GPIO45, GPIO46, SPI2};
use esp_hal::spi::master::{Address, Command, Config, ConfigError, DataMode, Spi, SpiDma};
use esp_hal::spi::{Error, Mode};
use esp_hal::time::{Instant, Rate};
use esp_hal::{Blocking, dma_rx_buffer, dma_tx_buffer};
use familiar_drivers::display::{self, Frame, Lines, Window};

/// Display initialization or transfer failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BringUpError {
    Config(ConfigError),
    Spi(Error),
    DmaBuffer(DmaBufError),
    ReadbackMismatch,
}

const WRITE_MHZ: u32 = 80;
const READ_MHZ: u32 = 4;
// One DMA descriptor. Even a full-width transfer fits two logical rows.
const BURST: usize = 4092;
const READ_BYTES: usize = 1 + 3 * display::INTERNAL_WIDTH as usize;
const _: () = assert!(BURST >= 4 * display::PANEL_WIDTH as usize);

fn config(mhz: u32) -> Config {
    Config::default()
        .with_frequency(Rate::from_mhz(mhz))
        .with_mode(Mode::_0)
}

/// Owns the display bus for repeated window updates.
pub struct Panel {
    spi: SpiDma<'static, Blocking>,
}

/// Configures SPI2 for a panel held deselected during power-up.
///
/// The caller must power the AMOLED rail and release display reset at least
/// 120 ms before calling initialize (CO5300 reset timing, note 5).
pub fn bring_up(
    spi2: SPI2<'static>,
    sck: GPIO40<'static>,
    cs: GPIO39<'static>,
    data: (
        GPIO41<'static>,
        GPIO42<'static>,
        GPIO46<'static>,
        GPIO45<'static>,
    ),
    dma: DMA_CH1<'static>,
) -> Result<Panel, BringUpError> {
    let (sio0, sio1, sio2, sio3) = data;
    let spi = Spi::new(spi2, config(WRITE_MHZ))
        .map_err(BringUpError::Config)?
        .with_sck(sck)
        .with_cs(cs)
        .with_sio0(sio0)
        .with_sio1(sio1)
        .with_sio2(sio2)
        .with_sio3(sio3)
        .with_dma(dma)
        .with_buffers(
            dma_rx_buffer!(READ_BYTES).map_err(BringUpError::DmaBuffer)?,
            dma_tx_buffer!(BURST).map_err(BringUpError::DmaBuffer)?,
        );

    Ok(Panel { spi })
}

impl Panel {
    /// Start from hardware reset. Clear GRAM before turning on the OLED.
    pub fn initialize(&mut self, brightness: u8) -> Result<(), BringUpError> {
        let delay = Delay::new();
        for command in display::INIT_COMMANDS {
            self.transfer(Frame::command(command.command), command.params)?;
            if command.delay_ms > 0 {
                delay.delay_millis(command.delay_ms.into());
            }
        }
        Window::FULL.write_rgb565(|_, _| 0, |frame, data| self.transfer(frame, data))?;
        self.transfer(display::DISPLAY_ON, &[])?;
        delay.delay_millis(25);
        self.set_brightness(brightness)
    }

    /// Measure tearing-effect transitions while the brightness setting latches
    /// at the next refresh. Verify normal mode, sleep out and display on.
    pub fn verify_scanout(&mut self, te: &Input<'_>, brightness: u8) -> Option<u64> {
        let start = Instant::now();
        let mut high = te.is_high();
        let mut first = None;
        let mut last = 0;
        let mut rises = 0;
        while start.elapsed().as_millis() < 100 {
            if te.is_high() != high {
                high = !high;
                if high {
                    last = start.elapsed().as_micros();
                    first.get_or_insert(last);
                    rises += 1;
                }
            }
        }
        let status = self.status();
        let period = if rises >= 2 {
            (last - first?) / (rises - 1)
        } else {
            0
        };
        crate::println!("CO5300 power/format/brightness {status:02x?}, TE period {period} us");
        let ready = matches!(status, Ok([power, 0x55, level]) if power & 0x1c == 0x1c && level == brightness);
        (ready && (14_000..=20_000).contains(&period)).then_some(period)
    }

    /// Reuse one staging buffer across all changed windows. Each pack
    /// overwrites exactly the bytes used by the following DMA transfer.
    pub fn draw(
        &mut self,
        windows: impl Iterator<Item = Window>,
        screen: &Screen,
    ) -> Result<u32, BringUpError> {
        let mut burst = [0; BURST];
        let mut pixels = 0;
        for window in windows {
            let commands = window.commands();
            self.transfer(commands.column, &commands.column_params)?;
            self.transfer(commands.row, &commands.row_params)?;
            let mut stream = screen.stream(window);
            while let Some((frame, bytes)) = stream.pack(&mut burst) {
                self.transfer(frame, &burst[..bytes])?;
            }
            pixels += u32::from(window.width()) * u32::from(window.height());
        }
        Ok(pixels)
    }

    /// Stop emission without resetting GRAM or the shared touch rail.
    pub fn display_on(&mut self, on: bool) -> Result<(), BringUpError> {
        self.transfer(
            if on {
                display::DISPLAY_ON
            } else {
                Frame::command(0x28)
            },
            &[],
        )
    }

    /// Sets the raw display brightness from 0 to 255.
    pub fn set_brightness(&mut self, level: u8) -> Result<(), BringUpError> {
        self.transfer(display::BRIGHTNESS, &[level])
    }

    pub fn recovery_message(&mut self) -> Result<(), BringUpError> {
        Window::FULL.write_rgb565(familiar_app::recovery_pixel, |frame, data| {
            self.transfer(frame, data)
        })
    }

    /// Shows red, green, blue, and white quadrants in scan order. Compare the
    /// thin marks at opposite edges to spot a shifted or clipped window.
    #[cfg(feature = "diagnostics")]
    pub fn draw_test_pattern(&mut self) -> Result<(), BringUpError> {
        Window::FULL.write_rgb565(
            |x, y| {
                let edge_x = x.min(display::PANEL_WIDTH - 1 - x);
                let edge_y = y.min(display::PANEL_HEIGHT - 1 - y);
                let edge = edge_x.min(edge_y);
                if edge < 4 {
                    return if edge.is_multiple_of(2) { 0xFFFF } else { 0 };
                }
                match (x < display::PANEL_WIDTH / 2, y < display::PANEL_HEIGHT / 2) {
                    (true, true) => 0xF800,
                    (false, true) => 0x07E0,
                    (true, false) => 0x001F,
                    (false, false) => 0xFFFF,
                }
            },
            |frame, data| self.transfer(frame, data),
        )
    }

    // The StopWatch responds on SIO0 to the CO5300 single-line read
    // instruction. Return to the write clock even if the read failed.
    fn at_read_speed<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, BringUpError>,
    ) -> Result<T, BringUpError> {
        self.spi
            .apply_config(&config(READ_MHZ))
            .map_err(BringUpError::Config)?;
        let result = read(self);
        self.spi
            .apply_config(&config(WRITE_MHZ))
            .map_err(BringUpError::Config)?;
        result
    }

    fn read(&mut self, command: u8, buf: &mut [u8]) -> Result<(), BringUpError> {
        let frame = Frame::read(command);
        self.spi
            .half_duplex_read(
                DataMode::Single,
                Command::_8Bit(frame.instruction.into(), DataMode::Single),
                Address::_24Bit(frame.address, DataMode::Single),
                0,
                buf,
            )
            .map_err(BringUpError::Spi)
    }

    /// Read the power mode, pixel format and brightness from the controller.
    pub fn status(&mut self) -> Result<[u8; 3], BringUpError> {
        self.at_read_speed(|panel| {
            let mut state = [0; 3];
            for (byte, code) in state.iter_mut().zip([0x0a, 0x0c, 0x52]) {
                panel.read(code, core::slice::from_mut(byte))?;
            }
            Ok(state)
        })
    }

    // At read speed, each doubled 2×2 pixel contributes one triplet after
    // a leading byte. Always read a full row to preserve sample alignment.
    fn read_row<'a>(
        &mut self,
        row: u16,
        data: &'a mut [u8; READ_BYTES],
    ) -> Result<&'a [[u8; 3]], BringUpError> {
        let y = row * 2;
        let window = Window::new(0, y, display::PANEL_WIDTH - 1, y + 1).expect("aligned row pair");
        let commands = window.commands();
        self.transfer(commands.column, &commands.column_params)?;
        self.transfer(commands.row, &commands.row_params)?;
        self.read(0x2e, data)?;
        Ok(data[1..].as_chunks::<3>().0)
    }

    /// Sweep RGB565 inside the round panel. Three 160×160 passes cover
    /// every color. Changing the offset moves each color to a different pixel.
    /// Log the raw triplet whenever its first byte differs from expanded green.
    #[cfg(feature = "palette-test")]
    pub fn sweep_palette(&mut self) -> Result<(), BringUpError> {
        const START: u16 = 36;
        const SIDE: u16 = 160;
        const END: u16 = START + SIDE;
        let window = Window::new(2 * START, 2 * START, 2 * END - 1, 2 * END - 1)
            .expect("aligned palette square");
        for offset in [0_u16, 27_357] {
            for pass in 0..3 {
                let first = offset.wrapping_add(pass * SIDE * SIDE);
                let color_at =
                    |x: u16, y: u16| first.wrapping_add((y - START) * SIDE + (x - START));
                window.write_rgb565(
                    |x, y| color_at(x / 2, y / 2),
                    |frame, data| self.transfer(frame, data),
                )?;
                let bad = self.at_read_speed(|panel| {
                    let mut data = [0; READ_BYTES];
                    let mut bad = 0;
                    for row in START..END {
                        let samples = panel.read_row(row, &mut data)?;
                        for x in START..END {
                            let color = color_at(x, row);
                            let [a, b, c] = samples[usize::from(x)];
                            if a != expanded_green(color) {
                                crate::println!(
                                    "PALETTE {offset} {color:04x} {a:02x}{b:02x}{c:02x}"
                                );
                                bad += 1;
                            }
                        }
                    }
                    Ok(bad)
                })?;
                crate::println!("SWEEP {offset} {pass} {bad}");
            }
        }
        Ok(())
    }

    /// Check a sample of the current frame. With panel-capture, stream all
    /// logical rows via USB. The compressed RAM layout is empirical, so a
    /// mismatch is diagnostic only and never gates boot.
    pub fn check_frame(&mut self, screen: &Screen) -> Result<(), BringUpError> {
        #[cfg(feature = "panel-capture")]
        const WIDTH: usize = display::INTERNAL_WIDTH as usize;
        self.at_read_speed(|panel| {
            let mut data = [0u8; READ_BYTES];
            let mut checked = 0;
            let mut mismatches = 0;
            let step = if cfg!(feature = "panel-capture") {
                1
            } else {
                24
            };
            for row in (0..display::INTERNAL_HEIGHT).step_by(step) {
                let y = row * 2;
                let samples = panel.read_row(row, &mut data)?;
                for (x, sample) in samples.iter().enumerate() {
                    let dx = x as i32 - 116;
                    let dy = i32::from(row) - 116;
                    if dx * dx + dy * dy <= 115 * 115 {
                        let expected = expanded_green(screen.pixel((2 * x) as u16, y));
                        checked += 1;
                        if sample[0] != expected {
                            #[cfg(feature = "panel-capture")]
                            if mismatches < 3 {
                                crate::println!(
                                    "Mismatch {mismatches} at {x},{row} expected {expected} got {}",
                                    sample[0]
                                );
                            }
                            mismatches += 1;
                        }
                    }
                }
                #[cfg(feature = "panel-capture")]
                {
                    let mut line = [0; WIDTH * 2];
                    let hex = b"0123456789abcdef";
                    for (pair, sample) in line.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
                        *pair = [
                            hex[usize::from(sample[0] >> 4)],
                            hex[usize::from(sample[0] & 15)],
                        ];
                    }
                    crate::println!(
                        "GRAM {row} {}",
                        core::str::from_utf8(&line).expect("hex digits are ASCII")
                    );
                }
            }
            crate::println!("CO5300 readback: {checked} green samples, {mismatches} mismatches");
            if mismatches == 0 {
                Ok(())
            } else {
                Err(BringUpError::ReadbackMismatch)
            }
        })
    }

    fn transfer(&mut self, frame: Frame, data: &[u8]) -> Result<(), BringUpError> {
        self.spi
            .half_duplex_write(
                data_mode(frame.data_lines),
                Command::_8Bit(frame.instruction.into(), DataMode::Single),
                Address::_24Bit(frame.address, data_mode(frame.address_lines)),
                0,
                data,
            )
            .map_err(BringUpError::Spi)
    }
}

fn expanded_green(rgb565: u16) -> u8 {
    let green = ((rgb565 >> 5) & 63) as u8;
    green << 2 | green >> 4
}

fn data_mode(lines: Lines) -> DataMode {
    match lines {
        Lines::Single => DataMode::Single,
        Lines::Dual => DataMode::Dual,
        Lines::Quad => DataMode::Quad,
    }
}
