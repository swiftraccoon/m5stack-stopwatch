//! A finite I²S descriptor chain. Feed consumed blocks back to the end while
//! there is more speech. If the main loop stalls, DMA drains and stops.

use crate::println;
use esp_hal::Blocking;
use esp_hal::dma::aligned::{DmaAlignedMut, InternalMemory};
use esp_hal::dma::{DmaDescriptor, DmaRxBuf, DmaRxStreamBuf, DmaTxStreamBuf};
use esp_hal::i2s::master::{I2sRx, I2sRxDmaTransfer, I2sTx, I2sTxDmaTransfer};
use esp_hal::time::{Duration, Instant};
use familiar_app::Session;
use familiar_drivers::audio::{
    BLOCK_BYTES, BLOCK_MS, BUFFER_BLOCKS, FRAME_BYTES, TRICK_BLOCKS, TRICK_MS, fill_speech,
    peak_percent, rhythm_block, speech_bytes,
};
use static_cell::ConstStaticCell;

use super::codec::Request;
use super::{Input, sound};
use crate::audio_bringup::BringUpError as Error;

const BUFFER_BYTES: usize = BUFFER_BLOCKS * BLOCK_BYTES;
const CUE_BYTES: usize = 4 * BLOCK_BYTES;
const _: () = assert!(BLOCK_BYTES <= 4092 && CUE_BYTES.is_multiple_of(6 * FRAME_BYTES));

type Tx = I2sTx<'static, Blocking>;
type Rx = I2sRx<'static, Blocking>;
type Playback = I2sTxDmaTransfer<'static, Blocking, DmaTxStreamBuf>;
type Capture = I2sRxDmaTransfer<'static, Blocking, DmaRxBuf>;
type Recording = I2sRxDmaTransfer<'static, Blocking, DmaRxStreamBuf>;
type Buffer = (
    DmaAlignedMut<'static, [DmaDescriptor]>,
    DmaAlignedMut<'static, [u8]>,
);

pub(super) struct Channels {
    tx: Tx,
    rx: Rx,
    buffer: Buffer,
}

impl Channels {
    pub fn new(tx: Tx, rx: Rx) -> Self {
        static DESCRIPTORS: ConstStaticCell<InternalMemory<[DmaDescriptor; BUFFER_BLOCKS]>> =
            ConstStaticCell::new(InternalMemory::new([DmaDescriptor::EMPTY; BUFFER_BLOCKS]));
        static DATA: ConstStaticCell<InternalMemory<[u8; BUFFER_BYTES]>> =
            ConstStaticCell::new(InternalMemory::new([0; BUFFER_BYTES]));
        let buffer = (
            DESCRIPTORS.take().get_mut().unsize(),
            DATA.take().get_mut().unsize(),
        );
        Self { tx, rx, buffer }
    }

    /// Prime DMA before starting the codec power sequence. This keeps
    /// rendering the initial 240 ms of speech off the I²C configuration pass.
    pub fn prepare(&mut self, request: &Request) {
        let data = &mut self.buffer.1;
        match request {
            Request::Listen(_) => data.fill(0),
            Request::Play(species, cue) => {
                sound::synthesize(&mut data[..CUE_BYTES], *species, *cue)
            }
            Request::Speak(speech) => {
                fill_speech(data, 0, speech.duration_ms, |index| speech.sample(index));
            }
        }
    }

    pub fn start(self, request: &Request, recover: &mut Option<Self>) -> Result<Transfer, Error> {
        let Self {
            tx,
            rx,
            buffer: (descriptors, data),
        } = self;
        match request {
            Request::Listen(Input::Blow) => {
                let mut buffer = DmaRxBuf::new(descriptors, data).map_err(Error::DmaBuffer)?;
                buffer.set_length(CUE_BYTES);
                let transfer = match rx.read(buffer) {
                    Ok(transfer) => transfer,
                    Err((error, rx, buffer)) => {
                        *recover = Some(Self {
                            tx,
                            rx,
                            buffer: buffer.split(),
                        });
                        return Err(Error::I2sTransfer(error));
                    }
                };
                Ok(Transfer::Measuring {
                    transfer,
                    tx,
                    start: Instant::now(),
                })
            }
            Request::Listen(Input::Trick(_)) => {
                let buffer = DmaRxStreamBuf::new(descriptors, data).map_err(Error::DmaBuffer)?;
                let transfer = match rx.read(buffer) {
                    Ok(transfer) => transfer,
                    Err((error, rx, buffer)) => {
                        *recover = Some(Self {
                            tx,
                            rx,
                            buffer: buffer.split(),
                        });
                        return Err(Error::I2sTransfer(error));
                    }
                };
                Ok(Transfer::Recording {
                    transfer,
                    tx,
                    start: Instant::now(),
                    blocks: 0,
                })
            }
            Request::Play(..) | Request::Speak(_) => {
                let mut buffer =
                    DmaTxStreamBuf::new(descriptors, data).map_err(Error::DmaBuffer)?;
                let bytes = match request {
                    Request::Speak(speech) => speech_bytes(speech.duration_ms),
                    _ => CUE_BYTES,
                };
                let queued = buffer.push_with(|data| data.len().min(bytes));
                let transfer = match tx.write(buffer) {
                    Ok(transfer) => transfer,
                    Err((error, tx, buffer)) => {
                        *recover = Some(Self {
                            tx,
                            rx,
                            buffer: buffer.split(),
                        });
                        return Err(Error::I2sTransfer(error));
                    }
                };
                let start = Instant::now();
                #[cfg(feature = "voice-test")]
                if let Request::Speak(speech) = request {
                    println!(
                        "Voice {} DMA start {} ms, {} bytes primed",
                        speech.id, speech.duration_ms, queued
                    );
                }
                Ok(Transfer::Playing {
                    transfer,
                    rx,
                    start,
                    queued,
                    bytes,
                })
            }
        }
    }
}

