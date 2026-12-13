//! ESP-IDF [application image](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/system/app_image_format.html)
//! framing and [Secure Boot v2 padding](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/security/secure-boot-v2.html#secure-padding).

use familiar_social::verification::policy;
use sha2::{Digest, Sha256};

pub(super) const OTA_SLOT_SIZE: usize = 0x7c0000;
pub(super) const SIGNATURE_SECTOR: usize = 4096;
const MMU_PAGE_SIZE: usize = 65536;
pub(super) const MAX_APP_SIZE: usize =
    (OTA_SLOT_SIZE - SIGNATURE_SECTOR) / MMU_PAGE_SIZE * MMU_PAGE_SIZE;

const HEADER_SIZE: usize = 24;
const SEGMENT_HEADER_SIZE: usize = 8;
const MAX_SEGMENTS: u8 = 16;
const CHECKSUM_BLOCK_SIZE: usize = 16;
const DIGEST_SIZE: usize = 32;
const TOO_LARGE: &str = "application and signature sector exceed the production OTA slot";

pub(super) fn check_signing_input(app: &[u8]) -> Result<(), &'static str> {
    if app.len() > MAX_APP_SIZE || !app.len().is_multiple_of(MMU_PAGE_SIZE) {
        return Err("expected a padded signing input that fits the production slot");
    }
    verify(app)?;
    // The first segment holds the validated application descriptor.
    let descriptor = &app[HEADER_SIZE + SEGMENT_HEADER_SIZE..];
    if !descriptor[80..96].starts_with(b"00:00:00\0")
        || !descriptor[96..112].starts_with(b"1970-01-01\0")
    {
        return Err("production descriptor must use the Unix epoch");
    }
    Ok(())
}

/// Only inspect the checked first (DROM) segment. The descriptor's ELF
/// fingerprint is also what the watch reads after boot.
pub(super) fn installed_policy(app: &[u8]) -> Result<(Option<[u8; 32]>, [u8; 32]), &'static str> {
    check_signing_input(app)?;
    let length = u32::from_le_bytes(app[28..32].try_into().unwrap()) as usize;
    let segment = &app[32..32 + length];
    let build = segment[144..176].try_into().unwrap();
    if build == [0; 32] {
        return Err("missing ELF digest");
    }
    let mut markers = segment
        .windows(size_of::<policy::Record>())
        .filter(|rec| rec.starts_with(policy::TAG) && rec.ends_with(policy::END));
    let record: &policy::Record = markers
        .next()
        .ok_or("missing signed peer policy")?
        .try_into()
        .unwrap();
    if markers.next().is_some() {
        return Err("ambiguous peer policy");
    }
    let issuer = if *record == policy::record(None) {
        None
    } else {
        Some(policy::issuer(record).ok_or("invalid peer issuer")?)
    };
    Ok((issuer, build))
}

pub(super) fn peer_identity(app: &[u8]) -> Result<([u8; 32], [u8; 32]), &'static str> {
    let (issuer, build) = installed_policy(app)?;
    Ok((
        issuer.ok_or("phone-only images cannot enroll peers")?,
        build,
    ))
}

pub(super) fn pad_for_signing(app: &mut Vec<u8>) -> Result<(), &'static str> {
    if app.len() > MAX_APP_SIZE {
        return Err(TOO_LARGE);
    }
    let footer = verify(app)?;
    if app.len().is_multiple_of(MMU_PAGE_SIZE) {
        return Ok(());
    }
    if app[1] == MAX_SEGMENTS {
        return Err("no segment available for secure padding");
    }

    // Match esptool --secure-pad-v2. IDF looks for the signature at the
    // next sector after the parsed image, so padding belongs inside it.
    let unpadded = footer.offset + SEGMENT_HEADER_SIZE + CHECKSUM_BLOCK_SIZE + DIGEST_SIZE;
    let padded = unpadded.next_multiple_of(MMU_PAGE_SIZE);
    if padded > MAX_APP_SIZE {
        return Err(TOO_LARGE);
    }
    let padding = (padded - unpadded) as u32;
    app.truncate(footer.offset);
    app[1] += 1;
    app.extend_from_slice(&0u32.to_le_bytes()); // Address zero marks a padding segment.
    app.extend_from_slice(&padding.to_le_bytes());
    app.resize(padded - DIGEST_SIZE - 1, 0);
    // Zero bytes leave the XOR of all segment data unchanged.
    app.push(footer.checksum);
    app.extend_from_slice(&Sha256::digest(app.as_slice()));
    Ok(())
}

struct Footer {
    offset: usize,
    checksum: u8,
}

fn verify(app: &[u8]) -> Result<Footer, &'static str> {
    let (header, mut rest) = app
        .split_at_checked(HEADER_SIZE)
        .ok_or("truncated image header")?;
    if header[0] != 0xe9 || header[12..14] != 9u16.to_le_bytes() {
        return Err("expected a raw ESP32-S3 application from espflash save-image");
    }
    if !(1..=MAX_SEGMENTS).contains(&header[1]) || header[23] != 1 {
        return Err("invalid segment count or missing image hash flag");
    }

    let mut checksum = 0xef;
    for index in 0..header[1] {
        let (segment_header, body) = rest
            .split_at_checked(SEGMENT_HEADER_SIZE)
            .ok_or("truncated segment header")?;
        let size = u32::from_le_bytes(segment_header[4..].try_into().expect("four length bytes"));
        if !size.is_multiple_of(4) {
            return Err("unaligned segment length");
        }
        let (segment, remaining) = body
            .split_at_checked(size as usize)
            .ok_or("truncated segment")?;
        if index == 0 {
            check_descriptor(segment)?;
        }
        checksum = segment.iter().fold(checksum, |sum, byte| sum ^ byte);
        rest = remaining;
    }

    let offset = app.len() - rest.len();
    let padding = CHECKSUM_BLOCK_SIZE - 1 - offset % CHECKSUM_BLOCK_SIZE;
    if rest.len() != padding + 1 + DIGEST_SIZE {
        return Err("expected exactly one unsigned app with an appended SHA-256");
    }
    if rest[..padding].iter().any(|&byte| byte != 0) || rest[padding] != checksum {
        return Err("incorrect segment checksum or footer padding");
    }
    let (contents, digest) = app.split_at(app.len() - DIGEST_SIZE);
    if digest != Sha256::digest(contents).as_slice() {
        return Err("image SHA-256 mismatch");
    }
    Ok(Footer { offset, checksum })
}

fn check_descriptor(segment: &[u8]) -> Result<(), &'static str> {
    if segment.len() < 256 || segment[..4] != 0xabcd_5432u32.to_le_bytes() {
        return Err("missing ESP-IDF app descriptor, use save-image without --merge");
    }
    // The descriptor stores log2(page size) immediately after the two
    // 16-bit eFuse revision fields. The signature covers this whole page.
    if u32::from(segment[180]) != MMU_PAGE_SIZE.ilog2() {
        return Err("expected 64 KiB MMU pages for production padding");
    }
    let mut name = [0u8; 32];
    let project = b"familiar-prod";
    name[..project.len()].copy_from_slice(project);
    if segment[48..80] != name || segment[4..8] != 1u32.to_le_bytes() {
        return Err("expected familiar-prod with secure version 1");
    }
    Ok(())
}
