# Nearby playdates and gifts

Open pet details, tap **WATCH → NEARBY**, then choose an activity.
The pet must be awake and out of power reserve. Opening the menu keeps
the radio off. Both watches must choose the same activity.

| Activity | Required feature | Transport | Starts when you |
| --- | --- | --- | --- |
| ESP PLAYDATE | `nearby` | ESP-NOW v4, channel 6 | Tap the activity |
| ESP GIFT SWAP | `nearby` | ESP-NOW v4, channel 6 | Choose a gift |
| BLE GIFT SWAP | `bluetooth` | [Bluetooth LE v4 beacons](bluetooth.md) | Choose a gift |
| WI-FI CHEER | `lan` | [Local browser game](phone.md) | Tap the activity |

The `bluetooth` and `lan` features each include `nearby`. Build all modes
with `cargo +esp firmware --locked --features wireless`. The default image
omits the radio. The [firmware](../crates/familiar-firmware/src/nearby.rs)
runs one mode at a time. Phone cheers use a separate two-minute session
without playdate packets, gifts or stars.

## Which watches can meet?

Use the **same built image** for two development watches. Building the
same revision separately can give each watch a different ELF fingerprint.
[Production](production.md#enroll-a-watch-for-visits) requires an approved
issuer, hardware policy and device certificate. Without enrollment the
only production activity is WI-FI CHEER. Production omits Bluetooth.

| Review label | What the other watch proved |
| --- | --- |
| TEST BUILD | A disposable key signed this exchange and claimed the same ELF fingerprint. This is a development check. Anyone can create a test key and make that claim. |
| SAME RELEASE | The trusted issuer certified the other device key for the same release. |
| COMPATIBLE | The issuer certified another release for the same rules and security version. |

The signed responses prove control of the certified key. The boot chain
and issuer are responsible for restricting its use to approved firmware.
The radio cannot independently measure the other CPU or identify the
human player. Check the pet and gift together before accepting.

## Playing together

Both watches have 15 seconds to meet. Tap **BACK** or press either button
to cancel. Exit, reserve, pet sleep, completion, error or timeout releases
the radio. A new search requires a fresh tap.

Two shy pets say hello, playful pets chase, affectionate pets groom and
mixed pairs show a gift scene. Only a swap sends an actual keepsake.
Each player chooses a copy of **BLOOM**, **BERRY** or **FIREFLY**.
Sending never consumes a quiet-time find.

<img src="images/accept-gift.png" width="210" alt="A kitten offers a bloom from a test build"> <img src="images/visitor.png" width="210" alt="The accepted bloom and a three-star reward">

The radio closes before the visitor appears. Compare the species and
offered gift with the other player. A fresh tap on **ACCEPT** within
15 seconds records the visit locally. Only an accepted gift replaces
the keepsake beside the pet. Restarting or hatching a new pet clears it.
**BACK**, either button, timeout, sleep or power reserve discards an
unaccepted result without affecting memories, stars or the cooldown.

The [watch](../crates/familiar-app/src/nest.rs) awards up to three
stars per accepted meeting, subject to the star cap. All partners, playdates and
swaps share a 30-minute reward cooldown. The cooldown resets on reboot.
Repeat visits still work during the cooldown.

## Watch-to-watch protocol

Both radios use the [same exchange](../crates/familiar-social/src/verification.rs).
ESP-NOW broadcasts a 240-byte frame on channel 6.
[BLE](bluetooth.md#radio-and-privacy) reconstructs it from 12-byte pieces.
All multibyte integers are little endian.

| Bytes | Value |
| --- | --- |
| 0–4 | ASCII `FP`, version 4, phase (Hello 0, Proof 1, Receipt 2), radio (ESP-NOW 1, BLE 2) |
| 5–7 | Fox 0 or Kitten 1, Shy 0, Affectionate 1 or Playful 2, then playdate 0 or gift (Bloom 1, Berry 2, Firefly 3) |
| 8–23 | Fresh nonzero challenge from the [hardware RNG](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/system/random.html) after starting the radio |
| 24–159 | [Device and release certificate](../crates/familiar-social/src/verification/identity.rs) |
| 160–175 | Recipient challenge, zero for Hello |
| 176–239 | Ed25519 signature, zero for Hello |

1. **Hello** advertises bytes 0–159. Each watch checks the certificate,
   pins one address and announcement, and requires distinct keys and
   challenges. Both players must choose the same mode. A targeted proof
   can supply a missed announcement.
2. **Proof** signs ASCII `Familiar/v4/visit`, the phase byte, the sender's
   announcement and the recipient's announcement in that order. Set byte 3
   of both announcements to zero when signing. This binds both challenges,
   identities, releases, pets, gifts and the transport.
3. **Receipt** uses the same signature input with phase 2 after verifying
   the other watch's response. A watch must send its own receipt and verify
   its partner's receipt. Either participant may miss the final packets.
   Repeating receipts for 600 ms on ESP-NOW or 2.2 s on BLE helps both
   watches finish. The original 15-second deadline always wins.

The certificate begins with a domain byte (test 0, production 1), a zero
byte, rule set 1 (u16), security version 1 (u32), 32 bytes of ELF SHA-256
and the 32-byte device public key. An Ed25519 signature covers ASCII
`Familiar/v4/device-and-release` followed by these 72 bytes. Both watches
check the domain, rules, security version and issuer. Test keys self-sign.
The game accepts only a completed, single-use result matching the active
radio and local offer. Invalid credentials or signatures end the search
with **CHECK FAILED**. Earlier protocols cannot open the review screen.

[ESP-NOW](../crates/familiar-firmware/src/nearby/search.rs) retries cached
frames every 110–150 ms, with one send pending at a time. The first
poll after 100 ms without completion ends the search. Cancellation frees
the radio without waiting for a callback.

## Privacy

These broadcasts are public. Nearby observers can see the firmware
fingerprint, pet species, temperament, gift, challenge and public key.
ESP-NOW reveals the watch MAC. A production device key links visits.
BLE uses a fresh private address and test key. Pet seeds, memories,
care and rewards stay local. No background discovery or server is needed.

## Verification

Run `cargo +1.96.0 test --locked -p familiar-social -p familiar-app`.
Host tests exercise signed pairs, wrong builds and issuers, reused replies,
changed offers, dropped fragments, late receipts and missing send callbacks.
A [one-watch check](development.md#watch-checks)
covers setup and teardown. To verify delivery over the air, test every
watch-to-watch mode with two watches. Accept on one and decline on the
other. Check that only the accepting watch keeps the visit. Repeat a
swap before the cooldown ends and confirm the next accepted gift arrives
without extra stars.
