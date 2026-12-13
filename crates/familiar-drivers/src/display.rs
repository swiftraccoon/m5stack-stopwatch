//! Chipone CO5300 AMOLED panel framing and initialization.
//!
//! [`Window::write_rgb565`] streams an inclusive rectangle through a caller's
//! QSPI transfer function. The CO5300 uses an 8-bit instruction, a 24-bit
//! address carrying `{00h, CMD, 00h}`, then parameter or pixel data.
//!
//! A one-pixel change in the renderer covers a 2×2 area on the display.
//!
//! ```
//! use familiar_drivers::display::{Lines, Window};
//!
//! let window = Window::new(10, 20, 11, 21)?;
//! let mut bytes_sent = 0;
//! window.write_rgb565(
//!     |_, _| 0xF800,
//!     |frame, data| {
//!         if frame.data_lines == Lines::Quad {
//!             bytes_sent += data.len();
//!         }
//!         Ok(())
//!     },
//! )?;
//! assert_eq!(bytes_sent, 8);
//! # Ok::<(), familiar_drivers::display::DisplayError>(())
//! ```

/// Visible width in the StopWatch product specification.
pub const PANEL_WIDTH: u16 = 466;
/// Visible height in the StopWatch product specification.
pub const PANEL_HEIGHT: u16 = 466;
/// M5GFX's even column offset, kept separate from the visible dimensions.
/// Confirm the edge alignment on hardware because M5GFX draws 468 columns.
pub const OFFSET_X: u16 = 6;
/// Vertical panel offset applied to window coordinates.
pub const OFFSET_Y: u16 = 0;
/// Internal render width used by the software renderer.
pub const INTERNAL_WIDTH: u16 = PANEL_WIDTH / 2;
/// Internal render height used by the software renderer.
pub const INTERNAL_HEIGHT: u16 = PANEL_HEIGHT / 2;

/// Data lines used in a QSPI phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    Single,
    Dual,
    Quad,
}

/// Pixel-write framing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelMode {
    /// `02h`: address and data on one line.
    Single,
    /// `72h`: address on one line, data on two.
    Dual,
    /// `52h`: address and data on two lines.
    DualAddress,
    /// `32h`: address on one line, data on four.
    Quad,
    /// `12h`: address and data on four lines.
    QuadAddress,
}

/// One QSPI transfer framing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub instruction: u8,
    pub address: u32,
    pub address_lines: Lines,
    pub data_lines: Lines,
}

impl Frame {
    /// A command write: instruction `02h`, address and parameters on one line.
    pub const fn command(command: u8) -> Self {
        Self {
            instruction: 0x02,
            address: qspi_address(command),
            address_lines: Lines::Single,
            data_lines: Lines::Single,
        }
    }

    /// A command read: instruction `03h`, address on one line.
    pub const fn read(command: u8) -> Self {
        Self {
            instruction: 0x03,
            address: qspi_address(command),
            address_lines: Lines::Single,
            data_lines: Lines::Single,
        }
    }

    /// A pixel write with `RAMWR` (`2Ch`) or `RAMWRC` (`3Ch`).
    pub const fn pixels(command: u8, mode: PixelMode) -> Self {
        let (instruction, address_lines, data_lines) = match mode {
            PixelMode::Single => (0x02, Lines::Single, Lines::Single),
            PixelMode::Dual => (0x72, Lines::Single, Lines::Dual),
            PixelMode::DualAddress => (0x52, Lines::Dual, Lines::Dual),
            PixelMode::Quad => (0x32, Lines::Single, Lines::Quad),
            PixelMode::QuadAddress => (0x12, Lines::Quad, Lines::Quad),
        };
        Self {
            instruction,
            address: qspi_address(command),
            address_lines,
            data_lines,
        }
    }

    /// Instruction and address as four bytes, MSB first.
    pub const fn header(self) -> [u8; 4] {
        let [_, address_2, address_1, address_0] = self.address.to_be_bytes();
        [self.instruction, address_2, address_1, address_0]
    }

