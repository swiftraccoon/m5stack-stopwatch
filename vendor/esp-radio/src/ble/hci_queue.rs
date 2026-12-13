//! Fixed storage for the ESP32-S3 connectionless HCI host.

// Familiar requests only legacy advertising reports and issues one command at
// a time. Leave room for its completion and a hardware error during scanning.
const SLOTS: usize = 16;
const RESERVED: usize = 2;

pub(super) type PacketData = heapless::Vec<u8, 259>;
pub(super) type RxQueue = heapless::Deque<QueuedPacket, SLOTS>;

pub(super) struct QueuedPacket {
    pub(super) data: PacketData,
}

/// Called under BT_STATE's lock. Reject excess reports before copying them.
pub(super) fn enqueue(queue: &mut RxQueue, packet: &[u8]) -> bool {
    let advertisement = matches!(packet, [0x04, 0x3e, _, 0x02, ..]);
    if queue.is_full() || (advertisement && queue.len() >= SLOTS - RESERVED) {
        return false;
    }
    let Ok(data) = PacketData::from_slice(packet) else {
        return false;
    };
    queue.push_back(QueuedPacket { data }).is_ok()
}
