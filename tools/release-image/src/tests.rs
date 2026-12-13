use super::*;

#[test]
fn both_ota_slots_and_the_encrypted_save_match_the_packaging_limits() {
    let mut slots = Vec::new();
    let mut saves = Vec::new();
    let mut peers = Vec::new();
    for line in include_str!("../../../partitions-production.csv").lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let fields: Vec<_> = line.split(',').map(str::trim).collect();
        let hex = |s: &str| usize::from_str_radix(s.trim_start_matches("0x"), 16).unwrap();
        match fields.as_slice() {
            [_, "app", subtype, offset, size, ""] => slots.push((*subtype, hex(offset), hex(size))),
            ["familiar", "data", "undefined", offset, size, "encrypted"] => {
                saves.push((hex(offset), hex(size)));
            }
            ["peers", "data", "undefined", offset, size, "encrypted"] => {
                peers.push((hex(offset), hex(size)))
            }
            [_, "data", _, _, _, _] => {}
            _ => panic!("unexpected production partition {line}"),
        }
    }
    let capacity = image::OTA_SLOT_SIZE;
    assert_eq!(
        slots,
        [
            ("ota_0", 0x10000, capacity),
            ("ota_1", 0x10000 + capacity, capacity)
        ]
    );
    assert_eq!(saves, [(0xfb0000, SAVE_SIZE)]);
    assert_eq!(peers, [(saves[0].0 + SAVE_SIZE, 4096)]);
    assert!(slots[1].1 + capacity <= saves[0].0);
}

// Build the same header, one DROM segment and footer as espflash save-image.
pub(super) fn application(segment_size: usize, extra_segments: u8) -> Vec<u8> {
    fixture(segment_size, extra_segments, [0; 32], [3; 32])
}

pub(crate) fn peer_app(issuer: [u8; 32], build: [u8; 32]) -> Vec<u8> {
    let mut app = fixture(256, 0, issuer, build);
    image::pad_for_signing(&mut app).unwrap();
    app
}

fn fixture(segment_size: usize, extra_segments: u8, issuer: [u8; 32], build: [u8; 32]) -> Vec<u8> {
    let mut app = vec![0u8; 32 + segment_size];
    app[0] = 0xe9;
    app[1] = 1 + extra_segments;
    app[12] = 9;
    app[23] = 1;
    app[24..28].copy_from_slice(&0x3c00_0020u32.to_le_bytes());
    app[28..32].copy_from_slice(&(segment_size as u32).to_le_bytes());
    app[32..36].copy_from_slice(&0xabcd_5432u32.to_le_bytes());
    app[36] = 1;
    app[80..93].copy_from_slice(b"familiar-prod");
    app[112..120].copy_from_slice(b"00:00:00");
    app[128..138].copy_from_slice(b"1970-01-01");
    app[32 + 180] = 16;
    app[176..208].copy_from_slice(&build);
    app[224..288].copy_from_slice(&familiar_social::verification::policy::record(None));
    app[240..272].copy_from_slice(&issuer);
    let mut checksum = app[32..].iter().fold(0xef, |sum, byte| sum ^ byte);
    for index in 0..extra_segments {
        app.extend_from_slice(&[0, 0, 0, 0, 4, 0, 0, 0, index, 0, 0, 0]);
        checksum ^= index;
    }
    while app.len() % 16 != 15 {
        app.push(0);
    }
    app.push(checksum);
    app.extend_from_slice(&Sha256::digest(&app));
    app
}

#[test]
fn only_peer_enabled_images_with_a_build_digest_can_request_credentials() {
    let issuer = familiar_social::verification::issuer_key(
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
    )
    .unwrap();
    assert_eq!(
        image::peer_identity(&peer_app(issuer, [4; 32])),
        Ok((issuer, [4; 32]))
    );
    assert!(image::peer_identity(&peer_app([0; 32], [4; 32])).is_err());
    assert!(image::installed_policy(&peer_app(issuer, [0; 32])).is_err());
    let mut missing = fixture(256, 0, issuer, [4; 32]);
    missing[224] ^= 1;
    let checksum = missing.len() - 33;
    missing[checksum] ^= 1;
    let hash = Sha256::digest(&missing[..=checksum]);
    missing[checksum + 1..].copy_from_slice(&hash);
    image::pad_for_signing(&mut missing).unwrap();
    assert!(image::installed_policy(&missing).is_err());
}