    /// The command code carried in the address.
    pub const fn command_code(self) -> u8 {
        let [_, _, command, _] = self.address.to_be_bytes();
        command
    }
}

const fn qspi_address(command: u8) -> u32 {
    (command as u32) << 8
}

/// Inclusive panel rectangle aligned to the renderer's 2×2 pixel blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    x0: u16,
    y0: u16,
    x1: u16,
    y1: u16,
}

impl Window {
    /// The entire visible surface.
    pub const FULL: Self = Self {
        x0: 0,
        y0: 0,
        x1: PANEL_WIDTH - 1,
        y1: PANEL_HEIGHT - 1,
    };

    /// Constructs a rectangle with inclusive endpoints.
    ///
    /// # Errors
    ///
    /// Both origins and both lengths must be even, and the rectangle must
    /// lie entirely within the display.
    pub const fn new(x0: u16, y0: u16, x1: u16, y1: u16) -> Result<Self, DisplayError> {
        if x1 >= PANEL_WIDTH || y1 >= PANEL_HEIGHT {
            return Err(DisplayError::OutOfBounds);
        }
        if x0 > x1 || y0 > y1 {
            return Err(DisplayError::InvalidWindow);
        }
        if !x0.is_multiple_of(2) || !y0.is_multiple_of(2) {
            return Err(DisplayError::InvalidWindow);
        }
        if !(x1 - x0 + 1).is_multiple_of(2) || !(y1 - y0 + 1).is_multiple_of(2) {
            return Err(DisplayError::InvalidWindow);
        }
        Ok(Self { x0, y0, x1, y1 })
    }

    /// Expands a dirty rectangle to whole blocks and clips to the display.
    ///
    /// # Errors
    ///
    /// Returns an error for a reversed rectangle or one wholly off the display.
    pub fn aligned(x0: u16, y0: u16, x1: u16, y1: u16) -> Result<Self, DisplayError> {
        if x0 > x1 || y0 > y1 {
            return Err(DisplayError::InvalidWindow);
        }
        if x0 >= PANEL_WIDTH || y0 >= PANEL_HEIGHT {
            return Err(DisplayError::OutOfBounds);
        }
        Self::new(
            x0 & !1,
            y0 & !1,
            (x1 | 1).min(PANEL_WIDTH - 1),
            (y1 | 1).min(PANEL_HEIGHT - 1),
        )
    }

    /// Number of pixels per row.
    pub const fn width(self) -> u16 {
        self.x1 - self.x0 + 1
    }

    /// Number of rows.
    pub const fn height(self) -> u16 {
        self.y1 - self.y0 + 1
    }

