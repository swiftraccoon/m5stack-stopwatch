//! A short, player-requested BLE gift swap. Both watches advertise the current
//! handshake phase and listen for the other watch's nonconnectable beacon.

use crate::println;
use esp_hal::{peripherals::BT, time::Instant};
use familiar_core::Pet;
use familiar_social::{
    nearby::Gift,
    verification::{Step, Transport, fragments::Swap},
};

use crate::nearby::{Event, development_exchange};
use controller::{Controller, Error};

mod controller;

pub struct Bluetooth {
    device: BT<'static>,
    active: Option<Search>,
    requested: bool,
}

impl Bluetooth {
    pub fn new(device: BT<'static>) -> Self {
        Self {
            device,
            active: None,
            requested: false,
        }
    }

    /// The scheduler must be running and Wi-Fi stopped before a request.
    /// A held request cannot restart a failed, expired or completed swap.
    pub fn update(
        &mut self,
        now: u64,
        requested: bool,
        pet: &Pet,
        gift: Option<Gift>,
    ) -> Option<Event> {
        let entering = requested && !self.requested;
        self.requested = requested;
        let Some(gift) = gift.filter(|_| requested && !pet.asleep && pet.alive) else {
            self.stop();
            return None;
        };
        if entering {
            match self.start(now, pet, gift) {
                Ok(()) => println!("BLE gift swap started"),
                Err(error) => {
                    println!("BLE gift swap unavailable {error:?}");
                    return Some(Event::Unavailable);
                }
            }
        }
        let swap = self.active.as_mut()?;
        let result = match swap.poll(now) {
            Ok(Step::Met(visit)) => Some(Event::Met(visit)),
            Ok(Step::Rejected) => Some(Event::Rejected),
            Ok(Step::Expired) => None,
            Ok(Step::Wait | Step::Send) => return None,
            Err(error) => {
                println!("BLE gift swap interrupted {error:?}");
                Some(Event::Unavailable)
            }
        };
        self.stop();
        result
    }

    fn start(&mut self, now: u64, pet: &Pet, gift: Gift) -> Result<(), Error> {
        // BleConnector consumes BT and does not return it on drop.
        // SAFETY: This struct owns the original token. A clone only exists
        // inside this one swap. All other access requires &mut self and a
        // vacant slot. On failure the temporary controller drops here.
        assert!(self.active.is_none());
        let radio = Controller::listen(unsafe { self.device.clone_unchecked() })?;
        let swap = development_exchange(now, pet, Some(gift), Transport::Bluetooth)
            .and_then(Swap::new)
            .ok_or(Error::Token)?;
        self.active = Some(Search { radio, swap });
        Ok(())
    }

    fn stop(&mut self) {
        if self.active.take().is_some() {
            println!("BLE gift radio released");
        }
    }

    /// Check repeated setup and teardown without ever enabling advertising.
    #[cfg(feature = "rest-test")]
    pub fn probe(&mut self) {
        assert!(self.active.is_none());
        for _ in 0..2 {
            let probe = Controller::listen(self.device.reborrow());
            // Let several scan windows elapse without draining the HCI queue.
            if probe.is_ok() {
                esp_hal::delay::Delay::new().delay_millis(250);
            }
            let heap = esp_alloc::HEAP.stats();
            let free = heap.size.saturating_sub(heap.current_usage);
            let floor = heap.size.saturating_sub(heap.max_usage);
            let status = probe.map(drop);
            println!("BLE receive probe {status:?}, free {free} bytes, heap floor {floor} bytes");
            println!("BLE released, free {} bytes", esp_alloc::HEAP.free());
        }
    }
}

struct Search {
    radio: Controller<'static>,
    swap: Swap,
}

impl Search {
    fn poll(&mut self, now: u64) -> Result<Step, Error> {
        // Bound report parsing and signature work independently per update.
        let mut packet = [0; 259];
        for _ in 0..32 {
            let Some(event) = self.radio.next(&mut packet)? else {
                break;
            };
            self.swap.receive(event);
        }
        let step = self.swap.poll(now);
        // Keep rotating fragments even while the protocol waits for a reply.
        // Sample after verification so signing cannot shorten the next slot.
        let clock = Instant::now().duration_since_epoch().as_millis();
        if matches!(step, Step::Wait | Step::Send)
            && let Some(data) = self.swap.advertise(clock)
        {
            self.radio.advertise(data, &mut self.swap)?;
        }
        Ok(step)
    }
}
