//! One short DHCP lease and one HTTP connection on the access point.
//! No route to the internet, DNS service or stored peer identity.

extern crate alloc;

use super::{Game, Request};
use alloc::vec::Vec;
use core::fmt::{self, Write};
use familiar_core::Pet;
use familiar_mind::{Context, Input, Thought};
use smoltcp::{
    iface::{Config, Interface, PollIngressSingleResult, SocketHandle, SocketSet},
    phy::Device,
    socket::{tcp, udp},
    time::{Duration, Instant},
    wire::{DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpCidr, Ipv4Address},
};

const SERVER: Ipv4Address = Ipv4Address::new(192, 168, 4, 1);
const PHONE: Ipv4Address = Ipv4Address::new(192, 168, 4, 2);
const PAGE: &str = include_str!("page.html");
const HEADER_LIMIT: usize = 1536;
const RESPONSE_LIMIT: usize = PAGE.len() + 192;

/// The caller must release the radio on expiry or error.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Cheer,
    Expired,
    Unavailable,
}

/// A single visit. The Ethernet device belongs to the caller.
pub struct Network {
    visit: Visit,
    interface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    http: SocketHandle,
}

// A dropped POST response can be recovered from /state. The last line
// lives only as long as the score, never in the pet's journal.
struct Visit {
    game: Game,
    reply: Option<Thought>,
}

impl Visit {
    fn new(now: u64) -> Self {
        Self {
            game: Game::new(now),
            reply: None,
        }
    }

    fn accept(&mut self, request: Request, now: u64, pet: &Pet) -> bool {
        if request != Request::Cheer || !self.game.cheer(now) {
            return false;
        }
        let input = Input {
            context: Context::Firefly,
            temperament: pet.temperament as u8,
            stage: pet.stage as u8,
            bond: pet.bond,
            variant: (now as u32).rotate_left(9) ^ u32::from(self.game.cheers()),
            recall: false,
        };
        self.reply = Some(familiar_mind::respond(input, self.reply.as_ref()));
        true
    }
}

impl Network {
    /// Bind both local sockets before admitting any incoming traffic.
    pub fn new(device: &mut impl Device, now: u64, mac: [u8; 6], seed: u32) -> Option<Self> {
        let mut config = Config::new(EthernetAddress(mac).into());
        config.random_seed = u64::from(seed);
        let mut interface = Interface::new(config, device, Instant::from_millis(now as i64));
        interface.update_ip_addrs(|ips| {
            ips.push(IpCidr::new(SERVER.into(), 24))
                .expect("one IPv4 address");
        });
        let mut storage = Vec::new();
        storage.try_reserve_exact(2).ok()?;
        let mut sockets = SocketSet::new(storage);
        let packet = |capacity| {
            Some(udp::PacketBuffer::new(
                buffer(1, udp::PacketMetadata::EMPTY)?,
                buffer(capacity, 0)?,
            ))
        };
        let mut lease = udp::Socket::new(packet(768)?, packet(300)?);
        lease.bind(67).ok()?;
        let dhcp = sockets.add(lease);

        let mut browser = tcp::Socket::new(
            tcp::SocketBuffer::new(buffer(HEADER_LIMIT, 0)?),
            tcp::SocketBuffer::new(buffer(RESPONSE_LIMIT, 0)?),
        );
        browser.set_timeout(Some(Duration::from_secs(5)));
        browser.listen(80).ok()?;
        let http = sockets.add(browser);
        Some(Self {
            visit: Visit::new(now),
            interface,
            sockets,
            dhcp,
            http,
        })
    }

    /// Handle at most four incoming frames per UI tick.
    pub fn poll(&mut self, device: &mut impl Device, now: u64, pet: &Pet) -> Option<Event> {
        if self.visit.game.expired(now) || !pet.alive || pet.asleep {
            return Some(Event::Expired);
        }
        let time = Instant::from_millis(now as i64);
        let http = self.sockets.get_mut::<tcp::Socket>(self.http);
        if !http.is_open() && http.listen(80).is_err() {
            return Some(Event::Unavailable);
        }
        for _ in 0..4 {
            if self
                .interface
                .poll_ingress_single(time, device, &mut self.sockets)
                == PollIngressSingleResult::None
            {
                break;
            }
        }
        serve_dhcp(self.sockets.get_mut(self.dhcp));
        let cheer = serve_browser(self.sockets.get_mut(self.http), now, pet, &mut self.visit);
        self.interface.poll_egress(time, device, &mut self.sockets);
        cheer.then_some(Event::Cheer)
    }
}

