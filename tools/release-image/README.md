# Prepare and record a production image

Run from a clean checkout at the repository root with the
[production toolchains](../../docs/production.md#prepare-signing-input).
The tool accepts no private keys and never writes to a watch.

## Before signing

Follow the [production build](../../docs/production.md#prepare-signing-input)
through `espflash save-image`, then choose a fresh output directory.

```sh
cargo +1.96.0 run --locked -p release-image -- target/candidate.bin target/signing
```

The tool prints the SHA-256 of `app-unsigned.bin`. Send that file to the
release authority. The separate `save-plaintext.bin` is for initial encrypted
provisioning only. Reinstalling it destroys the pet.

## After external signing

Keep the original checkout and build environment. If the firmware build
used `FAMILIAR_PEER_ROOT`, keep the same 64 hexadecimal digits exported.
The tool checks the setting against the app's embedded policy. It records
the ELF fingerprint, public root and SHA-256 of the root's 32 decoded bytes.
For phone-only builds, leave the variable unset to record `peer_root=none`.

Supply the padded input, signed app, partition binary, signed second-stage
bootloader, its ESP-IDF `sdkconfig`, and a fresh manifest path in this order.
Place external artifacts outside the checkout or under ignored `target/`.

```sh
cargo +1.96.0 run --locked -p release-image -- manifest \
  target/signing/app-unsigned.bin target/signed/app.bin \
  target/partitions-production.bin target/signed/bootloader.bin \
  target/signed/sdkconfig target/release-manifest.txt
```

The command prints the manifest's SHA-256. Archive the text and digest
with the signed artifacts. Each line uses `key=value` with the first equals
sign as the separator. Paths and the current time stay out of the receipt.

- Git must report a clean tree, including untracked files. The manifest
  records the commit and tree IDs, installed Rust and espflash versions,
  build recipe and hashes of the toolchain, Cargo and flash configuration.
- The app descriptor must use the Unix epoch. The signed body must equal
  the padded input byte for byte. Both signed images must fit their regions
  and have [Secure Boot v2 signature sectors](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/security/secure-boot-v2.html#signature-block-format)
  with matching image digests, block checksums and padding.
- The supplied partition binary must match a fresh conversion of
  `partitions-production.csv`. The receipt includes byte lengths and SHA-256
  digests for both tables, both app files, the bootloader and its configuration.

## Independent checks

The manifest is unsigned. Format checks cannot verify RSA-PSS signatures,
the enrolled signing authority or the device's provisioning state. Verify
signatures independently and bind the manifest digest to the release approval.
Rebuild from the recorded revision and compare the unsigned hash. The
receipt describes the checkout and installed tools at collection time.
It cannot prove which tools or configuration produced a supplied binary.

## Optional peer enrollment

Use the approved release's padded signing input and the watch's **32 raw
Ed25519 public key bytes**. Keep private keys and device secrets outside this
tool. Both commands read the peer issuer and ELF fingerprint from the app,
require a fresh output file and print its SHA-256.

```sh
cargo +1.96.0 run --locked -p release-image -- peer-request \
  target/signing/app-unsigned.bin target/device.pub target/request.bin
```

Before authorizing a request, the peer issuer must independently verify the
signed release, match its body to the padded input, check the embedded issuer
against the approved root and confirm the device owns the authorized public
key. Regenerate the request from those inputs and compare the exact bytes.
The issuer signs the **entire binary request** with Ed25519. The printed
digest is for record keeping.

Supply the detached signature as exactly 64 raw bytes.

```sh
cargo +1.96.0 run --locked -p release-image -- peer-certificate \
  target/signing/app-unsigned.bin target/device.pub target/request.sig \
  target/peers-plaintext.bin
```

The command reconstructs the request and verifies the signature before
writing the 136-byte certificate followed by `0xff` padding to 4096 bytes.
The plaintext file is for the encrypted `peers` partition of that watch
and release. Repeat enrollment when the device key or ELF fingerprint changes.
