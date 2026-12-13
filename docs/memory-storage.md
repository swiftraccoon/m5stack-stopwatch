# Pet memories on flash

The [journal](development.md#pet-saves) reads existing pets in place. An
older build will refuse to save once it encounters a memory record. Back up
the partition before upgrading if you may return to that build.

## Write budget

Each sector holds 128 slots. An empty memory costs no extra slots. A changed
memory uses one extra slot at the next normal checkpoint, including when the
same pet forgets everything. An unchanged memory travels with the first save
in each sector so erasing the previous sector is safe. That leaves 127 pet
checkpoints per sector for a pet whose memories stay the same, or 64 when
every checkpoint changes memory. A pair always stays in one sector.

## Recovery

The optional 32-byte slot directly follows its pet. All integers are little-endian.

| Bytes | Meaning |
| --- | --- |
| 0–3 | `FAM` and tag `0x05` |
| 4–7 | Pet checkpoint generation |
| 8–11 | Pet seed |
| 12–27 | Session memory, all zeros to clear |
| 28–31 | CRC-32/ISO-HDLC over bytes 0–27 |

The first byte of the 16-byte payload is schema 1. Bytes 1–3 hold six
four-bit activity counters. Bytes 4–12 store the three most recent
distinct events, newest first, as a fixed ID and the pet's age in ticks
saturated at 65,535. The last three bytes hold inter-clap gaps. Keep
[these IDs](../crates/familiar-app/src/mind/memory.rs) stable when editing
dialogue. Empty slots use zeros.

An all-zero payload clears the memory. A different schema in any record
with a valid checksum makes the journal read-only, even when that record
belongs to an older pet. The watch can resume the pet, shows NOT SAVED and
leaves the partition intact. Use firmware that understands the schema to
resume saving.

The writer programs the pet payload, writes and verifies the memory, then
publishes the pet header. A power cut before publication leaves the previous
checkpoint intact. Recovery accepts a memory only beside a committed pet
with the same seed and generation. A retry can reuse a generation without
adopting the abandoned memory. A seed change starts a fresh history.

Run `cargo +1.96.0 test --locked -p familiar-app --lib save::` to check
power cuts at each byte, sector rotation, readback errors and legacy saves.