pub(super) enum Transfer {
    Playing {
        transfer: Playback,
        rx: Rx,
        start: Instant,
        queued: usize,
        bytes: usize,
    },
    Measuring {
        transfer: Capture,
        tx: Tx,
        start: Instant,
    },
    Recording {
        transfer: Recording,
        tx: Tx,
        start: Instant,
        blocks: usize,
    },
}

impl Transfer {
    /// Run before switching I²C clocks. Cancellation and clearing the input
    /// buffer must still work when the bus is unavailable.
    pub fn poll(&mut self, request: &Request, session: &mut Session) -> bool {
        match self {
            Self::Measuring {
                transfer, start, ..
            } => {
                // The S3 RX EOF counter can outlast a single short descriptor.
                transfer.is_done()
                    || start.elapsed() >= Duration::from_millis((4 * BLOCK_MS) as u64)
            }
            Self::Recording {
                transfer,
                start,
                blocks,
                ..
            } => {
                while let Some(block) = rhythm_block(*blocks, transfer.peek()) {
                    session.record(block.samples);
                    if block.recycle {
                        transfer.consume(BLOCK_BYTES);
                    }
                    *blocks += 1;
                }
                *blocks == TRICK_BLOCKS
                    || transfer.is_done()
                    || start.elapsed() >= Duration::from_millis((TRICK_MS + 120) as u64)
            }
            Self::Playing {
                transfer,
                start,
                queued,
                bytes,
                ..
            } => {
                let timeout_ms = *bytes / BLOCK_BYTES * BLOCK_MS + 120;
                if transfer.is_done() || start.elapsed() >= Duration::from_millis(timeout_ms as u64)
                {
                    return true;
                }
                if let Request::Speak(speech) = request {
                    // Two contiguous slices cover a wrap. Never spin waiting
                    // for hardware to hand back another descriptor.
                    for _ in 0..2 {
                        if *queued == *bytes {
                            break;
                        }
                        let written = transfer.push_with(|data| {
                            fill_speech(data, *queued, speech.duration_ms, |index| {
                                speech.sample(index)
                            })
                        });
                        if written == 0 {
                            break;
                        }
                        *queued += written;
                    }
                }
                false
            }
        }
    }

    pub fn stop(self, enabled: bool, session: &mut Session) -> Channels {
        match self {
            Self::Measuring { transfer, tx, .. } => {
                let (rx, mut buffer) = transfer.stop();
                if enabled {
                    session.hear(peak_percent(&buffer.as_slice()[..CUE_BYTES]));
                }
                buffer.as_mut_slice().fill(0);
                core::hint::black_box(buffer.as_slice());
                Channels {
                    tx,
                    rx,
                    buffer: buffer.split(),
                }
            }
            Self::Recording {
                transfer,
                tx,
                blocks,
                ..
            } => {
                let (rx, buffer) = transfer.stop();
                let mut buffer = buffer.split();
                buffer.1.fill(0);
                core::hint::black_box(&buffer.1);
                if enabled {
                    session.finish_recording(blocks == TRICK_BLOCKS);
                }
                #[cfg(feature = "voice-test")]
                println!("Trick capture stopped after {blocks} blocks, enabled {enabled}");
                Channels { tx, rx, buffer }
            }
            Self::Playing {
                transfer,
                rx,
                start: _start,
                queued,
                bytes,
            } => {
                let (tx, buffer) = if enabled && transfer.is_done() {
                    let (result, tx, buffer) = transfer.wait();
                    if let Err(error) = result {
                        println!("Audio unavailable: {}", Error::DmaTransfer(error));
                    } else if queued != bytes {
                        println!("Audio underrun after {queued}/{bytes} bytes");
                    } else {
                        #[cfg(feature = "rest-test")]
                        if bytes == CUE_BYTES {
                            println!("Feedback chirp DMA complete");
                        }
                        #[cfg(feature = "voice-test")]
                        println!(
                            "Feedback DMA complete {} bytes in {} ms",
                            bytes,
                            _start.elapsed().as_millis()
                        );
                    }
                    (tx, buffer)
                } else {
                    if enabled {
                        println!("Audio unavailable: {}", Error::Timeout);
                    }
                    #[cfg(feature = "voice-test")]
                    if !enabled {
                        println!(
                            "Feedback DMA cancelled at {} ms",
                            _start.elapsed().as_millis()
                        );
                    }
                    transfer.stop()
                };
                Channels {
                    tx,
                    rx,
                    buffer: buffer.split(),
                }
            }
        }
    }
}
