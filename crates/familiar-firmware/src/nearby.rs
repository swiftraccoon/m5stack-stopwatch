//! The player chooses one link at a time. Release its controller before
//! entering another mode. The scheduler starts only on the first request.

use core::task::Poll;

use crate::println;
use esp_hal::{
    peripherals::{FROM_CPU_INTR0, TIMG0, WIFI},
    ram,
    rng::Rng,
    timer::timg::TimerGroup,
};
use esp_radio::{
    esp_now::{BROADCAST_ADDRESS, EspNowError, PollingEspNow},
    wifi::{ControllerConfig, WifiController},
};
use familiar_app::{Link, Session};
use familiar_core::Pet;
use familiar_social::{
    nearby::Gift,
    verification::{Exchange, Identity, Step, Transport, VerifiedVisit},
};

#[cfg(familiar_production)]
pub(crate) mod enrollment;
#[cfg(feature = "wireless-test")]
mod probe;
mod search;
use search::{Radio, Search};

const CHANNEL: u8 = 6;

pub enum Event {
    Met(VerifiedVisit),
    Rejected,
    Unavailable,
}

pub struct Nearby {
    wifi: WIFI<'static>,
    scheduler: Option<(TIMG0<'static>, FROM_CPU_INTR0<'static>)>,
    active: Option<Search<PollingEspNow>>,
    requested: bool,
    #[cfg(familiar_production)]
    enrollment: Option<enrollment::Enrollment>,
    #[cfg(feature = "bluetooth")]
    bluetooth: crate::bluetooth::Bluetooth,
    #[cfg(feature = "lan")]
    phone: Option<crate::lan::Lan>,
}

impl Nearby {
    pub fn new(
        wifi: WIFI<'static>,
        timer: TIMG0<'static>,
        interrupt: FROM_CPU_INTR0<'static>,
        #[cfg(familiar_production)] enrollment: Option<enrollment::Enrollment>,
        #[cfg(feature = "bluetooth")] bt: esp_hal::peripherals::BT<'static>,
    ) -> Self {
        Self {
            wifi,
            scheduler: Some((timer, interrupt)),
            active: None,
            requested: false,
            #[cfg(familiar_production)]
            enrollment,
            #[cfg(feature = "bluetooth")]
            bluetooth: crate::bluetooth::Bluetooth::new(bt),
            #[cfg(feature = "lan")]
            phone: None,
        }
    }

    #[cfg(feature = "rest-test")]
    pub fn probe(&mut self, now: u64, pet: &Pet) {
        // Reopen after teardown. No visit frames go out over the air.
        self.start_scheduler();
        for _ in 0..2 {
            let search = Search::open(self.wifi.reborrow(), now, pet, None);
            println!(
                "Radio probe {}, free {} bytes",
                search.is_some(),
                esp_alloc::HEAP.free()
            );
            #[cfg(feature = "wireless-test")]
            if search.is_some() {
                probe::paired(pet);
            }
            drop(search);
            println!("Radio released, free {} bytes", esp_alloc::HEAP.free());
        }
        #[cfg(feature = "bluetooth")]
        self.bluetooth.probe();
        #[cfg(feature = "wireless-test")]
        for _ in 0..5 {
            let mut phone = crate::lan::Lan::open(self.wifi.reborrow(), now);
            let started = phone.as_mut().is_some_and(|p| p.poll(now, pet).is_none());
            println!(
                "Phone network ready {started}, free {} bytes",
                esp_alloc::HEAP.free()
            );
            drop(phone);
            println!(
                "Phone network released, free {} bytes",
                esp_alloc::HEAP.free()
            );
        }
    }

    pub fn scheduler_started(&self) -> bool {
        self.scheduler.is_none()
    }

