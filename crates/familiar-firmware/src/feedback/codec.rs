//! Control the shared ES8311 rail and clock pins. Each I²C step runs on a
//! separate input pass. Streaming samples uses no I²C.

use crate::println;
use embedded_hal::i2c::I2c;
use es8311::{Es8311, MicGain};
use esp_hal::gpio::{Level, Output, OutputConfig, OutputSignal, interconnect::PeripheralOutput};
use esp_hal::i2c::master::Error as BusError;
use esp_hal::peripherals::{DMA_CH0, GPIO15, GPIO16, GPIO17, GPIO18, GPIO21, I2S0};
use esp_hal::time::{Duration, Instant};
use familiar_app::{Session, Species, Speech};
use familiar_drivers::{audio::SAMPLE_RATE, ioe};

use super::stream::{Channels, Transfer};
use super::{Controls, Cue, Input};
use crate::audio_bringup::{BringUpError as Error, CODEC_ADDRESS, i2s, probe_codec};

pub(super) enum Request {
    Play(Species, Cue),
    Speak(Speech),
    Listen(Input),
}

impl Request {
    fn enabled(&self, controls: Controls) -> bool {
        match self {
            Self::Listen(input) => controls.input == Some(*input),
            Self::Speak(speech) => controls.speech == Some(speech.id),
            Self::Play(..) => {
                controls.audio && controls.input.is_none() && controls.speech.is_none()
            }
        }
    }

    fn measuring(&self) -> bool {
        matches!(self, Self::Listen(_))
    }
}

struct Pins {
    i2s: I2S0<'static>,
    dma: DMA_CH0<'static>,
    data: (GPIO21<'static>, GPIO16<'static>),
}

impl Pins {
    fn open(self) -> Result<Channels, Error> {
        let port = i2s(self.i2s, self.dma)?;
        Ok(Channels::new(
            port.i2s_tx.with_dout(self.data.0).build(),
            port.i2s_rx.with_din(self.data.1).build(),
        ))
    }
}

enum Phase {
    Cold(Pins),
    Off,
    Powering(Instant, Request),
    Resetting(Instant, Request),
    Clocked(Request),
    Running(Transfer, Request),
    Shutdown,
    Unavailable,
}

pub(super) struct Codec {
    phase: Phase,
    channels: Option<Channels>,
    mclk: Output<'static>,
    bclk: Output<'static>,
    ws: Output<'static>,
}

impl Codec {
    pub fn new(
        i2s: I2S0<'static>,
        dma: DMA_CH0<'static>,
        mclk: GPIO18<'static>,
        bclk: GPIO17<'static>,
        ws: GPIO15<'static>,
        data: (GPIO21<'static>, GPIO16<'static>),
    ) -> Self {
        Self {
            phase: Phase::Cold(Pins { i2s, dma, data }),
            channels: None,
            mclk: Output::new(mclk, Level::Low, OutputConfig::default()),
            bclk: Output::new(bclk, Level::Low, OutputConfig::default()),
            ws: Output::new(ws, Level::Low, OutputConfig::default()),
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Cold(_) | Phase::Off | Phase::Unavailable)
    }

    /// Finish or cancel transfers before attempting any bus operation. Even
    /// a failed I²C clock switch must not leave input samples in memory.
    pub fn poll(&mut self, controls: Controls, session: &mut Session) {
        match &mut self.phase {
            Phase::Running(transfer, request) => {
                let enabled = request.enabled(controls);
                if enabled && !transfer.poll(request, session) {
                    return;
                }
                if let Phase::Running(transfer, _) =
                    core::mem::replace(&mut self.phase, Phase::Shutdown)
                {
                    self.channels = Some(transfer.stop(enabled, session));
                }
            }
            Phase::Powering(_, request)
            | Phase::Resetting(_, request)
            | Phase::Clocked(request)
                if !request.enabled(controls) =>
            {
                self.phase = Phase::Shutdown
            }
            _ => {}
        }
    }

    pub fn needs_service(&self, now: Instant) -> bool {
        match &self.phase {
            Phase::Cold(_) | Phase::Off | Phase::Running(..) | Phase::Unavailable => false,
            Phase::Powering(at, _) | Phase::Resetting(at, _) => now >= *at,
            Phase::Clocked(_) | Phase::Shutdown => true,
        }
    }

    pub fn update(&mut self, bus: &mut impl I2c<Error = BusError>, request: Option<Request>) {
        if request.is_none() && !self.needs_service(Instant::now()) {
            return;
        }
        // Default to shutting down on errors. Attempt both writes even if
        // the first one fails and retry on the next input pass as needed.
        let phase = core::mem::replace(&mut self.phase, Phase::Shutdown);
        let result = self.advance(bus, phase, request);
        if matches!(self.phase, Phase::Shutdown) {
            let amp = power(bus, ioe::PYB_SPK_EN, false);
            let rail = power(bus, ioe::PYB_AU_EN, false);
            for pin in [&self.mclk, &self.bclk, &self.ws] {
                pin.disconnect_from_peripheral_output();
            }
            if amp.is_ok() && rail.is_ok() {
                self.phase = if self.channels.is_some() {
                    Phase::Off
                } else {
                    Phase::Unavailable
                };
                #[cfg(feature = "voice-test")]
                println!("Feedback amplifier and codec off");
            }
        }
        if let Err(error) = result {
            println!("Audio unavailable: {error}");
        }
    }

