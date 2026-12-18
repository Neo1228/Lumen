//! Paired devices: in-memory list guarded by a mutex, mirrored to `companion.json`.
//!
//! Every mutation persists while still holding the lock, so a stale snapshot can never be
//! written after a newer one (such as resurrecting a device that was just revoked).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::fsio::{read_capped, write_private_atomic};
use super::{MAX_STATE_BYTES, lock};
use crate::pwa::auth::token::{HashMatch, TokenHashes};
use crate::pwa::types::PairedDevice;

const COMPANION_FILE: &str = "companion.json";
pub(crate) const MAX_DEVICES: usize = 16;
const LAST_SEEN_PERSIST_SECS: u64 = 60;
const MAX_NAME_CHARS: usize = 64;

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedDevices {
    devices: Vec<PairedDevice>,
}

/// Why a device could not be added.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AddError {
    /// [`MAX_DEVICES`] devices are already paired.
    Full,
    Persist(String),
}

#[derive(Debug)]
pub(crate) struct Devices {
    list: Mutex<Vec<PairedDevice>>,
    data_dir: PathBuf,
}

impl Devices {
    pub(crate) fn load(data_dir: &Path) -> Self {
        Self {
            list: Mutex::new(load_devices(data_dir)),
            data_dir: data_dir.to_path_buf(),
        }
    }

    pub(crate) fn add(&self, device: PairedDevice) -> Result<(), AddError> {
        let mut devices = lock(&self.list);
        if devices.len() >= MAX_DEVICES {
            return Err(AddError::Full);
        }
        devices.push(device);
        if let Err(err) = persist_devices(&self.data_dir, devices.as_slice()) {
            devices.pop();
            return Err(AddError::Persist(err));
        }
        Ok(())
    }

    /// Remove device `id`; `Ok(false)` when it is not paired.
    pub(crate) fn remove(&self, id: &str) -> Result<bool, String> {
        let mut devices = lock(&self.list);
        let Some(index) = devices.iter().position(|device| device.id == id) else {
            return Ok(false);
        };
        let removed = devices.remove(index);
        if let Err(err) = persist_devices(&self.data_dir, devices.as_slice()) {
            devices.insert(index, removed);
            return Err(err);
        }
        Ok(true)
    }

    /// HTTP Basic username/password pair: the device id and its token. The id must match too, so
    /// one device's token cannot be replayed under another device's name.
    pub(crate) fn authenticate_basic(
        &self,
        id: &str,
        token: &TokenHashes,
        now: u64,
    ) -> Option<String> {
        let mut devices = lock(&self.list);
        let mut found = None;
        for (index, device) in devices.iter().enumerate() {
            if device.id == id && token.matches(&device.token_hash) != HashMatch::No {
                found = Some(index);
            }
        }
        let device = devices.get_mut(found?)?;
        let migrate = token.matches(&device.token_hash) == HashMatch::Legacy;
        if migrate {
            device.token_hash = token.current().to_owned();
        }
        let due = now.saturating_sub(device.last_seen_unix) >= LAST_SEEN_PERSIST_SECS;
        device.last_seen_unix = now;
        let id = device.id.clone();
        if migrate || due {
            let _ = persist_devices(&self.data_dir, devices.as_slice());
        }
        Some(id)
    }

    /// Id of the device whose stored hash matches `token`; marks it seen (persisted at most
    /// once a minute so polling phones do not rewrite the file on every request).
    ///
    /// A device paired by an older build still holds the weak legacy hash. The first successful
    /// login with it rewrites the entry as SHA-256 (persisted immediately, under the lock), so
    /// phones stay paired and the weak hash disappears from disk.
    pub(crate) fn authenticate(&self, token: &TokenHashes, now: u64) -> Option<String> {
        let mut devices = lock(&self.list);
        // Check every entry so the time taken does not reveal which one matched.
        let mut found = None;
        for (index, device) in devices.iter().enumerate() {
            let hit = token.matches(&device.token_hash);
            if hit != HashMatch::No && found.is_none() {
                found = Some((index, hit));
            }
        }
        let (index, hit) = found?;
        let device = devices.get_mut(index)?;
        let migrate = hit == HashMatch::Legacy;
        if migrate {
            device.token_hash = token.current().to_owned();
        }
        let due = now.saturating_sub(device.last_seen_unix) >= LAST_SEEN_PERSIST_SECS;
        device.last_seen_unix = now;
        let id = device.id.clone();
        if migrate || due {
            let _ = persist_devices(&self.data_dir, devices.as_slice());
        }
        Some(id)
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        lock(&self.list).iter().any(|device| device.id == id)
    }

