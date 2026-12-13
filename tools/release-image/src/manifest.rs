//! Record the source and assembled artifacts for independent release review.
//! Digest and framing checks leave RSA-PSS verification to the release authority.

use std::env;
use std::error::Error;
use std::fmt::Write;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::{image, print_digest, write_new};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TABLE: &str = "partitions-production.csv";
const TABLE_OFFSET: usize = 0x8000;
const RECIPE: &str = "cargo +esp production
espflash partition-table --to-binary partitions-production.csv -o target/partitions-production.bin
espflash save-image --chip esp32s3 --flash-size 16mb --partition-table partitions-production.csv --target-app-partition ota_0 target/xtensa-esp32s3-none-elf/production/familiar target/candidate.bin
cargo +1.96.0 run --locked -p release-image -- target/candidate.bin target/signing";

pub(super) fn write(
    unsigned: &Path,
    signed: &Path,
    table: &Path,
    bootloader: &Path,
    sdkconfig: &Path,
    output: &Path,
) -> Result<()> {
    let revision = clean_revision()?;
    let mut receipt = format!("format=familiar-release-v1\n{revision}\nsource_date_epoch=0\n");
    let root = env::var_os("FAMILIAR_PEER_ROOT");
    let root = root
        .as_deref()
        .map(|v| v.to_str().ok_or("non-ASCII peer root"))
        .transpose()?;
    for (name, program, args) in [
        ("rustc.esp", "rustc", &["+esp", "-vV"][..]),
        ("cargo.esp", "cargo", &["+esp", "--version"]),
        ("rustc.host", "rustc", &["+1.96.0", "-vV"]),
        ("cargo.host", "cargo", &["+1.96.0", "--version"]),
        ("espflash", "espflash", &["--version"]),
    ] {
        let version = String::from_utf8(run(program, args)?)?;
        writeln!(
            receipt,
            "{name}={}",
            version.lines().collect::<Vec<_>>().join(" | ")
        )?;
    }
    for (i, step) in RECIPE.lines().enumerate() {
        writeln!(receipt, "build.{}={step}", i + 1)?;
    }
    fingerprint(&mut receipt, "recipe", RECIPE.as_bytes());
    for path in [
        "rust-toolchain.toml",
        "Cargo.lock",
        "Cargo.toml",
        ".cargo/config.toml",
        "espflash.toml",
        "crates/familiar-firmware/Cargo.toml",
        TABLE,
    ] {
        fingerprint(&mut receipt, path, &fs::read(path)?);
    }

    let expected = run(
        "espflash",
        &[
            "partition-table",
            "--skip-update-check",
            "--to-binary",
            TABLE,
        ],
    )?;
    let binary = read(table, 4096)?;
    check_table(&binary, &expected)?;
    let sdkconfig = fs::read(sdkconfig).map_err(|e| format!("{} ({e})", sdkconfig.display()))?;
    if !std::str::from_utf8(&sdkconfig)?
        .lines()
        .any(|line| line.starts_with("CONFIG_") && line.contains('='))
    {
        return Err("expected the ESP-IDF sdkconfig used for the bootloader".into());
    }
    let bootloader = read(bootloader, TABLE_OFFSET)?;
    let unsigned = read(unsigned, image::MAX_APP_SIZE)?;
    let signed = read(signed, image::OTA_SLOT_SIZE)?;
    check_images(&unsigned, &signed, &bootloader)?;
    let (embedded, build) = image::installed_policy(&unsigned)?;
    record_root(&mut receipt, root, embedded)?;
    write!(receipt, "app.elf.sha256=")?;
    for b in build {
        write!(receipt, "{b:02x}")?;
    }
    receipt.push('\n');
    for (role, bytes) in [
        ("partition_table", binary),
        ("sdkconfig", sdkconfig),
        ("bootloader.signed", bootloader),
        ("app.unsigned", unsigned),
        ("app.signed", signed),
    ] {
        fingerprint(&mut receipt, role, &bytes);
    }
    if clean_revision()? != revision {
        return Err("source revision changed while collecting the manifest".into());
    }
    write_new(output, receipt.as_bytes())?;
    print_digest(output, receipt.as_bytes())?;
    Ok(())
}

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("{} ({e})", path.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(format!("invalid size for {}", path.display()).into());
    }
    Ok(bytes)
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(program).args(args).output()?;
    if !output.status.success() {
        return Err(format!(
            "{program} failed {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(output.stdout)
}

fn clean_revision() -> Result<String> {
    if !run("git", &["rev-parse", "--show-prefix"])?
        .trim_ascii()
        .is_empty()
    {
        return Err("run the manifest command from the repository root".into());
    }
    let status = run(
        "git",
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    require_clean(&status)?;
    let commit = String::from_utf8(run("git", &["rev-parse", "--verify", "HEAD"])?)?;
    let tree = String::from_utf8(run("git", &["rev-parse", "--verify", "HEAD^{tree}"])?)?;
    Ok(format!(
        "commit={}\ntree={}\nclean=true",
        commit.trim(),
        tree.trim()
    ))
}

fn require_clean(status: &[u8]) -> Result<()> {
    if status.is_empty() {
        return Ok(());
    }
    Err("release requires a clean source tree including untracked files".into())
}

fn fingerprint(receipt: &mut String, name: &str, bytes: &[u8]) {
    writeln!(receipt, "{name}.bytes={}", bytes.len()).unwrap();
    write!(receipt, "{name}.sha256=").unwrap();
    for byte in Sha256::digest(bytes) {
        write!(receipt, "{byte:02x}").unwrap();
    }
    receipt.push('\n');
}

fn record_root(receipt: &mut String, root: Option<&str>, embedded: Option<[u8; 32]>) -> Result<()> {
    let supplied = root
        .map(|hex| {
            familiar_social::verification::issuer_key(hex)
                .ok_or("expected a 32-byte Ed25519 issuer in hex")
        })
        .transpose()?;
    if supplied != embedded {
        return Err("FAMILIAR_PEER_ROOT differs from signed app policy".into());
    }
    let Some((root, bytes)) = root.zip(supplied) else {
        receipt.push_str("peer_root=none\n");
        return Ok(());
    };
    writeln!(receipt, "peer_root={}", root.to_ascii_lowercase())?;
    fingerprint(receipt, "peer_root", &bytes);
    Ok(())
}

fn check_table(binary: &[u8], expected: &[u8]) -> Result<()> {
    if binary.is_empty() || binary != expected {
        return Err("partition binary differs from partitions-production.csv".into());
    }
    Ok(())
}

fn check_images(unsigned: &[u8], signed: &[u8], bootloader: &[u8]) -> Result<()> {
    image::check_signing_input(unsigned)?;
    if signed.len() != unsigned.len() + image::SIGNATURE_SECTOR || !signed.starts_with(unsigned) {
        return Err("signed application body differs from the padded signing input".into());
    }
    if bootloader.len() > TABLE_OFFSET
        || bootloader.first() != Some(&0xe9)
        || bootloader.get(12..14) != Some(&9u16.to_le_bytes())
    {
        return Err("expected a signed ESP32-S3 bootloader below 0x8000".into());
    }
    check_signature_sector(signed)?;
    check_signature_sector(bootloader)
}

// ESP-IDF Secure Boot v2 RSA layout. Check every populated block against
// the exact padded body. This is format validation only.
fn check_signature_sector(image: &[u8]) -> Result<()> {
    const BLOCK: usize = 1216;
    const CRC: usize = 1196;
    if image.len() <= image::SIGNATURE_SECTOR
        || !image.len().is_multiple_of(image::SIGNATURE_SECTOR)
    {
        return Err("missing or unaligned signature sector".into());
    }
    let (body, mut remaining) = image.split_at(image.len() - image::SIGNATURE_SECTOR);
    let digest = Sha256::digest(body);
    if remaining[0] == 0xff {
        return Err("empty signature sector".into());
    }
    while remaining.len() >= BLOCK && remaining[0] != 0xff {
        let (block, rest) = remaining.split_at(BLOCK);
        if block[..4] != [0xe7, 2, 0, 0]
            || block[4..36] != digest[..]
            || block[CRC..CRC + 4] != crc32(&block[..CRC]).to_le_bytes()
            || block[CRC + 4..].iter().any(|&byte| byte != 0)
        {
            return Err("invalid signature block structure, checksum or body digest".into());
        }
        remaining = rest;
    }
    if remaining.iter().any(|&byte| byte != 0xff) {
        return Err("invalid signature sector padding".into());
    }
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    // Framing only. There are no signing keys or real signatures in this fixture.
    fn framed(body: &[u8]) -> Vec<u8> {
        let mut bytes = body.to_vec();
        let mut block = [0; 1216];
        block[..4].copy_from_slice(&[0xe7, 2, 0, 0]);
        block[4..36].copy_from_slice(&Sha256::digest(body));
        let sum = crc32(&block[..1196]);
        block[1196..1200].copy_from_slice(&sum.to_le_bytes());
        bytes.extend_from_slice(&block);
        bytes.resize(body.len() + image::SIGNATURE_SECTOR, 0xff);
        bytes
    }

    #[test]
    fn both_images_need_matching_bodies_and_complete_signature_sectors() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let mut app = crate::tests::application(256, 0);
        let mut boot = app.clone();
        boot.resize(4096, 0xff);
        let boot = framed(&boot);
        assert!(check_images(&app, &framed(&app), &boot).is_err());
        image::pad_for_signing(&mut app).unwrap();
        let signed = framed(&app);
        check_images(&app, &signed, &boot).unwrap();
        for at in [
            0,
            app.len() - 1,
            app.len(),
            app.len() + 4,
            app.len() + 1196,
            signed.len() - 1,
        ] {
            let mut wrong = signed.clone();
            wrong[at] ^= 1;
            assert!(check_images(&app, &wrong, &boot).is_err());
        }
        for size in [0, 4096, signed.len() - 1, signed.len() + 1] {
            let mut wrong = signed.clone();
            wrong.resize(size, 0xff);
            assert!(check_images(&app, &wrong, &boot).is_err());
        }
        for size in [0, 4096, boot.len() - 1, TABLE_OFFSET + 4096] {
            let mut wrong = boot.clone();
            wrong.resize(size, 0xff);
            assert!(check_images(&app, &signed, &wrong).is_err());
        }
        let mut wrong = boot;
        wrong[40] ^= 1;
        assert!(check_images(&app, &signed, &wrong).is_err());
    }

    #[test]
    fn manifest_refuses_a_different_build_epoch_even_with_correct_digests() {
        let mut app = crate::tests::application(256, 0);
        app[112] ^= 1;
        let checksum = app.len() - 33;
        app[checksum] ^= 1;
        let hash = Sha256::digest(&app[..checksum + 1]);
        app[checksum + 1..].copy_from_slice(&hash);
        image::pad_for_signing(&mut app).unwrap();
        assert!(image::check_signing_input(&app).is_err());
    }

    #[test]
    fn mismatched_partitions_and_dirty_sources_are_refused() {
        assert!(check_table(&[1, 2], &[1, 2]).is_ok());
        assert!(check_table(&[1, 2], &[1, 3]).is_err());
        assert!(check_table(&[], &[]).is_err());
        assert!(require_clean(b"").is_ok());
        for status in [b"M  new\n", b" M new\n", b"?? new\n"] {
            assert!(require_clean(status).is_err());
        }
    }

    #[test]
    fn the_peer_root_fingerprint_covers_the_decoded_public_bytes() {
        let mut receipt = String::new();
        record_root(&mut receipt, None, None).unwrap();
        assert_eq!(receipt, "peer_root=none\n");
        receipt.clear();
        let issuer = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let key = familiar_social::verification::issuer_key(issuer).unwrap();
        assert!(record_root(&mut receipt, Some(issuer), None).is_err());
        assert!(record_root(&mut receipt, None, Some(key)).is_err());
        record_root(&mut receipt, Some(issuer), Some(key)).unwrap();
        assert!(receipt.contains(
            "peer_root.sha256=21fe31dfa154a261626bf854046fd2271b7bed4b6abe45aa58877ef47f9721b9"
        ));
        for root in ["00".repeat(31), "0G".repeat(32), "00".repeat(33)] {
            assert!(record_root(&mut receipt, Some(&root), None).is_err());
        }
    }

    #[test]
    fn artifacts_must_exist_and_output_is_never_reused() {
        let file = env::temp_dir().join(format!("familiar-manifest-{}", std::process::id()));
        assert!(read(&file, 5).is_err());
        write_new(&file, b"first").unwrap();
        assert!(write_new(&file, b"other").is_err());
        assert!(read(&file, 4).is_err());
        assert_eq!(read(&file, 5).unwrap(), b"first");
        fs::remove_file(file).unwrap();
    }
}
