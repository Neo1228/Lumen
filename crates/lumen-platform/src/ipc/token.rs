//! Capability tokens. The master token lives in `runtime/token` for the user's own tools; scoped
//! tokens are issued with a label, a capability set and an optional expiry, and only their SHA-256
//! is stored. Comparison is constant-time over the digests.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::protocol::Cap;
use crate::error::{PlatformError, Result};

const MAX_TOKENS: usize = 64;

/// Who a valid token belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    /// `master` or the scoped token's id.
    pub id: String,
    pub label: String,
    pub caps: Vec<Cap>,
}

impl Principal {
    /// True when the principal holds `cap` (`admin` does not imply the others).
    #[must_use]
    pub fn allows(&self, cap: Cap) -> bool {
        self.caps.contains(&cap)
    }
}

/// A scoped token as stored (no secret).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scoped {
    pub id: String,
    pub label: String,
    pub caps: Vec<Cap>,
    pub created: u64,
    pub expires: Option<u64>,
    hash: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    tokens: Vec<Scoped>,
}

/// The token files of a `runtime/` directory.
#[derive(Clone, Debug)]
pub struct TokenStore {
    dir: PathBuf,
    /// Cached SHA-256 of the master token; cleared on rotation.
    master_digest: Arc<Mutex<Option<String>>>,
}

fn digest(token: &str) -> String {
    lumen_common::hash::hex_encode(&Sha256::digest(token.as_bytes()))
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn random_token() -> String {
    use rand::Rng as _;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    lumen_common::hash::hex_encode(&bytes)
}

impl Scoped {
    /// The token metadata safe to return over IPC: no stored hash.
    #[must_use]
    pub fn public_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "label": self.label,
            "caps": self.caps,
            "created": self.created,
            "expires": self.expires,
        })
    }
}

impl TokenStore {
    /// The store in `runtime_dir`.
    #[must_use]
    pub fn new(runtime_dir: &Path) -> Self {
        Self {
            dir: runtime_dir.to_path_buf(),
            master_digest: Arc::new(Mutex::new(None)),
        }
    }

    fn master_path(&self) -> PathBuf {
        self.dir.join("token")
    }

    fn file_path(&self) -> PathBuf {
        self.dir.join("tokens.json")
    }

    /// The master token, created (0600) on first use.
    pub fn master(&self) -> Result<String> {
        if let Ok(text) = std::fs::read_to_string(self.master_path()) {
            let text = text.trim();
            if text.len() >= 32 {
                let token = text.to_owned();
                if let Ok(mut cached) = self.master_digest.lock() {
                    *cached = Some(digest(&token));
                }
                return Ok(token);
            }
        }
        lumen_core::fsutil::ensure_private_dir(&self.dir)?;
        let token = random_token();
        lumen_core::fsutil::write_private(&self.master_path(), &token)?;
        if let Ok(mut cached) = self.master_digest.lock() {
            *cached = Some(digest(&token));
        }
        Ok(token)
    }

