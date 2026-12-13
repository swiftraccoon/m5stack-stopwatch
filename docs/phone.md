# Cheer from a phone

In **Firefly field**, tap a moving light on your phone to make your pet
greet you on the watch. You need one watch with the `lan` or `wireless`
feature, plus a phone with Wi-Fi and a browser. No app or account is needed.

1. With your pet awake, tap the stage or heart. Choose **WATCH** →
   **NEARBY** → **WI-FI CHEER**. The two-minute countdown starts now.
2. Scan the watch’s QR code with your phone camera and join the network.
   For manual entry, tap **KEY**, select the matching **FAMILIAR-** network
   and enter both lines as one 16-character password, without spaces.
   Stay connected if your phone warns that the network has no internet.
3. Open `http://192.168.4.1/` in one browser tab. Include `http://` in the
   address. The watch serves this page directly.
4. Tap the light. Your pet waves on the watch and a speech bubble appears
   above the field on your phone. The light moves and brightens again after
   1.5 seconds. The page shows your pet’s mood, cheer count and time left.

Tap **BACK** or press either button to stop early. The watch also stops
hosting when time runs out, the pet sleeps or power reserve starts. A
cheer cannot extend the visit, change care or earn stars.

## Connection and privacy

The watch accepts one phone at a time. Each visit gets a fresh network
name and WPA2 password. Keep the QR code and password private. Nearby devices can see
the network name and the watch’s Wi-Fi address. Anyone who joins can read
the species, mood, cheer count, latest reply and timers over local HTTP
and send cheers.

The watch [chooses a firefly reply](mind.md) for each accepted tap.
The reply appears as text on the phone. Refreshing the page restores the
same reply and score. Both expire with the visit. The game keeps the
pet’s memories private.

The watch does not join your home network, provide internet access, save
phone details or contact an outside service. If the page stops responding,
check the watch’s countdown and Wi-Fi name. Start a new visit if needed.

## Verification

The [host preview](../crates/familiar-app/examples/wireless.rs) generates
`phone.png` and `phone-key.png` with fictional details. Decode the QR offline
and compare the network name and both password lines. The watch samples
16 random bytes after radio startup and uses five bits from each one.
Never capture the join screen of a live session.

Build with `cargo +esp firmware --locked --features lan`. Run
`cargo +1.96.0 test --locked -p familiar-social cheer` for the
[game rules](../crates/familiar-social/src/cheer.rs) and an
[in-memory visit](../crates/familiar-social/src/cheer/network/tests.rs)
through DHCP, TCP and HTTP. On a phone, tap the light and refresh the page.
Check that the speech bubble and count persist. Try rapid taps, cancel on
the watch, then reconnect for a fresh countdown with no previous reply.
