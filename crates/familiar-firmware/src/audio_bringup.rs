//! ES8311 setup shared by pet feedback and the speaker diagnostic.

use core::fmt;

use embedded_hal::i2c::I2c;
#[cfg(feature = "diagnostics")]
use es8311::{ClockConfig, Es8311, Resolution};
#[cfg(feature = "diagnostics")]
use esp_hal::delay::Delay;
#[cfg(feature = "diagnostics")]
use esp_hal::dma_tx_buffer;
use esp_hal::i2c::master::Error as BusError;
use esp_hal::i2s::master::{I2s, TdmConfig};
use esp_hal::peripherals::{DMA_CH0, I2S0};
#[cfg(feature = "diagnostics")]
use esp_hal::peripherals::{GPIO15, GPIO17, GPIO18, GPIO21};
use esp_hal::time::Rate;
#[cfg(feature = "diagnostics")]
use esp_hal::time::{Duration, Instant};
use familiar_drivers::DriverError;
use familiar_drivers::audio::SAMPLE_RATE;
#[cfg(feature = "diagnostics")]
use familiar_drivers::{
    audio::{FRAME_BYTES, fill_tone},
    ioe,
};

pub const CODEC_ADDRESS: u8 = 0x18;

#[derive(Debug)]
pub enum BringUpError {
    Ioe(u8, DriverError<BusError>),
    Bus(BusError),
    ChipId(u16),
    Codec(es8311::Error<BusError>),
    I2sConfig(esp_hal::i2s::master::ConfigError),
    DmaBuffer(esp_hal::dma::DmaBufError),
    I2sTransfer(esp_hal::i2s::master::Error),
    DmaTransfer(esp_hal::dma::DmaError),
    Timeout,
}

impl fmt::Display for BringUpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ioe(pin, e) => write!(f, "M5IOE1 IO{pin} failed ({e:?})"),
            Self::Bus(e) => write!(f, "ES8311 bus error ({e:?})"),
            Self::ChipId(id) => write!(f, "expected ES8311 ID 0x8311, got {id:#06x}"),
            Self::Codec(e) => write!(f, "ES8311 configuration failed ({e:?})"),
            Self::I2sConfig(e) => write!(f, "I2S configuration failed ({e:?})"),
            Self::DmaBuffer(e) => write!(f, "DMA buffer setup failed ({e:?})"),
            Self::I2sTransfer(e) => write!(f, "I2S transfer start failed ({e:?})"),
            Self::DmaTransfer(e) => write!(f, "DMA transfer failed ({e:?})"),
            Self::Timeout => f.write_str("I2S transfer timed out"),
        }
    }
}

pub fn i2s(
    i2s0: I2S0<'static>,
    dma_ch0: DMA_CH0<'static>,
) -> Result<I2s<'static, esp_hal::Blocking>, BringUpError> {
    let config = TdmConfig::new_tdm_philips().with_sample_rate(Rate::from_hz(SAMPLE_RATE));
    I2s::new(i2s0, dma_ch0, config).map_err(BringUpError::I2sConfig)
}

/// Transmits a 440 Hz test tone and attempts to power down both outputs
/// even if setup, playback, or one of the shutdown writes fails.
#[cfg(feature = "diagnostics")]
pub fn bring_up(
    i2c: &mut impl I2c<Error = BusError>,
    i2s0: I2S0<'static>,
    dma_ch0: DMA_CH0<'static>,
    mclk: GPIO18<'static>,
    bclk: GPIO17<'static>,
    ws: GPIO15<'static>,
    dout: GPIO21<'static>,
) -> Result<(), BringUpError> {
    const TONE_MILLIS: usize = 250;
    const TONE_BYTES: usize = SAMPLE_RATE as usize * TONE_MILLIS / 1_000 * FRAME_BYTES;
    let mut result = (|| {
        let mut expander = ioe::M5Ioe::new(&mut *i2c, ioe::ADDRESS);
        for (pin, high) in [(ioe::PYB_SPK_EN, false), (ioe::PYB_AU_EN, true)] {
            expander
                .set_drive_mode(pin, true)
                .and_then(|()| expander.set_pin_output(pin, high))
                .map_err(|e| BringUpError::Ioe(pin, e))?;
        }
        Delay::new().delay_millis(10);

        let tx = i2s(i2s0, dma_ch0)?
            .with_mclk(mclk)
            .i2s_tx
            .with_bclk(bclk)
            .with_ws(ws)
            .with_dout(dout)
            .build();
        let mut buffer = dma_tx_buffer!(TONE_BYTES).map_err(BringUpError::DmaBuffer)?;
        fill_tone(buffer.as_mut_slice(), 440, 440);

        probe_codec(i2c)?;
        configure_codec(i2c)?;
        ioe::M5Ioe::new(&mut *i2c, ioe::ADDRESS)
            .set_pin_output(ioe::PYB_SPK_EN, true)
            .map_err(|e| BringUpError::Ioe(ioe::PYB_SPK_EN, e))?;

        let transfer = tx
            .write(buffer)
            .map_err(|(e, _, _)| BringUpError::I2sTransfer(e))?;
        let start = Instant::now();
        while !transfer.is_done() {
            if start.elapsed() >= Duration::from_millis(2 * TONE_MILLIS as u64) {
                transfer.stop();
                return Err(BringUpError::Timeout);
            }
            Delay::new().delay_millis(1);
        }
        transfer.wait().0.map_err(BringUpError::DmaTransfer)
    })();

    // Disable the amplifier first. Preserve the original diagnostic failure
    // and report any additional shutdown failures independently.
    let mut expander = ioe::M5Ioe::new(i2c, ioe::ADDRESS);
    for pin in [ioe::PYB_SPK_EN, ioe::PYB_AU_EN] {
        if let Err(error) = expander.set_pin_output(pin, false) {
            crate::println!("Retrying audio shutdown on IO{} ({:?})", pin, error);
            if let Err(retry) = expander.set_pin_output(pin, false) {
                crate::println!("IO{} may still be powered ({:?})", pin, retry);
            }
            result = result.and(Err(BringUpError::Ioe(pin, error)));
        }
    }
    result
}

pub fn probe_codec(i2c: &mut impl I2c<Error = BusError>) -> Result<(), BringUpError> {
    let mut id = [0; 2];
    for (register, byte) in [0xFD, 0xFE].into_iter().zip(&mut id) {
        i2c.write_read(CODEC_ADDRESS, &[register], core::slice::from_mut(byte))
            .map_err(BringUpError::Bus)?;
    }
    if id != [0x83, 0x11] {
        return Err(BringUpError::ChipId(u16::from_be_bytes(id)));
    }
    Ok(())
}

#[cfg(feature = "diagnostics")]
fn configure_codec(i2c: &mut impl I2c<Error = BusError>) -> Result<(), BringUpError> {
    let codec = Es8311::new(CODEC_ADDRESS);
    let clock = ClockConfig {
        mclk_inverted: false,
        sclk_inverted: false,
        mclk_from_mclk_pin: true,
        mclk_frequency: 256 * SAMPLE_RATE,
        sample_frequency: SAMPLE_RATE,
    };
    codec
        .init(
            i2c,
            &clock,
            Resolution::Bits16,
            Resolution::Bits16,
            &mut Delay::new(),
        )
        .map_err(BringUpError::Codec)?;
    codec
        .volume_set(i2c, 75, None)
        .map_err(BringUpError::Codec)?;
    codec.mute(i2c, false).map_err(BringUpError::Codec)
}