    fn cached_master_digest(&self) -> Option<String> {
        if let Ok(guard) = self.master_digest.lock()
            && let Some(cached) = guard.as_ref()
        {
            return Some(cached.clone());
        }
        self.master().ok()?;
        self.master_digest
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Replace the master token; every client holding the old one is locked out.
    pub fn rotate_master(&self) -> Result<String> {
        if let Ok(mut cached) = self.master_digest.lock() {
            *cached = None;
        }
        let _ = std::fs::remove_file(self.master_path());
        self.master()
    }

    fn read(&self) -> File {
        std::fs::read_to_string(self.file_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, file: &File) -> Result<()> {
        lumen_core::fsutil::ensure_private_dir(&self.dir)?;
        lumen_core::fsutil::write_private(&self.file_path(), serde_json::to_vec_pretty(file)?)?;
        Ok(())
    }

    /// Issue a scoped token; the secret is returned once and never stored.
    pub fn issue(
        &self,
        label: &str,
        caps: &[Cap],
        ttl_secs: Option<u64>,
        now: u64,
    ) -> Result<(Scoped, String)> {
        if caps.is_empty() {
            return Err(PlatformError::Config(
                "a token needs at least one capability".to_owned(),
            ));
        }
        let mut file = self.read();
        file.tokens
            .retain(|token| token.expires.is_none_or(|at| at > now));
        if file.tokens.len() >= MAX_TOKENS {
            return Err(PlatformError::Config(
                "too many tokens; revoke some first".to_owned(),
            ));
        }
        let secret = random_token();
        let label: String = label
            .chars()
            .filter(|ch| !ch.is_control())
            .take(48)
            .collect();
        let scoped = Scoped {
            id: format!("t{}", &digest(&secret)[..10]),
            label,
            caps: caps.to_vec(),
            created: now,
            expires: ttl_secs.map(|ttl| now.saturating_add(ttl)),
            hash: digest(&secret),
        };
        file.tokens.push(scoped.clone());
        self.write(&file)?;
        Ok((scoped, secret))
    }

    /// Stored scoped tokens that are not expired at `now`.
    #[must_use]
    pub fn list(&self, now: u64) -> Vec<Scoped> {
        self.read()
            .tokens
            .into_iter()
            .filter(|token| token.expires.is_none_or(|at| at > now))
            .collect()
    }

    /// Remove a scoped token; true when it existed.
    pub fn revoke(&self, id: &str) -> Result<bool> {
        let mut file = self.read();
        let before = file.tokens.len();
        file.tokens.retain(|token| token.id != id);
        let removed = file.tokens.len() != before;
        if removed {
            self.write(&file)?;
        }
        Ok(removed)
    }

    /// Resolve a presented token; `None` when it is unknown, expired or malformed.
    #[must_use]
    pub fn authenticate(&self, presented: &str, now: u64) -> Option<Principal> {
        if presented.len() < 32 || presented.len() > 128 {
            return None;
        }
        let hash = digest(presented);
        if let Some(master_digest) = self.cached_master_digest()
            && constant_time_eq(&master_digest, &hash)
        {
            return Some(Principal {
                id: "master".to_owned(),
                label: "master".to_owned(),
                caps: Cap::ALL.to_vec(),
            });
        }
        self.read()
            .tokens
            .into_iter()
            .find(|token| {
                constant_time_eq(&token.hash, &hash) && token.expires.is_none_or(|at| at > now)
            })
            .map(|token| Principal {
                id: token.id,
                label: token.label,
                caps: token.caps,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_token_persists_is_private_and_rotates() {
        let dir = lumen_core::testutil::temp_dir("ipc-master");
        let store = TokenStore::new(&dir);
        let first = store.master().expect("master");
        assert_eq!(first.len(), 64);
        assert_eq!(store.master().expect("again"), first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(dir.join("token"))
                    .expect("meta")
                    .permissions()
                    .mode()
                    & 0o077,
                0
            );
        }
        let principal = store.authenticate(&first, 0).expect("auth");
        assert_eq!(principal.caps.len(), Cap::ALL.len());
        let second = store.rotate_master().expect("rotate");
        assert_ne!(first, second);
        assert!(store.authenticate(&first, 0).is_none());
        assert!(store.authenticate(&second, 0).is_some());
    }

    #[test]
    fn scoped_tokens_carry_caps_expire_and_store_only_a_hash() {
        let dir = lumen_core::testutil::temp_dir("ipc-scoped");
        let store = TokenStore::new(&dir);
        let (scoped, secret) = store
            .issue("ci bot", &[Cap::Read, Cap::Prompt], Some(100), 1000)
            .expect("issue");
        let disk = std::fs::read_to_string(dir.join("tokens.json")).expect("file");
        assert!(!disk.contains(&secret));
        let principal = store.authenticate(&secret, 1050).expect("valid");
        assert!(principal.allows(Cap::Prompt) && !principal.allows(Cap::Admin));
        assert_eq!(principal.id, scoped.id);
        assert!(store.authenticate(&secret, 1100).is_none(), "expired");
        assert!(store.authenticate("short", 0).is_none());
        assert!(store.authenticate(&"0".repeat(64), 0).is_none());
        assert!(store.issue("x", &[], None, 0).is_err());
        let listed = store.list(1050);
        assert!(listed.iter().any(|token| token.id == scoped.id));
        assert!(store.list(1100).iter().all(|token| token.id != scoped.id));
        assert!(store.revoke(&scoped.id).expect("revoke"));
        assert!(store.authenticate(&secret, 1050).is_none());
        let issued = store.issue("view", &[Cap::Read], None, 0).expect("view").0;
        assert!(!Scoped::public_json(&issued).to_string().contains("hash"));
        let (short_lived, _) = store
            .issue("short", &[Cap::Read], Some(10), 2000)
            .expect("short");
        assert!(
            store
                .list(2005)
                .iter()
                .any(|token| token.id == short_lived.id)
        );
        assert!(
            store
                .list(2011)
                .iter()
                .all(|token| token.id != short_lived.id)
        );
        assert!(!store.revoke("nope").expect("none"));
    }

    #[test]
    fn labels_are_clean_and_bounded() {
        let dir = lumen_core::testutil::temp_dir("ipc-label");
        let store = TokenStore::new(&dir);
        let (scoped, _) = store
            .issue(&format!("a\nb{}", "x".repeat(200)), &[Cap::Read], None, 0)
            .expect("issue");
        assert!(scoped.label.len() <= 48 && !scoped.label.contains('\n'));
    }
}
