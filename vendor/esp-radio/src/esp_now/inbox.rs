//! Admit only a complete fixed-size Familiar v4 datagram.

const SIGNED_BYTES: usize = 240;
const SLOTS: usize = 4;

pub(super) type Payload = [u8; SIGNED_BYTES];

pub(super) struct Inbox<T> {
    open: bool,
    packets: heapless::Deque<T, SLOTS>,
}

impl<T> Inbox<T> {
    pub(super) const fn new() -> Self {
        Self {
            open: false,
            packets: heapless::Deque::new(),
        }
    }

    pub(super) fn open(&mut self) {
        self.open = true;
    }

    pub(super) fn close(&mut self) {
        self.open = false;
        self.packets.clear();
    }

    /// Check space and the signed driver length before reading callback memory.
    pub(super) fn enqueue(&mut self, length: i32, copy: impl FnOnce(usize) -> Option<T>) -> bool {
        if !self.open || self.packets.is_full() {
            return false;
        }
        if usize::try_from(length) != Ok(SIGNED_BYTES) {
            return false;
        }
        let Some(packet) = copy(SIGNED_BYTES) else {
            return false;
        };
        self.packets.push_back(packet).is_ok()
    }

    pub(super) fn receive(&mut self) -> Option<T> {
        self.packets.pop_front()
    }
}