    /// `CASET` parameters, shifted by the panel's horizontal offset.
    pub const fn column_params(self) -> [u8; 4] {
        let x0 = self.x0 + OFFSET_X;
        let x1 = self.x1 + OFFSET_X;
        [(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8]
    }

    /// `RASET` parameters, shifted by the panel's vertical offset.
    pub const fn row_params(self) -> [u8; 4] {
        let y0 = self.y0 + OFFSET_Y;
        let y1 = self.y1 + OFFSET_Y;
        [(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8]
    }

    /// Frames and parameters that set the window.
    pub const fn commands(self) -> WindowCommands {
        WindowCommands {
            column: Frame::command(0x2A),
            column_params: self.column_params(),
            row: Frame::command(0x2B),
            row_params: self.row_params(),
        }
    }

    /// Streams RGB565 in scan order, using one row of scratch space.
    ///
    /// `pixel` receives absolute display coordinates. Each `transfer` must keep
    /// chip select asserted across the header and the entire data slice.
    ///
    /// # Errors
    ///
    /// Returns immediately on the first transfer error. Retry the whole
    /// window to restore the panel's write cursor.
    pub fn write_rgb565<E>(
        self,
        mut pixel: impl FnMut(u16, u16) -> u16,
        mut transfer: impl FnMut(Frame, &[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let commands = self.commands();
        transfer(commands.column, &commands.column_params)?;
        transfer(commands.row, &commands.row_params)?;

        let mut scratch = [0; PANEL_WIDTH as usize * 2];
        let row = &mut scratch[..usize::from(self.width()) * 2];
        let mut frame = ramwr_frame(PixelMode::Quad);
        for y in self.y0..=self.y1 {
            for (x, bytes) in (self.x0..=self.x1).zip(row.as_chunks_mut::<2>().0) {
                bytes.copy_from_slice(&pixel(x, y).to_be_bytes());
            }
            transfer(frame, row)?;
            frame = Frame::pixels(0x3C, PixelMode::Quad);
        }
        Ok(())
    }

    /// Stream a region of a retained 233×233 RGB565 image as doubled pixels.
    /// Set the window with [`Self::commands`] before sending the packed data.
    pub fn doubled(
        self,
        pixels: &[u16; INTERNAL_WIDTH as usize * INTERNAL_HEIGHT as usize],
    ) -> Doubled<'_> {
        Doubled {
            pixels,
            window: self,
            next_y: self.y0,
        }
    }
}

/// Cursor over whole 2×2 blocks, independent of the transport's buffer size.
pub struct Doubled<'a> {
    pixels: &'a [u16],
    window: Window,
    next_y: u16,
}

impl Doubled<'_> {
    /// Pack as many complete pairs of physical rows as fit. Returns the
    /// RAMWR or RAMWRC command and byte count, or None at the end.
    ///
    /// # Panics
    ///
    /// Panics if `out` cannot hold two physical rows of this window.
    pub fn pack(&mut self, out: &mut [u8]) -> Option<(Frame, usize)> {
        if self.next_y > self.window.y1 {
            return None;
        }
        let first = self.next_y == self.window.y0;
        let bytes = usize::from(self.window.width()) * 2;
        assert!(out.len() >= 2 * bytes);
        let mut used = 0;
        for pair in out.chunks_exact_mut(2 * bytes) {
            let start = usize::from(self.next_y / 2) * INTERNAL_WIDTH as usize
                + usize::from(self.window.x0 / 2);
            let source = &self.pixels[start..start + bytes / 4];
            let (top, bottom) = pair.split_at_mut(bytes);
            for (target, &color) in top.as_chunks_mut::<4>().0.iter_mut().zip(source) {
                let [hi, lo] = color.to_be_bytes();
                *target = [hi, lo, hi, lo];
            }
            bottom.copy_from_slice(top);
            used += pair.len();
            self.next_y += 2;
            if self.next_y > self.window.y1 {
                break;
            }
        }
        let command = if first { 0x2C } else { 0x3C };
        Some((Frame::pixels(command, PixelMode::Quad), used))
    }
}

/// A validated window's `CASET`/`RASET` commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowCommands {
    pub column: Frame,
    pub column_params: [u8; 4],
    pub row: Frame,
    pub row_params: [u8; 4],
}

/// Window validation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayError {
    /// Reversed endpoints or a rectangle that cuts through a 2×2 block.
    InvalidWindow,
    /// A coordinate would address memory beyond the visible display.
    OutOfBounds,
}

impl core::fmt::Display for DisplayError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidWindow => "reversed or unaligned display window",
            Self::OutOfBounds => "window outside the display",
        })
    }
}

impl core::error::Error for DisplayError {}

/// One vendor panel command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelCommand {
    pub command: u8,
    pub params: &'static [u8],
    pub delay_ms: u16,
}

/// M5GFX's `Panel_StopWatch` overrides the generic CO5300 initialization
/// table. Explicitly select RGB565 and defer [`DISPLAY_ON`] until the caller
/// has replaced the undefined power-on contents of display memory.
pub const INIT_COMMANDS: &[PanelCommand] = &[
    PanelCommand {
        command: 0x11,
        params: &[],
        delay_ms: 150,
    },
    PanelCommand {
        command: 0xC4,
        params: &[0x80],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x35,
        params: &[0x80],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x44,
        params: &[0x01, 0xD2],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x53,
        params: &[0x20],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x20,
        params: &[],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x36,
        params: &[0x00],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x3A,
        params: &[0x55],
        delay_ms: 0,
    },
    PanelCommand {
        command: 0x51,
        params: &[0xA0],
        delay_ms: 0,
    },
];