    pub(crate) fn snapshot(&self) -> Vec<PairedDevice> {
        lock(&self.list).clone()
    }
}

/// Trim, drop control characters and cap a device name at 64 characters.
pub(crate) fn sanitize_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect()
}

fn load_devices(data_dir: &Path) -> Vec<PairedDevice> {
    let Some(bytes) = read_capped(&data_dir.join(COMPANION_FILE), MAX_STATE_BYTES) else {
        return Vec::new();
    };
    let devices = match serde_json::from_slice::<PersistedDevices>(&bytes) {
        Ok(persisted) => persisted.devices,
        Err(_) => serde_json::from_slice::<Vec<PairedDevice>>(&bytes).unwrap_or_default(),
    };
    let mut seen = HashSet::new();
    let mut deduped: Vec<PairedDevice> = Vec::with_capacity(devices.len());
    for mut device in devices {
        if device.id.trim().is_empty() || device.token_hash.is_empty() {
            continue;
        }
        if !seen.insert(device.id.clone()) {
            continue;
        }
        device.name = sanitize_name(&device.name);
        deduped.push(device);
    }
    // Keep the most recently seen devices when the file holds more than the cap.
    deduped.sort_by_key(|device| device.last_seen_unix);
    let overflow = deduped.len().saturating_sub(MAX_DEVICES);
    deduped.drain(..overflow);
    deduped
}

