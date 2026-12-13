//! Prepare a public device claim or package the issuer's detached signature.
//! Both commands derive the claim from the same padded application and key.

use std::error::Error;
use std::path::Path;

use familiar_social::verification::EnrollmentRequest;

use crate::{image, manifest::read, print_digest, write_new};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(super) fn request(unsigned: &Path, device_key: &Path, output: &Path) -> Result<()> {
    let claim = enrollment(unsigned, device_key)?;
    write_new(output, claim.message())?;
    print_digest(output, claim.message())?;
    Ok(())
}

pub(super) fn certificate(
    unsigned: &Path,
    device_key: &Path,
    signature: &Path,
    output: &Path,
) -> Result<()> {
    let claim = enrollment(unsigned, device_key)?;
    let certificate = claim
        .certificate(raw_bytes(signature)?)
        .ok_or("peer signature does not match the issuer, release and device key")?;
    let mut partition = [0xff; 4096];
    partition[..certificate.len()].copy_from_slice(&certificate);
    write_new(output, &partition)?;
    print_digest(output, &partition)?;
    Ok(())
}

fn enrollment(unsigned: &Path, device_key: &Path) -> Result<EnrollmentRequest> {
    let app = read(unsigned, image::MAX_APP_SIZE)?;
    let (issuer, build) = image::peer_identity(&app)?;
    EnrollmentRequest::new(issuer, raw_bytes(device_key)?, build)
        .ok_or_else(|| "invalid peer issuer, device key or release fingerprint".into())
}

fn raw_bytes<const N: usize>(path: &Path) -> Result<[u8; N]> {
    read(path, N)?
        .try_into()
        .map_err(|_| format!("expected {N} raw bytes in {}", path.display()).into())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ed25519_dalek::{Signer, SigningKey};

    use super::*;
    use crate::tests::peer_app;

    #[test]
    fn only_the_approved_device_and_build_can_use_a_detached_signature() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("familiar-peer-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let app = dir.join("app.bin");
        let key = dir.join("device.pub");
        let message = dir.join("request.bin");
        let signature = dir.join("signature.bin");
        let output = dir.join("peers.bin");

        // Synthetic keys used only by this host test. The CLI receives public bytes.
        let issuer = SigningKey::from_bytes(&[9; 32]);
        let public = |n| SigningKey::from_bytes(&[n; 32]).verifying_key().to_bytes();
        let release = peer_app(public(9), [3; 32]);
        fs::write(&app, &release)?;
        let device = public(1);
        fs::write(&key, device)?;
        request(&app, &key, &message)?;
        let claim = EnrollmentRequest::new(public(9), device, [3; 32]).unwrap();
        assert_eq!(fs::read(&message)?, claim.message());
        assert!(request(&app, &key, &message).is_err());
        let signed = issuer.sign(&fs::read(&message)?).to_bytes();
        fs::write(&signature, [signed.as_slice(), b"\n"].concat())?;
        assert!(certificate(&app, &key, &signature, &output).is_err());
        assert!(!output.exists());
        fs::write(&signature, signed)?;

        for other in [peer_app(public(9), [4; 32]), peer_app(public(8), [3; 32])] {
            fs::write(&app, other)?;
            assert!(certificate(&app, &key, &signature, &output).is_err());
            assert!(!output.exists());
        }
        fs::write(&app, release)?;
        fs::write(&key, public(2))?;
        assert!(certificate(&app, &key, &signature, &output).is_err());
        assert!(!output.exists());
        fs::write(&key, device)?;
        certificate(&app, &key, &signature, &output)?;
        assert!(certificate(&app, &key, &signature, &output).is_err());
        let partition = fs::read(&output)?;
        assert_eq!(partition.len(), 4096);
        assert_eq!(partition[..136], claim.certificate(signed).unwrap());
        assert!(partition[136..].iter().all(|&byte| byte == 0xff));
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn malformed_inputs_leave_no_enrollment_files() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("familiar-invalid-peer-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let app = dir.join("app.bin");
        let key = dir.join("device.pub");
        let signature = dir.join("signature.bin");
        let output = dir.join("output.bin");
        let issuer = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
        let device = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
        fs::write(&key, device)?;
        for invalid in [
            b"bad image".to_vec(),
            peer_app([0; 32], [3; 32]),
            peer_app(issuer, [0; 32]),
        ] {
            fs::write(&app, invalid)?;
            assert!(request(&app, &key, &output).is_err());
        }
        fs::write(&app, peer_app(issuer, [3; 32]))?;
        let with_newline = [device.as_slice(), b"\n"].concat();
        for invalid in [&device[..31], &[0; 32], &issuer, &with_newline] {
            fs::write(&key, invalid)?;
            assert!(request(&app, &key, &output).is_err());
        }
        fs::write(&key, device)?;
        for size in [0, 63, 64, 65] {
            fs::write(&signature, vec![0; size])?;
            assert!(certificate(&app, &key, &signature, &output).is_err());
        }
        assert!(!output.exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
