# Production watches

Use the [development image](development.md#firmware-build-and-flash) for an
owner-modifiable watch. Use the production target only to prepare a candidate
for independent signing and qualification. **Do not distribute yet.** The
signing service, provisioned test hardware and update recovery still need
validation. None of the commands below writes to a watch or changes eFuses.

## What a signature covers

The [ESP32-S3 ROM verifies the second-stage bootloader](https://docs.espressif.com/projects/esp-idf/en/latest/esp32s3/security/secure-boot-v2.html).
That bootloader must verify each application under an approved signing key.
The [startup checks](../crates/familiar-firmware/src/production.rs) can
refuse play on an incompletely provisioned board. They cannot establish
who owns its signing key. Check the enrolled public-key digests against
the release authority during manufacturing.

| Interaction | Production policy |
| --- | --- |
| Local care and games | Require the hardware boot and flash policy below. No USB application console or test modes. |
| [Phone game](phone.md) | One short, player-initiated visit. A cheer can animate the pet. It grants no stars, items or care. |
| [Watch visits](social-protocol.md) | Enrolled devices can use ESP-NOW after mutual verification. Without enrollment only phone play is available. Production omits BLE. |

The [build warnings](qualification.md) and on-device checks below remain
release gates. Use the [Espressif security workflow](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/security/security-features-enablement-workflows.html)
when designing the manufacturing process. This repository supplies no
production bootloader, signing service, fuse writer or authenticated updater.

## Prepare signing input

Use the [pinned toolchains](development.md#firmware-build-and-flash). Start in
a clean checkout and use a fresh output directory for each candidate.
Leave `FAMILIAR_PEER_ROOT` unset for a phone-only image. For enrolled
visits, export the approved Ed25519 peer issuer’s **public** key as 64 hex
digits before building. This key is separate from Secure Boot signing.

```sh
. "$HOME/export-esp.sh"
cargo +esp production
espflash partition-table --to-binary partitions-production.csv -o target/partitions-production.bin
espflash save-image --chip esp32s3 --flash-size 16mb \
  --partition-table partitions-production.csv --target-app-partition ota_0 \
  target/xtensa-esp32s3-none-elf/production/familiar target/candidate.bin
cargo +1.96.0 run --locked -p release-image -- target/candidate.bin target/signing
```

Use the [alias](../.cargo/config.toml) exactly. Selecting a Cargo profile
alone does not enable the production checks. The [Rust tool](../tools/release-image/src/main.rs)
requires an unmerged ESP32-S3 app named `familiar-prod`, secure version 1,
the fixed Unix epoch, a nonzero ELF hash, a unique peer policy record,
valid checksums and space for a signature in either slot. It pads the app
to a 64 KiB MMU page, regenerates the image digest and prints the signing
input's SHA-256. These checks catch packaging mistakes.

- Send only the approved `app-unsigned.bin` to the
  [external Secure Boot v2 signer](https://docs.espressif.com/projects/esp-idf/en/latest/esp32s3/security/secure-boot-v2.html#remote-signing-of-images).
  Keep private keys off workstations, devices and CI. Verify the signed
  image independently against the approved public key before installation.
- Generate the [release manifest](../tools/release-image/README.md#after-external-signing)
  from the clean checkout. Rebuild and compare the signing input. Approve
  the manifest digest alongside the signed app and bootloader. The recorded
  metadata alone cannot establish who built or signed the files.
- Use `save-plaintext.bin` only to initialize a **new** pet partition through
  the encrypted provisioning process. Reinstalling it destroys a pet.

## Hardware requirements

Use dedicated manufacturing boards. Permanent eFuse choices can remove
development access and recovery options. Qualify the complete flow before
locking a unit.

- Use a separately signed Secure Boot v2 bootloader with the partition table
  at `0x8000`. Verify it fits below that address including its signature.
  Enroll only approved public-key digests, reserve a rotation path and verify
  revocation policy. The development bootloader is unsuitable.
- Disable direct boot in the manufacturing policy and read back
  [`DIS_DIRECT_BOOT`](https://github.com/espressif/esp-idf/blob/v6.1.1/components/efuse/esp32s3/esp_efuse_table.csv)
  as set on each unit. Startup refuses play if this field is clear, even
  with Secure Boot enabled. Check both download policies with
  `cargo +1.96.0 test --locked -p familiar-drivers esp32s3`.
- Require [release-mode flash encryption](https://docs.espressif.com/projects/esp-idf/en/latest/esp32s3/security/flash-encryption.html)
  with a unique device key. Verify key protection, locked encryption count,
  disabled ROM manual encryption and disabled download caches. The
  [ESP32-S3 field table](https://github.com/espressif/esp-idf/blob/master/components/efuse/esp32s3/esp_efuse_table.csv)
  defines the write-protect bit checked at startup.
- Disable pad JTAG, USB JTAG and the USB serial/JTAG controller. Require
  secure ROM download mode or disabled download mode. Prove a service
  recovery route before removing the last programming interface.
- Use the [two-slot layout](../partitions-production.csv) with an approved
  [update and rollback policy](https://docs.espressif.com/projects/esp-idf/en/latest/esp32s3/api-reference/system/ota.html).
  The slots reserve space. An authenticated updater, healthy-boot confirmation
  and interrupted-update recovery are still required. A secure version
  change can permanently exclude older releases.

## Enroll a watch for visits

A peer-enabled application contains its issuer in a signed policy record.
[Enrollment](../crates/familiar-firmware/src/nearby/enrollment.rs) also
requires the following on an approved production board.

- Reserve ESP32-S3 key block 5 for a **unique** device secret with
  [HMAC upstream purpose 8](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/peripherals/hmac.html).
  Account for flash encryption and boot digest slots first. Verify
  `RD_DIS.BLOCK_KEY5`, `WR_DIS.BLOCK_KEY5` and `WR_DIS.KEY_PURPOSE_5`.
  Include the key's read protection before locking read-disable settings.
- The Ed25519 seed is the 32-byte HMAC-SHA256 output over ASCII
  `Familiar/v4/device-key`. The watch derives it at boot for the menu
  check and again for a visit. The seed and signing key live in RAM and
  are cleared on ordinary drop. Establish the corresponding public key
  and verify possession through a trusted manufacturing fixture.
- Follow the [issuer request and certificate procedure](../tools/release-image/README.md#optional-peer-enrollment)
  with that public key and the approved application. Install the resulting
  sector via encrypted provisioning at `peers`, offset `0xfc0000`. The
  application only reads this sector. A missing or invalid partition,
  credential, device key, issuer or build match disables watch visits.
- Reissue the device certificate on every ELF change. Plan updates and
  rollback together. A certificate for the other slot keeps visits disabled
  until the matching application and credential are present.

[Visit proofs](social-protocol.md#watch-to-watch-protocol) bind the two
device keys, authorized releases, challenges and offers. Only certify
interoperable versions under one rules and security epoch. A new issuer
or epoch separates future groups. There is no online revocation or
individual denylist. A disconnected pair can keep meeting under an older
policy. Keep rewards local.

The HMAC peripheral gives running code a derived secret. It cannot attest
which code requested it. The issuer must validate the signed boot chain,
approved image and key protection before certifying a watch. A compromised
enrolled device could misrepresent its state. The protocol cannot verify
the player's identity, prevent relays or make local scores tamper-proof.

## Encrypted saves

The table reserves 16 sectors at `0xfb0000`. The [adapter](../crates/familiar-firmware/src/storage/encrypted.rs)
requires exactly the [IDF encrypted flag](https://github.com/espressif/esp-idf/blob/master/components/partition_table/gen_esp32part.py)
and an active encryption engine. The pinned bootloader crate interprets the
two data flags in reverse, so the adapter checks the raw value and uses
`esp-storage` encrypted operations directly. The development journal never
opens this format.

[Whole-sector rotation](../crates/familiar-app/src/save/encrypted.rs)
keeps the last verified pet and memories together. The factory save image marks sector 15 at
offset `0xf000` with `FES2-FACTORY-000` to reserve the first write to
sector zero. A complete version 2 checkpoint reserves its successor. This
allows retry after a power cut destroys the destination header. Unknown
data outside that reservation or an unsupported memory schema blocks
writes. Keep the factory marker intact when creating a fresh partition.

The first checkpoint is immediate. Later attempts are ten minutes apart
to limit erase wear. Each boot starts a fresh interval. The checksum detects damage. Encryption
does not prevent replay of an older save, so avoid using local stars as a
competitive balance.

Before release, verify a fresh hatch, sleep, power interruption during
rotation, recovery of the last valid checkpoint and preservation across
a signed update on provisioned boards. Check stack headroom during encrypted
writes. Exercise the refusal path on a dedicated incomplete fixture and
confirm unsigned and revoked builds cannot launch.
