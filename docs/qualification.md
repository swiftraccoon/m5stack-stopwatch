# Production build warnings

Review these findings alongside the [production checklist](production.md).
Repeat the checks on the candidate selected for signing after toolchain,
linker script, feature or dependency changes.

## Linker permissions

The ESP32-S3 production ELF has one `LOAD` segment marked `RWE` at
`0x42000020`. The linker reports this as RWX. Two types of section
contribute flags to that segment.

| Sections | ELF type and flags | Purpose |
| --- | --- | --- |
| `.rotext_dummy` | `NOBITS WA` | Reserves instruction address space for the flash region occupied by read-only data. The section has no payload bytes. |
| `.text`, `.init`, `.fini` | `PROGBITS AX` | Executable code. None of these sections carries the write flag. |

The generated esp-hal 1.2.3 script `esp32s3.x` places the `NOLOAD` reservation
before `.text` so the instruction and data flash mappings do not overlap.
The stack and mutable data are in separate, non-executable `RW` segments.

The section layout explains the warning. Keep it visible and investigate
any additional writable section in an executable segment.
ELF flags alone cannot establish runtime permissions. Before distribution,
confirm the production bootloader's memory mappings and effective access
permissions on a provisioned fixture.

```sh
. "$HOME/export-esp.sh"
cargo +esp production
elf=target/xtensa-esp32s3-none-elf/production/familiar
xtensa-esp32s3-elf-readelf -lW "$elf"
xtensa-esp32s3-elf-readelf -SW "$elf"
```

## Dependency maintenance

The [CI advisory job](../.github/workflows/ci.yml) leaves informational
warnings visible. A successful job does not close these findings.

| Reported warning | Where it enters the production build | Remaining work |
| --- | --- | --- |
| Nine unsoundness advisories for `heapless 0.8.0` | On the target through `smoltcp 0.12.0` and through `esp-sync 0.3.0` → `embassy-sync 0.6.2` and `0.7.2`. | Upgrade both paths or document a decision for each reported advisory before release. Retest radio and recovery after changes. |
| Unmaintained `paste 1.0.15` | Host procedural macro used by `esp-hal 1.2.3`. | Track removal in esp-hal upgrades and recheck the generated firmware. |
| Unmaintained `unsafe-libyaml 0.2.11` | Host build scripts use `esp-config 0.8.0` → `serde_yaml 0.9.34+deprecated`. | Review changes to build configuration inputs and track a maintained parser through esp-config upgrades. |

The [lockfile](../Cargo.lock) contains both `heapless 0.8.0` and `0.9.4`.
The dependency graph cannot establish which affected operations run on
the watch. Use the [production features](../.cargo/config.toml) to check
the paths below. Repeat with `--edges normal,no-proc-macro` to exclude
host build scripts and macros. Only `heapless` remains of the three packages.

```sh
for package in heapless@0.8.0 paste unsafe-libyaml
do
    cargo +esp tree --locked -p familiar-firmware --target xtensa-esp32s3-none-elf \
        --no-default-features --features lan --edges normal,build --invert "$package"
done
```
