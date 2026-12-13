//! Keep live rasterization and both DMA buffers on chip. The wireless
//! controllers need SRAM, so retain the last image and miniature scratch
//! in a single fixed octal PSRAM allocation.

use esp_hal::{
    peripherals::PSRAM,
    psram::{Psram, PsramConfig, PsramMode},
};
use familiar_app::{DEPTH_PIXELS, FRAME_PIXELS};
use static_cell::StaticCell;

struct Buffers {
    scratch: [u16; DEPTH_PIXELS],
    pixels: [u16; FRAME_PIXELS],
}
pub type Screen =
    familiar_app::Screen<&'static mut [u16; DEPTH_PIXELS], &'static mut [u16; FRAME_PIXELS]>;

pub fn screen(peripheral: PSRAM<'static>) -> &'static mut Screen {
    static SCREEN: StaticCell<Screen> = StaticCell::new();
    let psram = Psram::new(
        peripheral,
        PsramConfig {
            mode: PsramMode::OctalSpi,
            ram_frequency: esp_hal::psram::SpiRamFreq::Freq80m,
            ..Default::default()
        },
    );
    let (base, len) = psram.raw_parts();
    crate::println!("Octal PSRAM {} KiB", len / 1024);
    let depth = base.cast::<Buffers>();
    assert!(!depth.is_null() && depth.is_aligned() && len >= size_of::<Buffers>());
    // SAFETY: the unique PSRAM peripheral is consumed here. The mapped range
    // is never registered as heap, shared with DMA or accessed by interrupts.
    // It is aligned, large enough and initialized before creating the slice.
    let buffers = unsafe {
        depth.write_bytes(0, 1);
        &mut *depth
    };
    SCREEN.init_with(|| Screen::with_buffers(&mut buffers.scratch, &mut buffers.pixels))
}