fn persist_devices(data_dir: &Path, devices: &[PairedDevice]) -> Result<(), String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let payload = serde_json::to_vec_pretty(&PersistedDevices {
        devices: devices.to_vec(),
    })
    .map_err(|err| format!("serialize: {err}"))?;
    write_private_atomic(&data_dir.join(COMPANION_FILE), &payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pwa::auth::token::hash_token;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("devices-{tag}"))
    }

    fn device(id: &str, hash: &str, seen: u64) -> PairedDevice {
        PairedDevice {
            id: id.into(),
            name: format!("name-{id}"),
            token_hash: hash.into(),
            created_unix: 1,
            last_seen_unix: seen,
        }
    }

    #[test]
    fn names_are_trimmed_stripped_and_capped() {
        assert_eq!(sanitize_name("  Phone\u{7}\n "), "Phone");
        assert_eq!(sanitize_name(&"x".repeat(100)).chars().count(), 64);
        assert_eq!(sanitize_name("\u{0}\u{1}"), "");
    }

    #[test]
    fn add_persists_and_reloads() -> Result<(), String> {
        let dir = scratch("reload")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("a", "h1", 5))
            .map_err(|e| format!("{e:?}"))?;
        let reloaded = Devices::load(&dir).snapshot();
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].id, "a");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn device_cap_is_enforced_without_persisting_the_extra() -> Result<(), String> {
        let dir = scratch("cap")?;
        let devices = Devices::load(&dir);
        for index in 0..MAX_DEVICES {
            devices
                .add(device(&format!("d{index}"), &format!("h{index}"), 1))
                .map_err(|e| format!("{e:?}"))?;
        }
        assert_eq!(devices.add(device("extra", "hx", 1)), Err(AddError::Full));
        assert_eq!(Devices::load(&dir).snapshot().len(), MAX_DEVICES);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn remove_reports_missing_and_persists_removal() -> Result<(), String> {
        let dir = scratch("remove")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("a", "h1", 1))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(devices.remove("missing"), Ok(false));
        assert_eq!(devices.remove("a"), Ok(true));
        assert!(Devices::load(&dir).snapshot().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    fn legacy(token: &str) -> String {
        format!("{:016x}", lumen_core::textutil::fnv1a64(token.as_bytes()))
    }

    /// Hash on disk for device `id` (the file is reloaded, so this is what a restart would see).
    fn stored_hash(dir: &Path, id: &str) -> Option<String> {
        Devices::load(dir)
            .snapshot()
            .into_iter()
            .find(|device| device.id == id)
            .map(|device| device.token_hash)
    }

    #[test]
    fn authenticate_touches_and_persists_at_most_once_a_minute() -> Result<(), String> {
        let dir = scratch("touch")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("a", &hash_token("tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        let tok = TokenHashes::of("tok");
        assert_eq!(devices.authenticate(&TokenHashes::of("nope"), 1100), None);
        // Within the window: memory is updated, the file is not rewritten.
        assert_eq!(devices.authenticate(&tok, 1030).as_deref(), Some("a"));
        assert_eq!(devices.snapshot()[0].last_seen_unix, 1030);
        assert_eq!(Devices::load(&dir).snapshot()[0].last_seen_unix, 1000);
        // Past the window: persisted.
        assert_eq!(devices.authenticate(&tok, 1100).as_deref(), Some("a"));
        assert_eq!(Devices::load(&dir).snapshot()[0].last_seen_unix, 1100);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn legacy_hash_is_rewritten_as_sha256_on_the_first_good_login() -> Result<(), String> {
        let dir = scratch("migrate")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("old", &legacy("tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        devices
            .add(device("other", &legacy("other-tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        // A wrong token changes nothing.
        assert_eq!(devices.authenticate(&TokenHashes::of("wrong"), 1001), None);
        assert_eq!(stored_hash(&dir, "old"), Some(legacy("tok")));
        // The right one migrates immediately, even inside the last-seen window.
        assert_eq!(
            devices
                .authenticate(&TokenHashes::of("tok"), 1001)
                .as_deref(),
            Some("old")
        );
        assert_eq!(stored_hash(&dir, "old"), Some(hash_token("tok")));
        assert_eq!(
            stored_hash(&dir, "other"),
            Some(legacy("other-tok")),
            "only the matching device"
        );
        // It keeps working, and the old form is no longer accepted for that device.
        assert_eq!(
            devices
                .authenticate(&TokenHashes::of("tok"), 1002)
                .as_deref(),
            Some("old")
        );
        let reloaded = Devices::load(&dir).snapshot();
        let old = reloaded.iter().find(|device| device.id == "old");
        assert_eq!(old.map(|device| device.last_seen_unix), Some(1001));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn migrated_and_legacy_devices_can_be_revoked() -> Result<(), String> {
        let dir = scratch("migrate-revoke")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("old", &legacy("tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        devices
            .add(device("older", &legacy("tok2"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        assert!(
            devices
                .authenticate(&TokenHashes::of("tok"), 1001)
                .is_some()
        );
        assert_eq!(devices.remove("old"), Ok(true));
        assert_eq!(devices.authenticate(&TokenHashes::of("tok"), 1002), None);
        assert_eq!(devices.remove("older"), Ok(true), "never-used legacy entry");
        assert_eq!(devices.authenticate(&TokenHashes::of("tok2"), 1003), None);
        assert!(Devices::load(&dir).snapshot().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_stored_sha256_is_not_a_credential_and_legacy_never_matches_it() -> Result<(), String> {
        let dir = scratch("hash-as-token")?;
        let devices = Devices::load(&dir);
        let stored = hash_token("tok");
        devices
            .add(device("a", &stored, 1000))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(devices.authenticate(&TokenHashes::of(&stored), 1001), None);
        assert_eq!(
            devices.snapshot()[0].token_hash,
            stored,
            "no rewrite on failure"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn load_dedupes_drops_invalid_and_keeps_most_recent() -> Result<(), String> {
        let dir = scratch("load")?;
        let mut list = vec![
            device("dup", "h", 1),
            device("dup", "h", 2),
            device("", "h", 3),
            device("nohash", "", 4),
        ];
        for index in 0..MAX_DEVICES + 2 {
            list.push(device(&format!("d{index}"), "h", 100 + index as u64));
        }
        let text = serde_json::to_string(&PersistedDevices { devices: list })
            .map_err(|e| e.to_string())?;
        std::fs::write(dir.join(COMPANION_FILE), text).map_err(|e| e.to_string())?;
        let loaded = load_devices(&dir);
        assert_eq!(loaded.len(), MAX_DEVICES);
        assert!(
            loaded
                .iter()
                .all(|d| d.id.starts_with('d') && d.id != "dup")
        );
        assert_eq!(loaded.last().map(|d| d.id.as_str()), Some("d17"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn load_accepts_legacy_bare_array_and_rejects_garbage() -> Result<(), String> {
        let dir = scratch("legacy")?;
        let text = serde_json::to_string(&vec![device("a", "h", 1)]).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(COMPANION_FILE), text).map_err(|e| e.to_string())?;
        assert_eq!(load_devices(&dir).len(), 1);
        std::fs::write(dir.join(COMPANION_FILE), "{").map_err(|e| e.to_string())?;
        assert!(load_devices(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
