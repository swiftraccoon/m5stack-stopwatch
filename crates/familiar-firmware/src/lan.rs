//! A single phone can join the watch for two minutes. The AP is local only.
//! Drop the session on cancellation, sleep, reserve or a change of radio mode.

use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::wifi::{
    self, AuthenticationMethodConfig, Config, ControllerConfig, WifiController, WifiGuard,
    ap::AccessPointConfig,
};
use familiar_core::Pet;
use smoltcp::{
    phy::{self, Device, DeviceCapabilities, Medium},
    time::Instant,
};

pub use familiar_social::cheer::network::Event;
use familiar_social::cheer::{Passphrase, network::Network, ssid};

pub struct Lan {
    code: Passphrase,
    suffix: u16,
    access_point: Option<AccessPoint>,
}

struct AccessPoint {
    network: Network,
    device: DevicePort,
    // The interface owns a singleton slot. Drop it before stopping Wi-Fi.
    _guard: WifiGuard,
}

impl Lan {
    pub fn open(wifi: WIFI<'_>, now: u64) -> Option<Self> {
        let config = ControllerConfig::default()
            .with_static_rx_buf_num(4)
            .with_dynamic_rx_buf_num(8)
            .with_dynamic_tx_buf_num(8)
            .with_ampdu_rx_enable(false)
            .with_ampdu_tx_enable(false);
        // Start with the default, unattached station. This starts the radio
        // entropy source without ever advertising an open network.
        let mut controller = WifiController::new(wifi, config).ok()?;
        let rng = Rng::new();
        let suffix = 1000 + (rng.random() % 9000) as u16;
        let mut random = [0; 16];
        rng.read(&mut random);
        let code = Passphrase::from_random(random);
        let name = ssid(suffix);
        let ap = AccessPointConfig::default()
            .with_ssid(name.as_slice().try_into().ok()?)
            .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
                code.as_str().as_bytes().try_into().ok()?,
            ))
            .with_max_connections(1)
            .with_channel(6);
        controller.set_config(&Config::AccessPoint(ap)).ok()?;
        let mut device = DevicePort(wifi::Interface::try_access_point()?);
        let mac = device.0.mac_address();
        let network = Network::new(&mut device, now, mac, rng.random())?;
        Some(Self {
            code,
            suffix,
            access_point: Some(AccessPoint {
                network,
                device,
                _guard: controller.into_guard(),
            }),
        })
    }

    pub fn suffix(&self) -> u16 {
        self.suffix
    }

    pub fn code(&self) -> Passphrase {
        self.code
    }

    /// Call every input pass. The game never extends the original deadline.
    pub fn poll(&mut self, now: u64, pet: &Pet) -> Option<Event> {
        let ap = self.access_point.as_mut()?;
        let event = ap.network.poll(&mut ap.device, now, pet)?;
        if matches!(event, Event::Expired | Event::Unavailable) {
            self.access_point = None;
        }
        Some(event)
    }
}

// esp-radio exposes owned packet tokens. Let smoltcp consume each once,
// without another frame buffer or a network task competing with rendering.
struct DevicePort(wifi::Interface);
struct Receive(wifi::WifiRxToken);
struct Transmit(wifi::WifiTxToken);

impl Device for DevicePort {
    type RxToken<'a> = Receive;
    type TxToken<'a> = Transmit;

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1492;
        caps
    }

    fn receive(&mut self, _: Instant) -> Option<(Receive, Transmit)> {
        self.0.receive().map(|(rx, tx)| (Receive(rx), Transmit(tx)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Transmit> {
        self.0.transmit().map(Transmit)
    }
}

impl phy::RxToken for Receive {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        self.0.consume_token(|bytes| f(bytes))
    }
}

impl phy::TxToken for Transmit {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        self.0.consume_token(len, f)
    }
}
