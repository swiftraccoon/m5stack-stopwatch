# Local radio driver

[Cargo.toml](../../Cargo.toml) patches `esp-radio` to this directory.
The baseline is the [1.0.0-beta.1 crate](https://crates.io/crates/esp-radio/1.0.0-beta.1)
with SHA-256 `50247f4e91000fc87661e77254126c74acc4535f822ee247f7778807202dc938`.
It omits the nested lockfile and trims five trailing spaces in comments.
The [MIT](LICENSE-MIT) and [Apache 2.0](LICENSE-APACHE) licenses come from
the [source revision](https://github.com/esp-rs/esp-hal/tree/f769fcd27056b0837febe4209f3bae78ed764561/esp-radio).

Review local changes with `git diff a9defa5 -- vendor/esp-radio`. The
[ESP32-S3 queue](src/ble/hci_queue.rs) stores each HCI event inline. Its
drop policy assumes Familiar’s passive scanning, legacy advertising and
one outstanding command. Review the policy before enabling connections,
additional LE events or a larger packet type.

The [Wi-Fi guard](src/wifi/mod.rs) takes ownership of a configured
controller's driver reference. The [phone game](../../crates/familiar-firmware/src/lan.rs)
holds it until the AP interface drops. An AP visit must work without
initializing ESP-NOW or registering any of its callbacks.

The [ESP-NOW adapter](src/esp_now/mod.rs) holds the only `EspNow` handle.
It polls the driver's send status once per update. Cancellation unregisters
both callbacks and drops the last Wi-Fi guard. Keep that ownership model
until the driver provides cancellation that prevents a late callback from
completing the next send. Both `SendWaiter::wait` and its destructor spin
until a callback arrives.

The [ESP-NOW inbox](src/esp_now/inbox.rs) has four static slots. It only
reads 240-byte v4 payloads, discards arrivals while full and
clears unread frames after callback shutdown. Payload length alone cannot
identify a peer. Keep changes to the wire sizes and inbox in sync.

Before switching releases, verify that the receive callback bounds storage
before copying packets and keeps space for shutdown replies. Check
[Bluetooth](../../docs/bluetooth.md#verification) and
[ESP-NOW](../../docs/social-protocol.md#verification) on the host and watch.
