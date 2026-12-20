//! Integrity and authenticity checks for update payloads.
//!
//! * SHA-256 of a file or buffer and a `SHA256SUMS` parser.
//! * Ed25519 detached signatures: a bare base64/hex signature, or the minisign `.minisig` format
//!   (legacy `Ed` over the data, or `ED` over the BLAKE2b-512 prehash, plus the trusted-comment
//!   global signature). Release engineers can sign with stock `minisign` or `lumen update sign`.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use blake2::{Blake2b512, Digest as _};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use sha2::Sha256;

use crate::error::{PlatformError, Result};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
#[must_use]
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (index, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(B64[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decode standard base64 (padding optional, whitespace ignored).
pub fn base64_decode(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        let value = B64
            .iter()
            .position(|candidate| *candidate == byte)
            .ok_or_else(|| PlatformError::Verify("invalid base64".to_owned()))?;
        acc = (acc << 6) | u32::try_from(value).unwrap_or(0);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).unwrap_or(0));
        }
    }
    Ok(out)
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// Lowercase hex SHA-256 of a buffer.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    lumen_common::hash::hex_encode(&Sha256::digest(bytes))
}

/// Lowercase hex SHA-256 of a file, streamed.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(lumen_common::hash::hex_encode(&hasher.finalize()))
}

/// Parse `sha256sum` output (`<hex>  <name>` or `<hex> *<name>`) into name -> lowercase hex.
#[must_use]
pub fn parse_sha256sums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (hash, name) = line.trim().split_once(char::is_whitespace)?;
            let name = name.trim().trim_start_matches('*');
            let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            (valid && !name.is_empty()).then(|| {
                (
                    name.rsplit('/').next().unwrap_or(name).to_owned(),
                    hash.to_ascii_lowercase(),
                )
            })
        })
        .collect()
}

/// A trusted Ed25519 public key, optionally carrying a minisign key id.
#[derive(Clone, Debug)]
pub struct PublicKey {
    key_id: Option<[u8; 8]>,
    key: VerifyingKey,
}

impl PublicKey {
    /// Parse a minisign `.pub` file, the bare base64 of its 42-byte key line, a bare base64
    /// 32-byte key, or a 64-digit hex key.
    pub fn parse(text: &str) -> Result<Self> {
        let token = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
            .ok_or_else(|| PlatformError::Config("empty public key".to_owned()))?;
        let bytes = hex_decode(token)
            .filter(|bytes| bytes.len() == 32)
            .map_or_else(|| base64_decode(token), Ok)?;
        let (key_id, raw) = match bytes.len() {
            32 => (None, bytes.as_slice()),
            42 if &bytes[..2] == b"Ed" => {
                let mut id = [0u8; 8];
                id.copy_from_slice(&bytes[2..10]);
                (Some(id), &bytes[10..])
            }
            _ => {
                return Err(PlatformError::Config(
                    "public key has the wrong length".to_owned(),
                ));
            }
        };
        let mut array = [0u8; 32];
        array.copy_from_slice(raw);
        let key = VerifyingKey::from_bytes(&array)
            .map_err(|err| PlatformError::Config(format!("invalid public key: {err}")))?;
        Ok(Self { key_id, key })
    }

    /// The minisign `.pub` text for this key.
    #[must_use]
    pub fn to_minisign(&self) -> String {
        let mut raw = Vec::with_capacity(42);
        raw.extend_from_slice(b"Ed");
        raw.extend_from_slice(&self.key_id.unwrap_or_default());
        raw.extend_from_slice(self.key.as_bytes());
        format!(
            "untrusted comment: Lumen update key\n{}\n",
            base64_encode(&raw)
        )
    }

    fn check(&self, message: &[u8], signature: &[u8]) -> Result<()> {
        let bytes: [u8; 64] = signature
            .try_into()
            .map_err(|_| PlatformError::Verify("signature has the wrong length".to_owned()))?;
        self.key
            .verify_strict(message, &Signature::from_bytes(&bytes))
            .map_err(|_| PlatformError::Verify("signature does not match".to_owned()))
    }
}

/// Verify `data` against a detached signature text (see the module docs for the formats).
pub fn verify_detached(key: &PublicKey, data: &[u8], signature_text: &str) -> Result<()> {
    let lines: Vec<&str> = signature_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let Some(first) = lines.first() else {
        return Err(PlatformError::Verify("empty signature".to_owned()));
    };
    if !first.starts_with("untrusted comment:") {
        let bytes = hex_decode(first)
            .filter(|bytes| bytes.len() == 64)
            .map_or_else(|| base64_decode(first), Ok)?;
        return key.check(data, &bytes);
    }
    let encoded = lines
        .get(1)
        .ok_or_else(|| PlatformError::Verify("truncated signature file".to_owned()))?;
    let raw = base64_decode(encoded)?;
    if raw.len() != 74 {
        return Err(PlatformError::Verify(
            "signature file has the wrong length".to_owned(),
        ));
    }
    if let Some(id) = key.key_id
        && raw[2..10] != id
    {
        return Err(PlatformError::Verify(
            "signed by a different key".to_owned(),
        ));
    }
    let signature = &raw[10..];
    match &raw[..2] {
        b"Ed" => key.check(data, signature)?,
        b"ED" => key.check(&Blake2b512::digest(data), signature)?,
        _ => {
            return Err(PlatformError::Verify(
                "unknown signature algorithm".to_owned(),
            ));
        }
    }
    if let Some(comment) = lines
        .get(2)
        .and_then(|line| line.strip_prefix("trusted comment:"))
    {
        let global = lines
            .get(3)
            .ok_or_else(|| PlatformError::Verify("missing global signature".to_owned()))?;
        let mut message = signature.to_vec();
        message.extend_from_slice(comment.trim_start().as_bytes());
        key.check(&message, &base64_decode(global)?)?;
    }
    Ok(())
}