    fn start_scheduler(&mut self) {
        // Reuse the memory released by the second-stage bootloader.
        if let Some((timer, interrupt)) = self.scheduler.take() {
            esp_alloc::heap_allocator!(#[ram(reclaimed)] size: 72 * 1024);
            esp_rtos::start(TimerGroup::new(timer).timer0, interrupt);
        }
    }

    /// Call on every update, including when leaving the playdate screen.
    /// A held request cannot restart the radio after timeout or failure.
    pub fn update(&mut self, now: u64, session: &mut Session) {
        let link = session.link();
        if link != Some(Link::Playdate) {
            self.stop();
            self.requested = false;
        }
        #[cfg(feature = "lan")]
        if link != Some(Link::Phone) && self.phone.take().is_some() {
            #[cfg(feature = "wireless-test")]
            println!("Phone screen closed, free {} bytes", esp_alloc::HEAP.free());
        }
        #[cfg(feature = "bluetooth")]
        if link != Some(Link::Bluetooth) {
            self.bluetooth.update(now, false, session.pet(), None);
        }
        let Some(link) = link else {
            return;
        };
        self.start_scheduler();
        let event = match link {
            Link::Playdate => self.playdate(now, session.pet(), session.offering()),
            #[cfg(feature = "bluetooth")]
            Link::Bluetooth => self
                .bluetooth
                .update(now, true, session.pet(), session.offering()),
            #[cfg(feature = "lan")]
            Link::Phone => {
                use crate::lan::{Event, Lan};
                if self.phone.is_none() {
                    let Some(phone) = Lan::open(self.wifi.reborrow(), now) else {
                        session.nearby_failed();
                        return;
                    };
                    session.phone_ready(phone.suffix(), phone.code());
                    self.phone = Some(phone);
                }
                match self.phone.as_mut().and_then(|p| p.poll(now, session.pet())) {
                    Some(Event::Cheer) => session.cheer(),
                    Some(Event::Expired | Event::Unavailable) => {
                        self.phone = None;
                        session.nearby_failed();
                    }
                    None => {}
                }
                None
            }
            #[cfg(not(all(feature = "bluetooth", feature = "lan")))]
            _ => Some(Event::Unavailable),
        };
        match event {
            Some(Event::Met(visit)) => session.verified_visit(visit),
            Some(Event::Rejected) => session.verification_failed(),
            Some(Event::Unavailable) => session.nearby_failed(),
            None => {}
        }
    }

    fn playdate(&mut self, now: u64, pet: &Pet, gift: Option<Gift>) -> Option<Event> {
        if !self.requested {
            self.requested = true;
            self.active = Search::open(
                self.wifi.reborrow(),
                now,
                pet,
                gift,
                #[cfg(familiar_production)]
                self.enrollment.as_mut(),
            );
            if self.active.is_none() {
                return Some(Event::Unavailable);
            }
            println!("Playdate search on channel {CHANNEL}");
            // Start the first send with a fresh clock sample after Wi-Fi setup.
            return None;
        }
        let active = self.active.as_mut()?;
        match active.poll(now) {
            Ok(Step::Met(visit)) => {
                self.stop();
                Some(Event::Met(visit))
            }
            Ok(Step::Rejected) => {
                self.stop();
                Some(Event::Rejected)
            }
            Ok(Step::Expired) => {
                self.stop();
                None
            }
            Ok(_) => None,
            Err(error) => {
                println!("Playdate send failed: {error:?}");
                self.stop();
                Some(Event::Unavailable)
            }
        }
    }

    fn stop(&mut self) {
        if self.active.take().is_some() {
            println!("Playdate radio off");
        }
    }
}

impl Search<PollingEspNow> {
    fn open(
        wifi: WIFI<'_>,
        now: u64,
        pet: &Pet,
        gift: Option<Gift>,
        #[cfg(familiar_production)] enrollment: Option<&mut enrollment::Enrollment>,
    ) -> Option<Self> {
        // A handful of short frames per second need little buffering.
        let config = ControllerConfig::default()
            .with_static_rx_buf_num(4)
            .with_dynamic_rx_buf_num(8)
            .with_dynamic_tx_buf_num(8)
            .with_ampdu_rx_enable(false)
            .with_ampdu_tx_enable(false);
        let controller = WifiController::new(wifi, config)
            .inspect_err(|error| println!("Playdate Wi-Fi unavailable: {error:?}"))
            .ok()?;
        // EspNow keeps the driver running independently of the controller.
        // Dropping this last handle stops Wi-Fi and releases the radio.
        let radio = controller.esp_now();
        radio
            .set_channel(CHANNEL)
            .inspect_err(|error| println!("Playdate channel unavailable: {error:?}"))
            .ok()?;
        #[cfg(familiar_production)]
        let exchange = exchange(now, pet, gift, Transport::EspNow, enrollment?.identity()?)?;
        #[cfg(not(familiar_production))]
        let exchange = development_exchange(now, pet, gift, Transport::EspNow)?;
        Some(Self::new(PollingEspNow::new(radio), exchange))
    }
}

fn build_digest() -> [u8; 32] {
    // espflash fills this field after linking. Read the installed descriptor.
    #[cfg(not(familiar_production))]
    use crate::ESP_APP_DESC;
    #[cfg(familiar_production)]
    use crate::production::ESP_APP_DESC;
    *core::hint::black_box(&ESP_APP_DESC).app_elf_sha256()
}

// Both paths call this only after starting Wi-Fi or Bluetooth for RNG entropy.
fn exchange(
    now: u64,
    pet: &Pet,
    gift: Option<Gift>,
    transport: Transport,
    identity: Identity,
) -> Option<Exchange> {
    let mut challenge = [0; 16];
    Rng::new().read(&mut challenge);
    Exchange::new(
        now,
        identity,
        transport,
        challenge,
        pet.species,
        pet.temperament,
        gift,
    )
}

#[cfg(not(familiar_production))]
pub(crate) fn development_exchange(
    now: u64,
    pet: &Pet,
    gift: Option<Gift>,
    transport: Transport,
) -> Option<Exchange> {
    let mut seed = zeroize::Zeroizing::new([0; 32]);
    Rng::new().read(&mut *seed);
    let identity = Identity::development(build_digest(), &seed)?;
    exchange(now, pet, gift, transport, identity)
}

impl Radio for PollingEspNow {
    type Error = EspNowError;

    fn send_status(&mut self) -> Poll<Result<(), EspNowError>> {
        self.poll_send()
    }

    fn broadcast(&mut self, bytes: &[u8]) -> Result<(), EspNowError> {
        self.send(&BROADCAST_ADDRESS, bytes)
    }

    fn receive_one(&mut self, now: u64, exchange: &mut Exchange) -> bool {
        let Some(frame) = self.receive() else {
            return false;
        };
        if frame.info.dst_address == BROADCAST_ADDRESS {
            exchange.receive(now, frame.info.src_address, frame.data());
        }
        true
    }
}