#[test]
fn secure_padding_is_a_segment_before_the_checksum_and_digest() {
    for size in [256, 260, 264, 268, 65536] {
        let raw = application(size, 2);
        let mut app = raw.clone();
        image::pad_for_signing(&mut app).unwrap();
        let end = 32 + size + 2 * (8 + 4);
        assert_eq!(app.len(), raw.len().next_multiple_of(65536));
        assert_eq!(app[1], 4);
        assert_eq!(app[2..end], raw[2..end]);
        assert_eq!(app[end..end + 4], [0; 4]);
        let padding = u32::from_le_bytes(app[end + 4..end + 8].try_into().unwrap()) as usize;
        assert_eq!(end + 8 + padding + 16 + 32, app.len());
        assert!(app[end + 8..app.len() - 33].iter().all(|&byte| byte == 0));
        assert_eq!(app[app.len() - 33], raw[raw.len() - 33]);
        let (contents, digest) = app.split_at(app.len() - 32);
        assert_eq!(digest, Sha256::digest(contents).as_slice());
    }
}

#[test]
fn rejects_wrong_chip_descriptor_project_name_or_secure_version() {
    for (offset, value) in [
        (0, 0),
        (1, 0),
        (1, 17),
        (12, 5),
        (13, 1),
        (23, 0),
        (23, 2),
        (32, 0),
        (36, 0),
        (39, 1),
        (89, b'd'),
        (93, b'x'),
        (111, b'x'),
        (32 + 180, 15),
    ] {
        let mut app = application(256, 0);
        app[offset] = value;
        let checksum = app.len() - 33;
        app[checksum] = app[32..288].iter().fold(0xef, |sum, byte| sum ^ byte);
        let (contents, hash) = app.split_at_mut(checksum + 1);
        hash.copy_from_slice(&Sha256::digest(contents));
        assert!(image::pad_for_signing(&mut app).is_err(), "offset {offset}");
    }
}

#[test]
fn rejects_truncation_malformed_lengths_and_trailing_data() {
    let app = application(256, 1);
    for end in 0..app.len() {
        assert!(image::pad_for_signing(&mut app[..end].to_vec()).is_err());
    }
    for length in [0u32, 252, 255, 4096, u32::MAX - 3, u32::MAX] {
        let mut broken = app.clone();
        broken[28..32].copy_from_slice(&length.to_le_bytes());
        assert!(image::pad_for_signing(&mut broken).is_err());
    }
    for extra in [1, 4096, 65536] {
        let mut merged = app.clone();
        merged.resize(app.len() + extra, 0xff);
        assert!(image::pad_for_signing(&mut merged).is_err());
    }
}

#[test]
fn rejects_corrupt_checksum_even_with_a_matching_hash() {
    let mut app = application(256, 0);
    let (contents, hash) = app.split_at_mut(304);
    contents[303] ^= 1;
    hash.copy_from_slice(&Sha256::digest(contents));
    assert!(image::pad_for_signing(&mut app).is_err());
}

#[test]
fn rejects_corrupt_hash_and_images_without_space_for_a_padding_segment() {
    let mut app = application(256, 0);
    *app.last_mut().unwrap() ^= 1;
    assert!(image::pad_for_signing(&mut app).is_err());
    assert!(image::pad_for_signing(&mut application(256, 15)).is_err());
}

#[test]
fn keeps_the_last_aligned_page_that_leaves_room_for_a_signature() {
    const LAST_PAGE_END: usize = 0x7b0000;
    assert_eq!(image::MAX_APP_SIZE, LAST_PAGE_END);
    let mut app = application(LAST_PAGE_END - 32 - 16 - 32, 0);
    let original = app.clone();
    image::pad_for_signing(&mut app).unwrap();
    assert_eq!(app, original);
    app.push(0);
    assert!(image::pad_for_signing(&mut app).is_err());
}

#[test]
fn only_creates_fresh_outputs_after_validation() -> Result<(), Box<dyn Error>> {
    let root = env::temp_dir().join(format!("familiar-release-{}", std::process::id()));
    fs::create_dir(&root)?;
    let input = root.join("app.bin");
    let output = root.join("release");
    fs::write(&input, b"invalid input")?;
    assert!(prepare(&input, &output).is_err());
    assert!(!output.exists());

    let raw = application(256, 0);
    fs::write(&input, &raw)?;
    prepare(&input, &output)?;
    assert_eq!(fs::read(&input)?, raw);
    assert_eq!(fs::read(output.join("app-unsigned.bin"))?.len(), 65536);
    let mut expected = vec![0xff; 65536];
    expected[0xf000..0xf010].copy_from_slice(b"FES2-FACTORY-000");
    assert_eq!(fs::read(output.join("save-plaintext.bin"))?, expected);
    assert!(prepare(&input, &output).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}