// Reserve all packet memory up front so a full radio heap can fail the
// visit cleanly. No requests need to grow these buffers during a visit.
fn buffer<T: Clone>(size: usize, value: T) -> Option<Vec<T>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).ok()?;
    bytes.resize(size, value);
    Some(bytes)
}

fn serve_dhcp(socket: &mut udp::Socket<'_>) {
    if !socket.can_recv() || !socket.can_send() {
        return;
    }
    let mut reply = [0u8; 300];
    let Ok((bytes, source)) = socket.recv() else {
        return;
    };
    if source.endpoint.port == 68 && lease_reply(bytes, &mut reply).is_some() {
        let _ = socket.send_slice(&reply, (Ipv4Address::BROADCAST, 68));
    }
}

fn lease_reply(bytes: &[u8], reply: &mut [u8; 300]) -> Option<()> {
    let packet = DhcpPacket::new_checked(bytes).ok()?;
    let request = DhcpRepr::parse(&packet).ok()?;
    if request
        .server_identifier
        .is_some_and(|server| server != SERVER)
    {
        return None;
    }
    let message_type = match request.message_type {
        DhcpMessageType::Discover => DhcpMessageType::Offer,
        DhcpMessageType::Request if request.requested_ip.unwrap_or(request.client_ip) == PHONE => {
            DhcpMessageType::Ack
        }
        DhcpMessageType::Request => DhcpMessageType::Nak,
        _ => return None,
    };
    let granted = message_type != DhcpMessageType::Nak;
    let response = DhcpRepr {
        message_type,
        transaction_id: request.transaction_id,
        secs: 0,
        client_hardware_address: request.client_hardware_address,
        client_ip: Ipv4Address::UNSPECIFIED,
        your_ip: if granted {
            PHONE
        } else {
            Ipv4Address::UNSPECIFIED
        },
        server_ip: SERVER,
        router: None,
        subnet_mask: granted.then_some(Ipv4Address::new(255, 255, 255, 0)),
        relay_agent_ip: Ipv4Address::UNSPECIFIED,
        broadcast: true,
        requested_ip: None,
        client_identifier: request.client_identifier,
        server_identifier: Some(SERVER),
        parameter_request_list: None,
        dns_servers: None,
        max_size: None,
        lease_duration: granted.then_some(240),
        renew_duration: None,
        rebind_duration: None,
        additional_options: &[],
    };
    response
        .emit(&mut DhcpPacket::new_unchecked(&mut reply[..]))
        .ok()
}

fn serve_browser(socket: &mut tcp::Socket<'_>, now: u64, pet: &Pet, visit: &mut Visit) -> bool {
    if !socket.may_send() {
        return false;
    }
    if !socket.can_recv() {
        if socket.state() == tcp::State::CloseWait {
            socket.close();
        }
        return false;
    }
    let Ok(bytes) = socket.peek(HEADER_LIMIT) else {
        return false;
    };
    let Some(request) = Request::parse(bytes) else {
        if bytes.len() == HEADER_LIMIT || socket.state() == tcp::State::CloseWait {
            socket.abort();
        }
        return false;
    };
    let cheer = visit.accept(request, now, pet);
    if respond(socket, request, now, pet, visit).is_ok() {
        socket.close();
    } else {
        socket.abort();
    }
    cheer
}

// One response per connection. The FIN marks the end of the body, so the
// watch can format JSON straight into its transmit buffer without a String.
fn respond(
    socket: &mut impl Write,
    request: Request,
    now: u64,
    pet: &Pet,
    visit: &Visit,
) -> fmt::Result {
    let (status, mime) = match request {
        Request::Page => ("200 OK", "text/html; charset=utf-8"),
        Request::State | Request::Cheer => ("200 OK", "application/json"),
        Request::Unknown => ("404 Not Found", "text/plain"),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    )?;
    match request {
        Request::Page => socket.write_str(PAGE),
        Request::State | Request::Cheer => {
            // The grammar permits only uppercase ASCII, spaces, apostrophes
            // and sentence punctuation, so no JSON escaping is necessary.
            let line = visit.reply.as_ref().map_or("", Thought::text);
            write!(
                socket,
                r#"{{"pet":"{:?}","mood":"{:?}","cheers":{},"left":{},"wait":{},"line":"{line}"}}"#,
                pet.species,
                pet.mood,
                visit.game.cheers(),
                visit.game.seconds(now),
                visit.game.next.saturating_sub(now)
            )
        }
        Request::Unknown => socket.write_str("Open http://192.168.4.1/"),
    }
}

#[cfg(test)]
mod tests;
