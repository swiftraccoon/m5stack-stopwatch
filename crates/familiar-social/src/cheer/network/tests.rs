//! Exercise the actual IP stack without opening a network interface.
use super::*;
use smoltcp::{
    phy::{DeviceCapabilities, Loopback, Medium},
    socket::dhcpv4,
};
use std::{format, string::String, vec};

#[test]
fn only_an_accepted_tap_changes_the_line() {
    let mut pet = Pet::new(42);
    pet.hatch();
    pet.bond = 8;
    let mut visit = Visit::new(0);
    for request in [Request::Page, Request::State, Request::Unknown] {
        assert!(!visit.accept(request, 0, &pet));
        assert_eq!(visit.reply, None);
    }
    assert!(visit.accept(Request::Cheer, 0, &pet));
    let first = familiar_mind::think(Input {
        context: Context::Firefly,
        temperament: pet.temperament as u8,
        stage: pet.stage as u8,
        bond: pet.bond,
        variant: 1,
        recall: false,
    });
    assert_eq!(visit.reply, Some(first));
    assert!(!visit.accept(Request::Cheer, 100, &pet));
    assert!(!visit.accept(Request::State, 2000, &pet));
    assert!(!visit.accept(Request::Unknown, 2000, &pet));
    assert_eq!(visit.reply, Some(first));

    assert!(visit.accept(Request::Cheer, 2000, &pet));
    assert_ne!(visit.reply.unwrap().text(), first.text());
    let last = visit.reply;
    assert!(!visit.accept(Request::Cheer, crate::cheer::ROUND_MS, &pet));
    assert_eq!(visit.reply, last);
    assert_eq!(visit.game.cheers(), 2);
    assert_eq!(Visit::new(130_000).reply, None);
}

#[test]
fn responses_fit_the_reserved_buffers_even_with_the_longest_line() {
    let mut pet = Pet::new(13);
    pet.species = familiar_core::Species::Kitten;
    pet.mood = familiar_core::Mood::Content;
    let mut visit = Visit::new(0);
    assert!(visit.accept(Request::Cheer, 0, &pet));
    let line = visit.reply.as_ref().unwrap().text();
    let mut longest = 0;
    familiar_mind::visit_sentences(|text| {
        assert!(!text.contains(['"', '\\']));
        longest = longest.max(text.len());
    });
    for request in [
        Request::Page,
        Request::State,
        Request::Cheer,
        Request::Unknown,
    ] {
        let mut response = String::new();
        respond(&mut response, request, 0, &pet, &visit).unwrap();
        let mut size = response.len();
        if matches!(request, Request::State | Request::Cheer) {
            let (_, body) = response.split_once("\r\n\r\n").unwrap();
            assert_eq!(
                body,
                format!(
                    r#"{{"pet":"Kitten","mood":"Content","cheers":1,"left":120,"wait":1500,"line":"{line}"}}"#
                )
            );
            // Allow the longest legal line and a second digit in the score.
            size += longest - line.len() + 1;
        }
        assert!(size <= RESPONSE_LIMIT, "{request:?} {size}");
    }
}

/// Feed all transmitted frames to the other interface, including replies
/// emitted directly by the stack while processing an incoming frame.
struct Link<'a> {
    rx: &'a mut Loopback,
    tx: &'a mut Loopback,
}

impl Device for Link<'_> {
    type RxToken<'a>
        = <Loopback as Device>::RxToken<'a>
    where
        Self: 'a;
    type TxToken<'a>
        = <Loopback as Device>::TxToken<'a>
    where
        Self: 'a;

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1492;
        caps
    }

    fn receive(&mut self, now: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        Some((self.rx.receive(now)?.0, self.tx.transmit(now)?))
    }

    fn transmit(&mut self, now: Instant) -> Option<Self::TxToken<'_>> {
        self.tx.transmit(now)
    }
}