    fn advance(
        &mut self,
        bus: &mut impl I2c<Error = BusError>,
        phase: Phase,
        request: Option<Request>,
    ) -> Result<(), Error> {
        match phase {
            Phase::Cold(_) | Phase::Off => {
                let Some(request) = request else {
                    return Ok(());
                };
                if let Phase::Cold(pins) = phase {
                    self.channels = Some(pins.open()?);
                }
                if let Some(channels) = &mut self.channels {
                    channels.prepare(&request);
                }
                self.connect_clocks(request.measuring());
                power(bus, ioe::PYB_AU_EN, true)?;
                self.phase = Phase::Powering(Instant::now() + Duration::from_millis(10), request);
            }
            Phase::Powering(_, request) => {
                probe_codec(bus)?;
                write(bus, 0x00, 0x1f)?;
                self.phase = Phase::Resetting(Instant::now() + Duration::from_millis(20), request);
            }
            Phase::Resetting(_, request) => {
                configure_clocks(bus)?;
                self.phase = Phase::Clocked(request);
            }
            Phase::Clocked(request) => {
                configure_codec(bus, request.measuring())?;
                if !request.measuring() {
                    power(bus, ioe::PYB_SPK_EN, true)?;
                }
                if let Some(channels) = self.channels.take() {
                    let transfer = channels.start(&request, &mut self.channels)?;
                    self.phase = Phase::Running(transfer, request);
                }
            }
            Phase::Shutdown | Phase::Unavailable | Phase::Running(..) => self.phase = phase,
        }
        Ok(())
    }

    // The board shares G17 and G15. Only the active I²S direction drives
    // its clocks. Change the GPIO matrix while the codec is powered down.
    fn connect_clocks(&self, measuring: bool) {
        use OutputSignal::{I2S0_MCLK, I2S0I_BCK, I2S0I_WS, I2S0O_BCK, I2S0O_WS};
        I2S0_MCLK.connect_to(&self.mclk);
        let (bit, word) = if measuring {
            (I2S0I_BCK, I2S0I_WS)
        } else {
            (I2S0O_BCK, I2S0O_WS)
        };
        bit.connect_to(&self.bclk);
        word.connect_to(&self.ws);
    }
}

fn power(bus: &mut impl I2c<Error = BusError>, pin: u8, on: bool) -> Result<(), Error> {
    ioe::M5Ioe::new(bus, ioe::ADDRESS)
        .set_pin_output(pin, on)
        .map_err(|e| Error::Ioe(pin, e))
}

fn write(bus: &mut impl I2c<Error = BusError>, register: u8, value: u8) -> Result<(), Error> {
    bus.write(CODEC_ADDRESS, &[register, value])
        .map_err(Error::Bus)
}

// ES8311::init waits 20 ms after reset. Split that sequence across refreshes
// and use the driver's divider table for the 256× external master clock.
fn configure_clocks(bus: &mut impl I2c<Error = BusError>) -> Result<(), Error> {
    write(bus, 0x00, 0x00)?; // Release reset.
    write(bus, 0x00, 0x80)?; // Power up as an I²S slave.
    write(bus, 0x01, 0x3f)?; // External MCLK, internal clocks enabled.
    Es8311::new(CODEC_ADDRESS)
        .sample_frequency_config(bus, 256 * SAMPLE_RATE, SAMPLE_RATE)
        .map_err(Error::Codec)
}

fn configure_codec(bus: &mut impl I2c<Error = BusError>, measuring: bool) -> Result<(), Error> {
    // 16-bit Philips I²S followed by the ES8311 analogue startup sequence.
    for (register, value) in [
        (0x09, 0x0c),
        (0x0a, 0x0c),
        (0x0d, 0x01),
        (0x0e, 0x02),
        (0x12, 0x00),
        (0x13, 0x10),
        (0x1c, 0x6a),
        (0x37, 0x08),
    ] {
        write(bus, register, value)?;
    }
    let codec = Es8311::new(CODEC_ADDRESS);
    if measuring {
        codec.mute(bus, true).map_err(Error::Codec)?;
        codec.microphone_config(bus, false).map_err(Error::Codec)?;
        codec
            .microphone_gain_set(bus, MicGain::Gain18dB)
            .map_err(Error::Codec)
    } else {
        codec.volume_set(bus, 65, None).map_err(Error::Codec)?;
        codec.mute(bus, false).map_err(Error::Codec)
    }
}
