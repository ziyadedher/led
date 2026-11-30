//! Over-the-air update policy: version comparison, the signed release
//! manifest, streaming image verification, and the boot-validation
//! (rollback) decision.
//!
//! # Release format
//!
//! Each GitHub release that carries firmware has two extra assets:
//!
//! * `fw-manifest.json`: `{"version":"1.3.0","url":"https://…/led-firmware.bin",
//!   "sha256":"<64 hex>","size":1234567}`
//! * `fw-manifest.json.sig`: the Ed25519 signature of the manifest's
//!   exact bytes, hex encoded.
//!
//! The firmware fetches `releases/latest/download/fw-manifest.json` (+
//! `.sig`), verifies the signature against the public key compiled in
//! at build time (`LED_OTA_PUBKEY`; no key = OTA disabled), and only if
//! the manifest's version is newer streams the image into the inactive
//! OTA slot, hashing as it goes. The slot is activated only if the size
//! and SHA-256 match. The new image boots in `PENDING_VERIFY`; it marks
//! itself valid once it has proven it can render and reach Supabase
//! ([`BootCheck`]), otherwise the bootloader rolls back.

use ed25519_dalek::Signature;
pub use ed25519_dalek::VerifyingKey;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// `major.minor.patch` with an optional pre-release / build tail that
/// is ignored for ordering except that a pre-release sorts before the
/// release (`1.3.0-rc1 < 1.3.0`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub pre: Option<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3`, `fw-1.2.3`, `1.2.3-dirty`, `1.2.3+abc`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix("fw-").unwrap_or(s);
        let s = s.strip_prefix('v').unwrap_or(s);
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (s, None),
        };
        let mut it = core.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next()?.parse().ok()?;
        let patch = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        Some(Self { major, minor, patch, pre })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ManifestError {
    BadSignatureEncoding,
    BadSignature,
    BadJson(String),
    BadVersion,
    BadHash,
    TooLarge,
    InsecureUrl,
}

/// Largest image accepted (the OTA slots are 6 MiB, see partitions.csv).
pub const MAX_IMAGE: u32 = 6 * 1024 * 1024;

/// Verify `sig_hex` over `manifest_bytes`, then parse and sanity-check.
pub fn verify_manifest(
    manifest_bytes: &[u8],
    sig_hex: &str,
    key: &VerifyingKey,
) -> Result<Manifest, ManifestError> {
    let sig_bytes: [u8; 64] = hex::decode(sig_hex.trim())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or(ManifestError::BadSignatureEncoding)?;
    key.verify_strict(manifest_bytes, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| ManifestError::BadSignature)?;
    let m: Manifest =
        serde_json::from_slice(manifest_bytes).map_err(|e| ManifestError::BadJson(e.to_string()))?;
    Version::parse(&m.version).ok_or(ManifestError::BadVersion)?;
    if m.sha256.len() != 64 || hex::decode(&m.sha256).is_err() {
        return Err(ManifestError::BadHash);
    }
    if m.size == 0 || m.size > MAX_IMAGE {
        return Err(ManifestError::TooLarge);
    }
    if !m.url.starts_with("https://") {
        return Err(ManifestError::InsecureUrl);
    }
    Ok(m)
}

