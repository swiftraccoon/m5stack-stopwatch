# Bluetooth gift swap

Two StopWatches can exchange a flower, berry or firefly without a phone or
pairing. Each player sends a copy. Your latest accepted gift appears beside
your pet until you accept another gift, restart or hatch a new pet.
Stars use the normal [pet saves](development.md#pet-saves).

## Try a swap

1. Follow [firmware setup](development.md#firmware-build-and-flash) and
   flash the **same development build** to both watches. Use
   `cargo +esp flash --locked --features bluetooth` for both, or use
   `--features wireless` for both. Production builds omit BLE.
2. With both pets awake and out of power reserve, tap the stage or heart,
   then **WATCH → NEARBY → BLE GIFT SWAP** on each watch.
3. Choose **BLOOM**, **BERRY** or **FIREFLY**. Choosing starts a 15-second
   search. Start together and keep the watches close.
4. Look for **TEST BUILD** and compare the visitor and gift with the other
   player. Each player has 15 seconds to tap **ACCEPT** to keep the gift.
   Tap **BACK** or press either button to decline. If the search expires,
   start again on both watches.

An accepted visit earns up to three stars. All playdates and swaps share one
30-minute reward cooldown per boot. You can still swap during the cooldown.
If several watches search together, each can meet only one visitor. Packet
loss near the deadline can leave just one watch showing a gift.

## Radio and privacy

Each swap uses a fresh private address, challenge and self-signed key.
Both participants must report the same build fingerprint and sign the
[v4 exchange](social-protocol.md). **TEST BUILD** means the signatures
matched these disposable keys. Anyone can create such a key and claim a
fingerprint. The game cannot confirm the other player's identity or which
firmware they actually run. The broadcasts reveal the claimed fingerprint,
species, temperament and gift. The watch keeps no address book.

The [BLE controller](../crates/familiar-firmware/src/bluetooth/controller.rs)
requests 0 dBm transmit power and passive scanning for the full 60 ms
scan interval during a search. It repeats a nonconnectable advertisement
every 100 ms nominally. The sender schedules updates at least 130 ms apart.
No connection or GATT service is opened.

One 31-byte [service data element](../crates/familiar-social/src/verification/fragments.rs)
uses UUID `cf5b910c-e3ca-4740-9f74-5183428205fa`. A tag gives the phase
in its high three bits and piece index in its low five. The final 12 bytes
hold one piece. A receiver follows one private address per search and
ignores v3 beacons.

| Phase | Piece order |
| --- | --- |
| Hello (0) | 0–13, 20–21 |
| Proof (1) | 13–19, 22–23, 20–21, 0–12 |
| Receipt (2) | 13–19, 22–23 |

Pieces 0–19 cover the 240-byte frame. Each phase shares the first 160
bytes with the phase byte normalized to zero. Piece 13 crosses that
boundary. A proof repeats the announcement for late listeners. A receipt
needs only the final seven data pieces. Pieces 20 and 21 XOR alternating
pieces of the zero-padded hello. Pieces 22 and 23 do the same for pieces
13–19 of the current proof or receipt. Each group can recover one lost
piece. The exchange verifies reconstructed frames before showing a gift.

The firmware runs one radio mode at a time. Leaving a swap stops advertising
and scanning, then releases the controller. The shared scheduler and heap
remain available until reboot. Each [HCI command](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core-61/out/en/host-controller-interface/host-controller-interface-functional-specification.html)
has a 100 ms response deadline. A controller fault can delay shutdown.

The [receive queue](../vendor/esp-radio/src/ble/hci_queue.rs) holds 16
packets in internal SRAM. It drops incoming advertising reports once 14
slots are occupied so a command reply and a hardware error can still arrive.
The producer uses no heap. A missed report can delay a swap until the next
beacon. Duplicate filtering stays off because a single address sends several
different handshake steps.

## Verification

- Run `cargo +1.96.0 test --locked -p familiar-social --test radio_limits`
  to check queue saturation, packet size limits and slot reuse on the host.
- Run `cargo +1.96.0 test --locked -p familiar-social --lib verification`
  to exercise signed swaps, staggered starts, lost reports, duplicates
  and rejection of old beacons.
- On one watch, run `cargo +esp flash --locked --features bluetooth,rest-test`.
  The [rest replay](development.md#watch-checks) uses a temporary pet.
  Its two BLE probes enable passive scanning only. Check for two
  `BLE receive probe Ok(())` messages. Each waits 250 ms without reading
  reports. Compare free memory after each release. The heap floor estimates
  the lowest free space across all radio use since startup.
- Restore the playable image before testing cancellation and timeout.
  Only a two-watch check can verify gift delivery over the air. Repeat
  with different gifts, then switch to ESP-NOW and back to check teardown.
