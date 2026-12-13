//! Minimal HCI for two connectionless roles. Bluetooth Core, Vol 4 Part E,
//! §§7.3, 7.7.65 and 7.8. All commands here return Command Complete.

use core::{
    pin::pin,
    task::{Context, Poll, Waker},
};

use crate::println;
use esp_hal::{peripherals::BT, rng::Rng, time::Instant};
use esp_radio::ble::{Config, TxPower, controller::BleConnector};
use familiar_social::nearby::beacon;
use familiar_social::verification::fragments::Swap;

const RESET: u16 = 0x0c03;
const EVENT_MASK: u16 = 0x0c01;
const LE_EVENT_MASK: u16 = 0x2001;
const RANDOM_ADDRESS: u16 = 0x2005;
const ADVERTISING_PARAMETERS: u16 = 0x2006;
const ADVERTISING_DATA: u16 = 0x2008;
const ADVERTISING_ENABLE: u16 = 0x200a;
const SCAN_PARAMETERS: u16 = 0x200b;
const SCAN_ENABLE: u16 = 0x200c;

#[derive(Debug)]
pub(super) enum Error {
    Init,
    Token,
    Transport,
    Rejected,
    Timeout,
}

pub(super) struct Controller<'d> {
    link: BleConnector<'d>,
    scanning: bool,
    advertising: bool,
}

impl<'d> Controller<'d> {
    pub(super) fn listen(device: BT<'d>) -> Result<Self, Error> {
        // Reserve two controller activities for scanning and advertising.
        let config = Config::default()
            .with_max_connections(2)
            .with_default_tx_power(TxPower::N0)
            .with_scan_duplicate_list_count(10);
        let mut radio = Self {
            link: BleConnector::new(device, config).map_err(|_| Error::Init)?,
            scanning: false,
            advertising: false,
        };
        radio.command(RESET, &[])?;
        // Enable command events, hardware errors and LE advertising reports.
        radio.command(EVENT_MASK, &[0, 0xe0, 0, 0, 0, 0, 0, 0x20])?;
        radio.command(LE_EVENT_MASK, &[2, 0, 0, 0, 0, 0, 0, 0])?;

        // Read fresh entropy after radio startup for each session.
        let mut address = [0; 6];
        Rng::new().read(&mut address);
        let address = beacon::private_address(address).ok_or(Error::Token)?;
        radio.command(RANDOM_ADDRESS, &address)?;
        // ADV_NONCONN_IND every 100 ms, random address, all three channels.
        radio.command(
            ADVERTISING_PARAMETERS,
            &[160, 0, 160, 0, 3, 1, 0, 0, 0, 0, 0, 0, 0, 7, 0],
        )?;
        // Passive scanning throughout each 60 ms interval. Each advertisement
        // can carry a different fragment from the same address.
        radio.command(SCAN_PARAMETERS, &[0, 96, 0, 96, 0, 1, 0])?;
        radio.scanning = true;
        radio.command(SCAN_ENABLE, &[1, 0])?;
        Ok(radio)
    }

    pub(super) fn advertise(&mut self, data: [u8; 31], receiver: &mut Swap) -> Result<(), Error> {
        let mut parameters = [0; 32];
        parameters[0] = 31;
        parameters[1..].copy_from_slice(&data);
        self.command_with_reports(ADVERTISING_DATA, &parameters, Some(receiver))?;
        if !self.advertising {
            self.advertising = true;
            self.command_with_reports(ADVERTISING_ENABLE, &[1], Some(receiver))?;
        }
        Ok(())
    }

    pub(super) fn next<'a>(
        &mut self,
        packet: &'a mut [u8; 259],
    ) -> Result<Option<&'a [u8]>, Error> {
        let len = self.link.next(packet).map_err(|_| Error::Transport)?;
        match &packet[..len] {
            [] => Ok(None),
            [4, 0x10, ..] => Err(Error::Transport), // Hardware Error
            event => Ok(Some(event)),
        }
    }

    fn command(&mut self, opcode: u16, parameters: &[u8]) -> Result<(), Error> {
        self.command_with_reports(opcode, parameters, None)
    }

    // Preserve incoming fragments during beacon changes. Poll the asynchronous
    // writer because the blocking writer has no controller failure timeout.
    fn command_with_reports(
        &mut self,
        opcode: u16,
        parameters: &[u8],
        mut receiver: Option<&mut Swap>,
    ) -> Result<(), Error> {
        let [lo, hi] = opcode.to_le_bytes();
        let mut command = [0; 36];
        let size = 4 + parameters.len();
        command[..4].copy_from_slice(&[1, lo, hi, parameters.len() as u8]);
        command[4..size].copy_from_slice(parameters);
        let start = Instant::now();
        {
            let mut send = pin!(self.link.write_async(&command[..size]));
            let mut context = Context::from_waker(Waker::noop());
            loop {
                if let Poll::Ready(result) = send.as_mut().poll(&mut context) {
                    if result != Ok(size) {
                        return Err(Error::Transport);
                    }
                    break;
                }
                if start.elapsed().as_millis() >= 100 {
                    return Err(Error::Timeout);
                }
            }
        }
        let mut packet = [0; 259];
        while start.elapsed().as_millis() < 100 {
            match self.next(&mut packet)? {
                Some([4, 0x0e, _, _, a, b, status, ..]) if [*a, *b] == [lo, hi] => {
                    if *status == 0 {
                        return Ok(());
                    }
                    println!("BLE command {opcode:#06x} failed {status:#04x}");
                    return Err(Error::Rejected);
                }
                Some(event) => {
                    if let Some(reader) = receiver.as_deref_mut() {
                        reader.receive(event);
                    }
                }
                None => {}
            }
        }
        println!("BLE command {opcode:#06x} timed out");
        Err(Error::Timeout)
    }
}

impl Drop for Controller<'_> {
    fn drop(&mut self) {
        if self.advertising
            && let Err(error) = self.command(ADVERTISING_ENABLE, &[0])
        {
            println!("BLE stop advertising failed {error:?}");
        }
        if self.scanning
            && let Err(error) = self.command(SCAN_ENABLE, &[0, 0])
        {
            println!("BLE stop scanning failed {error:?}");
        }
        // BleConnector now deinitializes the controller and releases the PHY.
    }
}