#[test]
fn phone_obtains_a_lease_opens_the_page_and_cheers_once() {
    let pet = Pet::new(42);
    let mut incoming = Loopback::new(Medium::Ethernet);
    let mut outgoing = Loopback::new(Medium::Ethernet);
    let mut watch = Network::new(
        &mut Link {
            rx: &mut incoming,
            tx: &mut outgoing,
        },
        0,
        [2, 0, 0, 0, 0, 1],
        1,
    )
    .unwrap();

    let mac = EthernetAddress([2, 0, 0, 0, 0, 2]);
    let mut phone = Interface::new(
        Config::new(mac.into()),
        &mut Link {
            rx: &mut outgoing,
            tx: &mut incoming,
        },
        Instant::ZERO,
    );
    let mut sockets = SocketSet::new(Vec::new());
    let lease = sockets.add(dhcpv4::Socket::new());
    let browser = sockets.add(tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0; 4096]),
        tcp::SocketBuffer::new(vec![0; 512]),
    ));
    let mut now = 0;
    let mut cheers = 0;
    let mut exchange = |phone: &mut Interface, sockets: &mut SocketSet<'_>| {
        now += 10;
        let mut uplink = Link {
            rx: &mut outgoing,
            tx: &mut incoming,
        };
        phone.poll(Instant::from_millis(now as i64), &mut uplink, sockets);
        let mut downlink = Link {
            rx: &mut incoming,
            tx: &mut outgoing,
        };
        match watch.poll(&mut downlink, now, &pet) {
            Some(Event::Cheer) => cheers += 1,
            Some(event) => panic!("visit ended early {event:?}"),
            None => {}
        }
    };
    for _ in 0..30 {
        exchange(&mut phone, &mut sockets);
        if let Some(dhcpv4::Event::Configured(config)) =
            sockets.get_mut::<dhcpv4::Socket>(lease).poll()
        {
            assert_eq!(config.address.address(), PHONE);
            assert_eq!(config.address.prefix_len(), 24);
            assert!(config.router.is_none());
            assert!(config.dns_servers.is_empty());
            phone.update_ip_addrs(|ips| ips.push(config.address.into()).unwrap());
            break;
        }
    }
    assert!(phone.has_ip_addr(PHONE));

    let mut last_line = String::new();
    for (index, (method, expected)) in [
        ("GET /", PAGE),
        ("GET /state", r#""line":"""#),
        ("POST /cheer", r#""cheers":1"#),
        ("POST /cheer", r#""cheers":1"#),
        ("GET /state", r#""cheers":1"#),
    ]
    .iter()
    .enumerate()
    {
        let request =
            format!("{method} HTTP/1.1\r\nHost: 192.168.4.1\r\nX-Familiar: cheer\r\n\r\n");
        sockets
            .get_mut::<tcp::Socket>(browser)
            .connect(phone.context(), (SERVER, 80), 50000 + index as u16)
            .unwrap();
        let mut response = Vec::new();
        let mut sent = false;
        for _ in 0..50 {
            exchange(&mut phone, &mut sockets);
            let socket = sockets.get_mut::<tcp::Socket>(browser);
            if socket.can_send() && !sent {
                socket.send_slice(request.as_bytes()).unwrap();
                sent = true;
            }
            if socket.can_recv() {
                socket
                    .recv(|bytes| {
                        response.extend_from_slice(bytes);
                        (bytes.len(), ())
                    })
                    .unwrap();
            }
            if socket.state() == tcp::State::CloseWait {
                socket.close();
            }
            if !socket.is_open() {
                break;
            }
        }
        let response = core::str::from_utf8(&response).unwrap();
        assert!(
            response.starts_with("HTTP/1.1 200 OK"),
            "response to {method} was {response}"
        );
        assert!(
            response.contains(expected),
            "unexpected response to {method}"
        );
        if index >= 2 {
            let (_, tail) = response.split_once(r#""line":""#).unwrap();
            let line = tail.strip_suffix(r#""}"#).unwrap();
            assert!(!line.is_empty());
            if index == 2 {
                last_line.push_str(line);
            }
            assert_eq!(line, last_line);
        }
    }
    assert_eq!(cheers, 1);
}