/// An Ed25519 signing key for release engineering (`lumen update keygen` and `sign`).
pub struct SecretKey {
    key: SigningKey,
    key_id: [u8; 8],
}

impl SecretKey {
    /// A key from a 32-byte seed (use random bytes; see [`SecretKey::generate`]).
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let key = SigningKey::from_bytes(&seed);
        let digest = Sha256::digest(key.verifying_key().as_bytes());
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&digest[..8]);
        Self { key, key_id }
    }

    /// A fresh random key.
    #[must_use]
    pub fn generate() -> (Self, [u8; 32]) {
        use rand::Rng as _;
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        (Self::from_seed(seed), seed)
    }

    /// The matching public key.
    #[must_use]
    pub fn public(&self) -> PublicKey {
        PublicKey {
            key_id: Some(self.key_id),
            key: self.key.verifying_key(),
        }
    }

    /// A minisign-format `.minisig` over `data` (prehashed `ED`) with a trusted comment.
    #[must_use]
    pub fn sign(&self, data: &[u8], trusted_comment: &str) -> String {
        let signature = self.key.sign(&Blake2b512::digest(data)).to_bytes();
        let mut raw = Vec::with_capacity(74);
        raw.extend_from_slice(b"ED");
        raw.extend_from_slice(&self.key_id);
        raw.extend_from_slice(&signature);
        let mut global_message = signature.to_vec();
        global_message.extend_from_slice(trusted_comment.as_bytes());
        let global = self.key.sign(&global_message).to_bytes();
        format!(
            "untrusted comment: signature from lumen update sign\n{}\ntrusted comment: {trusted_comment}\n{}\n",
            base64_encode(&raw),
            base64_encode(&global)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SecretKey {
        SecretKey::from_seed([7u8; 32])
    }

    #[test]
    fn base64_round_trips_all_lengths() {
        for len in 0..40usize {
            let data: Vec<u8> = (0..len)
                .map(|n| u8::try_from(n * 7 % 256).unwrap_or(0))
                .collect();
            assert_eq!(base64_decode(&base64_encode(&data)).expect("decode"), data);
        }
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert!(base64_decode("@@@").is_err());
    }

    #[test]
    fn sha256_matches_the_standard_vector_and_sums_parse() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = parse_sha256sums(&format!(
            "{}  Lumen-0.2.0.dmg\n{} *dist/Lumen-0.2.0.AppImage\nnot a line\n{}  short\n",
            sha256_hex(b"a"),
            sha256_hex(b"b").to_uppercase(),
            "abc"
        ));
        assert_eq!(sums.len(), 2);
        assert_eq!(sums["Lumen-0.2.0.AppImage"], sha256_hex(b"b"));
    }

    #[test]
    fn minisign_style_signatures_verify_and_reject_tampering() {
        let secret = key();
        let public = PublicKey::parse(&secret.public().to_minisign()).expect("pub");
        let data = b"{\"version\":\"0.2.0\"}";
        let sig = secret.sign(data, "timestamp:1 file:latest.json");
        verify_detached(&public, data, &sig).expect("valid");
        assert!(verify_detached(&public, b"{\"version\":\"9.9.9\"}", &sig).is_err());
        let forged_comment = sig.replace("timestamp:1", "timestamp:2");
        assert!(verify_detached(&public, data, &forged_comment).is_err());
        let other = SecretKey::from_seed([9u8; 32]).public();
        assert!(verify_detached(&other, data, &sig).is_err());
        assert!(verify_detached(&public, data, "").is_err());
        assert!(verify_detached(&public, data, "untrusted comment: x\n").is_err());
    }

    #[test]
    fn bare_signatures_and_keys_in_base64_or_hex_verify() {
        let secret = key();
        let public = secret.public();
        let data = b"payload";
        let raw = secret.key.sign(data).to_bytes();
        let key_hex = lumen_common::hash::hex_encode(secret.key.verifying_key().as_bytes());
        let parsed = PublicKey::parse(&key_hex).expect("hex key");
        verify_detached(&parsed, data, &base64_encode(&raw)).expect("b64 sig");
        verify_detached(&parsed, data, &lumen_common::hash::hex_encode(&raw)).expect("hex sig");
        verify_detached(&public, data, &base64_encode(&raw)).expect("with key id");
        assert!(PublicKey::parse("AAAA").is_err());
        assert!(PublicKey::parse("").is_err());
    }

    #[test]
    fn files_hash_by_streaming() {
        let dir = lumen_core::testutil::temp_dir("platform-verify");
        let path = dir.join("blob");
        std::fs::write(&path, b"abc").expect("write");
        assert_eq!(sha256_file(&path).expect("hash"), sha256_hex(b"abc"));
        assert!(sha256_file(&dir.join("missing")).is_err());
    }
}
