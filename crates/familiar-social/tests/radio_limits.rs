//! Exercise the receive queues and ESP-NOW search without an ESP target or radio.
#![forbid(unsafe_code)]

#[path = "../../../vendor/esp-radio/src/ble/hci_queue.rs"]
mod hci_queue;
#[path = "../../../vendor/esp-radio/src/esp_now/inbox.rs"]
mod inbox;
#[path = "../../familiar-firmware/src/nearby/search.rs"]
mod search;

use core::{cell::Cell, task::Poll};

use familiar_core::{Species, Temperament};
use familiar_social::verification::{Exchange, Identity, Step, Transport};
use hci_queue::{RxQueue, enqueue};
use inbox::{Inbox, Payload};
use search::{Error, Radio, Search};
use zeroize::Zeroizing;

#[test]
fn unread_advertisements_leave_room_for_a_reply_and_a_hardware_error() {
    let mut queue = RxQueue::new();
    let mut report = [4, 0x3e, 3, 2, 1, 0];
    for i in 0..10_000 {
        report[5] = i as u8;
        assert_eq!(enqueue(&mut queue, &report), i < 14);
    }

    let complete = [4, 0x0e, 4, 1, 0x0c, 0x20, 0];
    let error = [4, 0x10, 1, 1];
    assert!(enqueue(&mut queue, &complete));
    assert!(enqueue(&mut queue, &error));
    assert!(!enqueue(&mut queue, &error));
    for i in 0..14 {
        assert_eq!(queue.pop_front().unwrap().data[5], i);
    }
    assert_eq!(queue.pop_front().unwrap().data.as_slice(), complete);
    assert_eq!(queue.pop_front().unwrap().data.as_slice(), error);
    assert!(queue.is_empty());
}

#[test]
fn oversized_packets_never_displace_valid_data_and_slots_can_be_reused() {
    let mut queue = RxQueue::new();
    for i in 0..64 {
        let packet = [i; 259];
        assert!(enqueue(&mut queue, &packet));
        assert!(!enqueue(&mut queue, &[0; 260]));
        assert_eq!(queue.pop_front().unwrap().data.as_slice(), packet);
        assert!(queue.is_empty());
    }
}

#[test]
fn esp_now_reads_only_complete_v4_datagrams() {
    let mut inbox = Inbox::new();
    inbox.open();
    for length in (-1..=1500).chain([i32::MIN, i32::MAX]) {
        if length == size_of::<familiar_social::verification::Frame>() as i32 {
            let bytes = [length as u8; 240];
            assert!(inbox.enqueue(length, |size| Payload::try_from(&bytes[..size]).ok()));
            let frame = inbox.receive().unwrap();
            assert_eq!(frame.as_slice(), &bytes[..length as usize]);
        } else {
            assert!(!inbox.enqueue(length, |_| panic!("read {length} bytes")));
        }
    }
}

#[test]
fn esp_now_reserves_four_slots_and_closes_between_searches() {
    let mut inbox = Inbox::new();
    assert!(!inbox.enqueue(240, |_| panic!("read before registration")));
    inbox.open();
    assert!(!inbox.enqueue(240, |_| None));
    for n in 1..=4 {
        assert!(inbox.enqueue(240, |_| Some([n; 240])));
    }
    assert!(!inbox.enqueue(240, |_| panic!("read with a full queue")));
    assert_eq!(inbox.receive().unwrap().as_slice(), &[1; 240]);
    assert!(inbox.enqueue(240, |_| Some([5; 240])));
    inbox.close();
    assert!(!inbox.enqueue(240, |_| panic!("read after shutdown")));
    inbox.open();
    assert!(inbox.receive().is_none());
    assert!(inbox.enqueue(240, |_| Some([6; 240])));
    assert_eq!(inbox.receive().unwrap().as_slice(), &[6; 240]);
}

struct Controller {
    callback: Cell<Poll<Result<(), ()>>>,
    sends: Cell<u32>,
    released: Cell<bool>,
}

impl Controller {
    fn new() -> Self {
        Self {
            callback: Cell::new(Poll::Ready(Ok(()))),
            sends: Cell::new(0),
            released: Cell::new(false),
        }
    }

    fn search(&self) -> Search<Handle<'_>> {
        let id = Identity::development([1; 32], &Zeroizing::new([2; 32])).unwrap();
        let pet = Exchange::new(
            0,
            id,
            Transport::EspNow,
            [3; 16],
            Species::Fox,
            Temperament::Shy,
            None,
        )
        .unwrap();
        Search::new(Handle(self), pet)
    }
}

struct Handle<'a>(&'a Controller);

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        self.0.released.set(true);
    }
}

impl Radio for Handle<'_> {
    type Error = ();

    fn send_status(&mut self) -> Poll<Result<(), Self::Error>> {
        self.0.callback.get()
    }

    fn broadcast(&mut self, _: &[u8]) -> Result<(), Self::Error> {
        assert_eq!(self.0.callback.replace(Poll::Pending), Poll::Ready(Ok(())));
        self.0.sends.set(self.0.sends.get() + 1);
        Ok(())
    }

    fn receive_one(&mut self, _: u64, _: &mut Exchange) -> bool {
        false
    }
}

#[test]
fn lost_callback_times_out_without_issuing_a_second_send() {
    let controller = Controller::new();
    let mut search = controller.search();
    assert!(matches!(search.poll(20), Ok(Step::Send)));
    for now in 21..120 {
        assert!(matches!(search.poll(now), Ok(Step::Wait)));
    }
    assert!(matches!(search.poll(120), Err(Error::Timeout)));
    assert_eq!(controller.sends.get(), 1);
    drop(search);
    assert!(controller.released.get());
}

#[test]
fn cancellation_releases_the_session_before_the_callback_arrives() {
    let controller = Controller::new();
    let mut search = controller.search();
    assert!(matches!(search.poll(0), Ok(Step::Send)));
    drop(search);
    assert!(controller.released.get());
    assert_eq!(controller.callback.get(), Poll::Pending);
}

#[test]
fn completion_allows_a_retry_and_a_failed_callback_stops_the_search() {
    let controller = Controller::new();
    let mut search = controller.search();
    assert!(matches!(search.poll(0), Ok(Step::Send)));
    controller.callback.set(Poll::Ready(Ok(())));
    assert!(matches!(search.poll(150), Ok(Step::Send)));
    controller.callback.set(Poll::Ready(Err(())));
    assert!(matches!(search.poll(151), Err(Error::Send(()))));
    assert_eq!(controller.sends.get(), 2);
}