/// Parse a hex public key (`LED_OTA_PUBKEY`).
#[must_use]
pub fn parse_pubkey(hex_key: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = hex::decode(hex_key.trim()).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

/// Should we install `manifest` over the running `current` version?
#[must_use]
pub fn should_update(current: &str, manifest: &Manifest) -> bool {
    match (Version::parse(current), Version::parse(&manifest.version)) {
        (Some(c), Some(n)) => n > c,
        // Unparseable running version (a local dev build): never auto-update.
        _ => false,
    }
}

/// Streaming size + SHA-256 check while writing the image to flash.
pub struct ImageVerifier {
    hasher: Sha256,
    seen: u64,
    expected_size: u64,
    expected_hash: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    TooLong,
    WrongSize { got: u64, want: u64 },
    WrongHash,
}

impl ImageVerifier {
    /// `None` if the manifest hash isn't valid hex.
    #[must_use]
    pub fn new(m: &Manifest) -> Option<Self> {
        Some(Self {
            hasher: Sha256::new(),
            seen: 0,
            expected_size: u64::from(m.size),
            expected_hash: hex::decode(&m.sha256).ok()?.try_into().ok()?,
        })
    }

    /// Feed a chunk; errors as soon as the image runs long.
    pub fn update(&mut self, chunk: &[u8]) -> Result<(), ImageError> {
        self.seen += chunk.len() as u64;
        if self.seen > self.expected_size {
            return Err(ImageError::TooLong);
        }
        self.hasher.update(chunk);
        Ok(())
    }

    pub fn finish(self) -> Result<(), ImageError> {
        if self.seen != self.expected_size {
            return Err(ImageError::WrongSize { got: self.seen, want: self.expected_size });
        }
        let got: [u8; 32] = self.hasher.finalize().into();
        if got == self.expected_hash {
            Ok(())
        } else {
            Err(ImageError::WrongHash)
        }
    }
}

/// Boot validation after an OTA: mark the new image valid once it has
/// rendered frames and completed a Supabase pull; roll back if that
/// hasn't happened within the deadline (with no Wi-Fi credentials the
/// network can't be required, since OTA needs Wi-Fi in the first place
/// this only happens after a factory reset, so frames alone suffice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootVerdict {
    Wait,
    MarkValid,
    Rollback,
}

#[derive(Clone, Copy, Debug)]
pub struct BootCheck {
    pub deadline_ms: u64,
    pub min_frames: u32,
}

impl Default for BootCheck {
    fn default() -> Self {
        Self { deadline_ms: 5 * 60_000, min_frames: 100 }
    }
}

impl BootCheck {
    #[must_use]
    pub fn verdict(&self, uptime_ms: u64, frames: u32, synced_once: bool, has_wifi_creds: bool) -> BootVerdict {
        let net_ok = synced_once || !has_wifi_creds;
        if frames >= self.min_frames && net_ok {
            BootVerdict::MarkValid
        } else if uptime_ms >= self.deadline_ms {
            BootVerdict::Rollback
        } else {
            BootVerdict::Wait
        }
    }
}

/// When to check GitHub for an update.
pub const FIRST_CHECK_MS: u64 = 2 * 60_000;
pub const CHECK_PERIOD_MS: u64 = 6 * 3_600_000;

