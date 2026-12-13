//! A production issuer authorizes one device key on one release. A lab
//! build creates a disposable self-signed credential for each visit.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use zeroize::Zeroizing;

/// Signed claim and issuer signature stored in the encrypted peers partition.
pub type Certificate = [u8; 136];

const DOMAIN: &[u8] = b"Familiar/v4/device-and-release";
const TEST: u8 = 0;
const PRODUCTION: u8 = 1;
const CLAIM: usize = 72;
const RULES: u16 = 1;
const SECURITY_VERSION: u32 = 1;

/// The comparison that succeeded on this watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// Self-signed, with a matching ELF fingerprint. For development only.
    Development,
    /// Same production authority, security version, rules and ELF.
    Identical,
    /// Different releases explicitly certified for the same game rules.
    Compatible,
}

/// Signing material for a single visit. This type deliberately has no debug
/// formatter. The signing key is zeroized when the exchange ends.
pub struct Identity {
    key: SigningKey,
    issuer: Option<VerifyingKey>,
    pub(super) certificate: Certificate,
}

pub(super) struct Peer {
    pub key: VerifyingKey,
    pub matched: Match,
}

fn signed_claim(cert: &Certificate) -> [u8; DOMAIN.len() + CLAIM] {
    let mut message = [0; DOMAIN.len() + CLAIM];
    message[..DOMAIN.len()].copy_from_slice(DOMAIN);
    message[DOMAIN.len()..].copy_from_slice(&cert[..CLAIM]);
    message
}

fn claim(key: &VerifyingKey, realm: u8, build: [u8; 32]) -> Certificate {
    let mut cert = [0; 136];
    cert[0] = realm;
    cert[2..4].copy_from_slice(&RULES.to_le_bytes());
    cert[4..8].copy_from_slice(&SECURITY_VERSION.to_le_bytes());
    cert[8..40].copy_from_slice(&build);
    cert[40..72].copy_from_slice(key.as_bytes());
    cert
}

pub(super) fn public(bytes: &[u8; 32]) -> Option<VerifyingKey> {
    let key = VerifyingKey::from_bytes(bytes).ok()?;
    (!key.is_weak()).then_some(key)
}

/// Decode the 32-byte Ed25519 public issuer pinned into a release.
pub fn issuer_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    public(&bytes)?;
    Some(bytes)
}

/// Signing request for an external issuer. Only public values cross this
/// interface. The same claim format is checked at enrollment and on the wire.
pub struct EnrollmentRequest {
    issuer: VerifyingKey,
    message: [u8; DOMAIN.len() + CLAIM],
}

impl EnrollmentRequest {
    /// Bind this public key to the release identified by the IDF descriptor.
    pub fn new(issuer: [u8; 32], device: [u8; 32], build: [u8; 32]) -> Option<Self> {
        if issuer == device || build == [0; 32] {
            return None;
        }
        Some(Self {
            issuer: public(&issuer)?,
            message: signed_claim(&claim(&public(&device)?, PRODUCTION, build)),
        })
    }

    /// The authority signs exactly these bytes with Ed25519.
    pub fn message(&self) -> &[u8] {
        &self.message
    }

    /// Only combine a detached signature with its original request.
    pub fn certificate(&self, signature: [u8; 64]) -> Option<Certificate> {
        let mut certificate = [0; 136];
        certificate[..CLAIM].copy_from_slice(&self.message[DOMAIN.len()..]);
        certificate[CLAIM..].copy_from_slice(&signature);
        verify_issuer(&self.issuer, &certificate)?;
        Some(certificate)
    }
}

impl Identity {
    /// Make a disposable lab credential with a fresh random seed. Development
    /// peers must report exactly the same build and cannot enter production.
    pub fn development(build: [u8; 32], seed: &Zeroizing<[u8; 32]>) -> Option<Self> {
        if build == [0; 32] || **seed == [0; 32] {
            return None;
        }
        let key = SigningKey::from_bytes(seed);
        let mut certificate = claim(&key.verifying_key(), TEST, build);
        let signature = key.sign(&signed_claim(&certificate));
        certificate[CLAIM..].copy_from_slice(&signature.to_bytes());
        Some(Self {
            key,
            issuer: None,
            certificate,
        })
    }

    /// Check the pinned authority, device key, release fingerprint and policy
    /// before sending even a discovery. An unprovisioned device has no identity.
    pub fn production(
        issuer: &[u8; 32],
        build: [u8; 32],
        seed: &Zeroizing<[u8; 32]>,
        certificate: Certificate,
    ) -> Option<Self> {
        if build == [0; 32] || **seed == [0; 32] {
            return None;
        }
        let issuer = public(issuer)?;
        let key = SigningKey::from_bytes(seed);
        if issuer == key.verifying_key()
            || certificate[..CLAIM] != claim(&key.verifying_key(), PRODUCTION, build)[..CLAIM]
        {
            return None;
        }
        verify_issuer(&issuer, &certificate)?;
        Some(Self {
            key,
            issuer: Some(issuer),
            certificate,
        })
    }

    pub(super) fn peer(&self, cert: &Certificate) -> Option<Peer> {
        // Includes the trust domain, reserved byte, game rules and security
        // epoch. The peer cannot negotiate any of these values down.
        if cert[..8] != self.certificate[..8] || cert[8..40] == [0; 32] {
            return None;
        }
        let same = self.certificate[8..40] == cert[8..40];
        let key = public(cert[40..72].try_into().ok()?)?;
        if key == self.key.verifying_key() || Some(key) == self.issuer {
            return None;
        }
        let matched = match &self.issuer {
            Some(issuer) => {
                verify_issuer(issuer, cert)?;
                if same {
                    Match::Identical
                } else {
                    Match::Compatible
                }
            }
            None if same => {
                verify_issuer(&key, cert)?;
                Match::Development
            }
            None => return None,
        };
        Some(Peer { key, matched })
    }

    pub(super) fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.key.sign(message).to_bytes()
    }
}

fn verify_issuer(issuer: &VerifyingKey, certificate: &Certificate) -> Option<()> {
    let signature = Signature::from_slice(&certificate[CLAIM..]).ok()?;
    issuer
        .verify_strict(&signed_claim(certificate), &signature)
        .ok()
}

#[cfg(test)]
pub(super) fn issue(issuer: &SigningKey, seed: u8, build: u8) -> Certificate {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let mut cert = claim(&key.verifying_key(), PRODUCTION, [build; 32]);
    let signature = issuer.sign(&signed_claim(&cert));
    cert[CLAIM..].copy_from_slice(&signature.to_bytes());
    cert
}