/// Enables output after the first full memory write.
pub const DISPLAY_ON: Frame = Frame::command(0x29);

/// Write panel brightness with a single-byte parameter.
pub const BRIGHTNESS: Frame = Frame::command(0x51);

/// Frame for a pixel memory write.
pub const fn ramwr_frame(mode: PixelMode) -> Frame {
    Frame::pixels(0x2C, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_frame_header_is_msb_first() {
        let frame = Frame::command(0x51);
        assert_eq!(frame.header(), [0x02, 0x00, 0x51, 0x00]);
        assert_eq!(frame.command_code(), 0x51);
    }

    #[test]
    fn read_frame_uses_instruction_three() {
        assert_eq!(Frame::read(0xDA).header(), [0x03, 0x00, 0xDA, 0x00]);
    }

    #[test]
    fn pixel_modes_select_instruction_and_lines() {
        assert_eq!(
            Frame::pixels(0x2C, PixelMode::Single).header(),
            [0x02, 0x00, 0x2C, 0x00]
        );
        let quad = Frame::pixels(0x2C, PixelMode::Quad);
        assert_eq!(quad.header(), [0x32, 0x00, 0x2C, 0x00]);
        assert_eq!(
            (quad.address_lines, quad.data_lines),
            (Lines::Single, Lines::Quad)
        );
        assert_eq!(
            Frame::pixels(0x2C, PixelMode::QuadAddress).instruction,
            0x12
        );
        assert_eq!(
            Frame::pixels(0x2C, PixelMode::DualAddress).instruction,
            0x52
        );
    }

    #[test]
    fn full_window_is_the_visible_surface_in_controller_coordinates() {
        let window = Window::new(0, 0, 465, 465).unwrap();
        assert_eq!(window, Window::FULL);
        assert_eq!((window.width(), window.height()), (466, 466));
        assert_eq!(window.column_params(), [0x00, 0x06, 0x01, 0xD7]);
        assert_eq!(window.row_params(), [0x00, 0x00, 0x01, 0xD1]);
    }

    #[test]
    fn window_validation_enforces_even_start_and_length() {
        for (x0, y0, x1, y1) in [
            (1, 0, 465, 465),
            (0, 1, 465, 465),
            (0, 0, 464, 465),
            (0, 0, 465, 464),
            (4, 2, 3, 3),
        ] {
            assert_eq!(
                Window::new(x0, y0, x1, y1),
                Err(DisplayError::InvalidWindow)
            );
        }
        assert_eq!(Window::new(0, 0, 467, 465), Err(DisplayError::OutOfBounds));
        assert_eq!(Window::new(0, 0, 465, 467), Err(DisplayError::OutOfBounds));
    }

    #[test]
    fn aligned_window_expands_outward_and_clips_at_the_edge() {
        assert_eq!(Window::aligned(1, 2, 3, 4), Window::new(0, 2, 3, 5));
        assert_eq!(
            Window::aligned(465, 465, u16::MAX, u16::MAX),
            Window::new(464, 464, 465, 465)
        );
        assert_eq!(
            Window::aligned(1, 1, 0, 2),
            Err(DisplayError::InvalidWindow)
        );
        assert_eq!(
            Window::aligned(466, 1, 467, 2),
            Err(DisplayError::OutOfBounds)
        );
    }

    #[test]
    fn dirty_window_streams_absolute_pixels_in_big_endian_order() {
        let window = Window::new(250, 6, 251, 7).unwrap();
        let mut writes = std::vec::Vec::new();
        window
            .write_rgb565(
                |x, y| x << 8 | y,
                |frame, bytes| {
                    writes.push((frame.header(), bytes.to_vec()));
                    Ok::<_, ()>(())
                },
            )
            .unwrap();
        assert_eq!(
            writes,
            [
                ([0x02, 0, 0x2A, 0], std::vec![1, 0, 1, 1]),
                ([0x02, 0, 0x2B, 0], std::vec![0, 6, 0, 7]),
                ([0x32, 0, 0x2C, 0], std::vec![0xFA, 6, 0xFB, 6]),
                ([0x32, 0, 0x3C, 0], std::vec![0xFA, 7, 0xFB, 7]),
            ]
        );
    }

    #[test]
    fn doubled_bursts_match_individual_rows_including_the_last_partial_burst() {
        let mut pixels = [0; INTERNAL_WIDTH as usize * INTERNAL_HEIGHT as usize];
        for (i, color) in pixels.iter_mut().enumerate() {
            *color = i as u16;
        }
        for window in [
            Window::FULL,
            Window::new(450, 460, 465, 465).unwrap(),
            Window::new(6, 42, 7, 43).unwrap(),
        ] {
            let mut expected = std::vec::Vec::new();
            window
                .write_rgb565(
                    |x, y| (y / 2) * INTERNAL_WIDTH + x / 2,
                    |frame, data| {
                        if frame.data_lines == Lines::Quad {
                            expected.extend_from_slice(data);
                        }
                        Ok::<_, ()>(())
                    },
                )
                .unwrap();
            let mut stream = window.doubled(&pixels);
            let mut actual = std::vec::Vec::new();
            let mut buffer = [0u8; 4092];
            while let Some((frame, n)) = stream.pack(&mut buffer) {
                assert_eq!(
                    frame,
                    Frame::pixels(if actual.is_empty() { 0x2c } else { 0x3c }, PixelMode::Quad)
                );
                assert!(n > 0 && n.is_multiple_of(4 * usize::from(window.width())));
                actual.extend_from_slice(&buffer[..n]);
            }
            assert_eq!(expected, actual);
        }
    }

    #[test]
    fn full_surface_uses_one_start_and_exactly_466_rows() {
        let mut rows = 0;
        let mut pixel_bytes = 0;
        Window::FULL
            .write_rgb565(
                |_, _| 0xF800,
                |frame, bytes| {
                    if frame.data_lines == Lines::Quad {
                        assert_eq!(frame.command_code(), if rows == 0 { 0x2C } else { 0x3C });
                        assert_eq!(bytes.len(), 932);
                        assert!(bytes.chunks_exact(2).all(|p| p == [0xF8, 0]));
                        rows += 1;
                        pixel_bytes += bytes.len();
                    }
                    Ok::<_, ()>(())
                },
            )
            .unwrap();
        assert_eq!(rows, 466);
        assert_eq!(pixel_bytes, 434_312);
    }

    #[test]
    fn failed_transfer_stops_pixel_generation() {
        let mut calls = 0;
        let result = Window::new(0, 0, 1, 3).unwrap().write_rgb565(
            |_, _| {
                calls += 1;
                0
            },
            |frame, _| match frame.command_code() {
                0x2C => Err("SPI failure"),
                0x3C => panic!("continued after a failed RAMWR"),
                _ => Ok(()),
            },
        );
        assert_eq!(result, Err("SPI failure"));
        assert_eq!(calls, 2);
    }

    #[test]
    fn startup_waits_for_sleep_out_and_defers_display_on() {
        assert_eq!(INIT_COMMANDS[0].command, 0x11);
        assert_eq!(INIT_COMMANDS[0].delay_ms, 150);
        let settings: std::vec::Vec<_> = INIT_COMMANDS[1..]
            .iter()
            .map(|cmd| (cmd.command, cmd.params))
            .collect();
        assert_eq!(
            settings,
            [
                (0xC4, &[0x80][..]),
                (0x35, &[0x80]),
                (0x44, &[0x01, 0xD2]),
                (0x53, &[0x20]),
                (0x20, &[]),
                (0x36, &[0]),
                (0x3A, &[0x55]),
                (0x51, &[0xA0]),
            ]
        );
        assert_eq!(DISPLAY_ON.header(), [0x02, 0, 0x29, 0]);
        assert_eq!(BRIGHTNESS.header(), [0x02, 0, 0x51, 0]);
    }
}