/// Default manifest location (overridable at build time).
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/ziyadedher/led/releases/latest/download/fw-manifest.json";

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use proptest::prelude::*;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    fn manifest_json(version: &str, image: &[u8]) -> Vec<u8> {
        let hash = hex::encode(Sha256::digest(image));
        format!(
            "{{\"version\":\"{version}\",\"url\":\"https://example.com/fw.bin\",\"sha256\":\"{hash}\",\"size\":{}}}",
            image.len()
        )
        .into_bytes()
    }

    #[test]
    fn version_parsing_and_ordering() {
        let v = |s| Version::parse(s).unwrap();
        assert_eq!(v("fw-1.2.3"), v("1.2.3"));
        assert_eq!(v("v1.2.3+build"), v("1.2.3"));
        assert!(v("1.10.0") > v("1.9.9"));
        assert!(v("1.3.0") > v("1.3.0-rc1"));
        assert!(v("1.3.0-rc2") > v("1.3.0-rc1"));
        assert!(v("2.0.0") > v("1.99.99"));
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert_eq!(Version::parse("one.two.three"), None);
    }

    #[test]
    fn update_only_to_newer_releases() {
        let m = |v: &str| Manifest { version: v.into(), url: String::new(), sha256: String::new(), size: 1 };
        assert!(should_update("1.2.1", &m("1.3.0")));
        assert!(!should_update("1.3.0", &m("1.3.0")));
        assert!(!should_update("1.3.0", &m("1.2.9")));
        // A dirty dev build of the same version doesn't re-install it...
        assert!(!should_update("1.3.0-dirty", &m("1.2.0")));
        // ...but a release of the same number counts as newer than -dirty.
        assert!(should_update("1.3.0-dirty", &m("1.3.0")));
        assert!(!should_update("local", &m("9.9.9")));
    }

    #[test]
    fn signed_manifest_round_trip() {
        let sk = key();
        let img = b"firmware image bytes";
        let json = manifest_json("1.3.0", img);
        let sig = hex::encode(sk.sign(&json).to_bytes());
        let pk_hex = hex::encode(sk.verifying_key().to_bytes());
        let pk = parse_pubkey(&pk_hex).unwrap();
        let m = verify_manifest(&json, &sig, &pk).unwrap();
        assert_eq!(m.version, "1.3.0");
        let mut v = ImageVerifier::new(&m).unwrap();
        v.update(&img[..5]).unwrap();
        v.update(&img[5..]).unwrap();
        assert_eq!(v.finish(), Ok(()));
    }

    #[test]
    fn tampering_is_rejected() {
        let sk = key();
        let pk = sk.verifying_key();
        let json = manifest_json("1.3.0", b"img");
        let sig = hex::encode(sk.sign(&json).to_bytes());
        let mut evil = json.clone();
        let pos = evil.iter().position(|&b| b == b'3').unwrap();
        evil[pos] = b'9';
        assert_eq!(verify_manifest(&evil, &sig, &pk), Err(ManifestError::BadSignature));
        assert_eq!(verify_manifest(&json, "zz", &pk), Err(ManifestError::BadSignatureEncoding));
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let sig2 = hex::encode(other.sign(&json).to_bytes());
        assert_eq!(verify_manifest(&json, &sig2, &pk), Err(ManifestError::BadSignature));
        // Valid signature over a manifest with an http URL.
        let http = String::from_utf8(json).unwrap().replace("https://", "http://").into_bytes();
        let sig3 = hex::encode(sk.sign(&http).to_bytes());
        assert_eq!(verify_manifest(&http, &sig3, &pk), Err(ManifestError::InsecureUrl));
    }

    #[test]
    fn image_verifier_catches_size_and_hash() {
        let m = Manifest {
            version: "1.0.0".into(),
            url: "https://x".into(),
            sha256: hex::encode(Sha256::digest(b"abc")),
            size: 3,
        };
        let mut v = ImageVerifier::new(&m).unwrap();
        assert_eq!(v.update(b"abcd"), Err(ImageError::TooLong));
        let mut v = ImageVerifier::new(&m).unwrap();
        v.update(b"ab").unwrap();
        assert_eq!(v.finish(), Err(ImageError::WrongSize { got: 2, want: 3 }));
        let mut v = ImageVerifier::new(&m).unwrap();
        v.update(b"abd").unwrap();
        assert_eq!(v.finish(), Err(ImageError::WrongHash));
    }

    #[test]
    fn boot_check() {
        let c = BootCheck::default();
        assert_eq!(c.verdict(1000, 10, false, true), BootVerdict::Wait);
        assert_eq!(c.verdict(1000, 500, false, true), BootVerdict::Wait);
        assert_eq!(c.verdict(1000, 500, true, true), BootVerdict::MarkValid);
        assert_eq!(c.verdict(1000, 500, false, false), BootVerdict::MarkValid);
        assert_eq!(c.verdict(c.deadline_ms, 500, false, true), BootVerdict::Rollback);
        assert_eq!(c.verdict(c.deadline_ms, 5, true, true), BootVerdict::Rollback);
    }

    proptest! {
        #[test]
        fn version_order_matches_tuple_order(a in (0u32..50, 0u32..50, 0u32..50), b in (0u32..50, 0u32..50, 0u32..50)) {
            let va = Version::parse(&format!("{}.{}.{}", a.0, a.1, a.2)).unwrap();
            let vb = Version::parse(&format!("{}.{}.{}", b.0, b.1, b.2)).unwrap();
            prop_assert_eq!(va.cmp(&vb), a.cmp(&b));
        }

        #[test]
        fn chunking_does_not_change_the_hash(img in proptest::collection::vec(any::<u8>(), 1..2000), cut in 0usize..2000) {
            let m = Manifest { version: "1.0.0".into(), url: "https://x".into(), sha256: hex::encode(Sha256::digest(&img)), size: img.len() as u32 };
            let cut = cut.min(img.len());
            let mut v = ImageVerifier::new(&m).unwrap();
            v.update(&img[..cut]).unwrap();
            v.update(&img[cut..]).unwrap();
            prop_assert_eq!(v.finish(), Ok(()));
        }
    }
}
