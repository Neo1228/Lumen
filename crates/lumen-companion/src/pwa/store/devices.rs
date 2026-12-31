//! Paired devices: in-memory list guarded by a mutex, mirrored to `companion.json`.
//!
//! Every mutation persists while still holding the lock, so a stale snapshot can never be
//! written after a newer one (such as resurrecting a device that was just revoked).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use super::fsio::write_private_atomic;
use super::{MAX_STATE_BYTES, lock};
use crate::pwa::auth::token::{TokenHash, is_token_hash};
use crate::pwa::types::PairedDevice;

const COMPANION_FILE: &str = "companion.json";
pub(crate) const MAX_DEVICES: usize = 16;
const LAST_SEEN_PERSIST_SECS: u64 = 60;
const MAX_NAME_CHARS: usize = 64;
/// How long a sign-in lasts, counted from pairing; the cookie says the same.
pub(crate) const DEVICE_LIFETIME_SECS: u64 = 30 * 86_400;
/// November 2023, before any pairing could happen: an earlier date means the computer's clock
/// was not set when the device paired.
const CLOCK_SET_UNIX: u64 = 1_700_000_000;

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedDevices {
    devices: Vec<PairedDevice>,
}

/// Why a device could not be added.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AddError {
    Persist(String),
}

/// Whether the sign-in of `device` is over. The age is counted to the latest time the device
/// was seen as well as to `now`, so setting the clock back does not revive it.
pub(crate) fn expired(device: &PairedDevice, now: u64) -> bool {
    device.created_unix >= CLOCK_SET_UNIX
        && now
            .max(device.last_seen_unix)
            .saturating_sub(device.created_unix)
            >= DEVICE_LIFETIME_SECS
}

#[derive(Debug)]
pub(crate) struct Devices {
    list: Mutex<Vec<PairedDevice>>,
    /// Modification time and length of the file `list` mirrors, to notice another process
    /// (`lumen pair revoke`) rewriting it.
    seen: Mutex<Option<Stamp>>,
    data_dir: PathBuf,
}

type Stamp = (SystemTime, u64);

fn stamp_of(data_dir: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(data_dir.join(COMPANION_FILE)).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Devices {
    pub(crate) fn load(data_dir: &Path) -> Self {
        let seen = stamp_of(data_dir);
        Self {
            list: Mutex::new(load_devices(data_dir)),
            seen: Mutex::new(seen),
            data_dir: data_dir.to_path_buf(),
        }
    }

    /// The list, reloaded first when the file changed underneath.
    fn locked(&self) -> MutexGuard<'_, Vec<PairedDevice>> {
        let mut devices = lock(&self.list);
        let now = stamp_of(&self.data_dir);
        let mut seen = lock(&self.seen);
        if now != *seen {
            *devices = load_devices(&self.data_dir);
            *seen = now;
        }
        devices
    }

    fn persist(&self, devices: &[PairedDevice]) -> Result<(), String> {
        persist_devices(&self.data_dir, devices)?;
        *lock(&self.seen) = stamp_of(&self.data_dir);
        Ok(())
    }

    /// Add a device. A full list first drops the expired ones, then the least recently used;
    /// returns the names of those that were still signed in, so the user can be told.
    pub(crate) fn add(&self, device: PairedDevice) -> Result<Vec<String>, AddError> {
        let mut devices = self.locked();
        let before = devices.clone();
        if devices.len() >= MAX_DEVICES {
            devices.retain(|known| !expired(known, device.created_unix));
        }
        let mut removed = Vec::new();
        while devices.len() >= MAX_DEVICES {
            let Some(oldest) = (0..devices.len()).min_by_key(|at| devices[*at].last_seen_unix)
            else {
                break;
            };
            removed.push(devices.remove(oldest).name);
        }
        devices.push(device);
        if let Err(err) = self.persist(devices.as_slice()) {
            *devices = before;
            return Err(AddError::Persist(err));
        }
        Ok(removed)
    }

    /// Remove device `id`; `Ok(false)` when it is not paired.
    pub(crate) fn remove(&self, id: &str) -> Result<bool, String> {
        let mut devices = self.locked();
        let Some(index) = devices.iter().position(|device| device.id == id) else {
            return Ok(false);
        };
        let removed = devices.remove(index);
        if let Err(err) = self.persist(devices.as_slice()) {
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
        token: &TokenHash,
        now: u64,
    ) -> Option<String> {
        let mut devices = self.locked();
        let mut found = None;
        for (index, device) in devices.iter().enumerate() {
            if device.id == id && token.matches(&device.token_hash) {
                found = Some(index);
            }
        }
        self.admit(&mut devices, found?, now)
    }

    /// Let the device at `index` in unless its sign-in is over, and mark it seen.
    fn admit(&self, devices: &mut [PairedDevice], index: usize, now: u64) -> Option<String> {
        let device = devices.get_mut(index)?;
        if expired(device, now) {
            return None;
        }
        // Paired before the clock was set: the thirty days start now.
        let dated = device.created_unix < CLOCK_SET_UNIX && now >= CLOCK_SET_UNIX;
        if dated {
            device.created_unix = now;
        }
        let due = now.saturating_sub(device.last_seen_unix) >= LAST_SEEN_PERSIST_SECS;
        // Never moves back: it is what keeps a clock set back from extending the sign-in.
        device.last_seen_unix = device.last_seen_unix.max(now);
        let id = device.id.clone();
        if dated || due {
            let _ = self.persist(devices);
        }
        Some(id)
    }

    /// Id of the device whose stored hash matches `token`; marks it seen (persisted at most
    /// once a minute so polling phones do not rewrite the file on every request).
    pub(crate) fn authenticate(&self, token: &TokenHash, now: u64) -> Option<String> {
        let mut devices = self.locked();
        // Check every entry so the time taken does not reveal which one matched.
        let mut found = None;
        for (index, device) in devices.iter().enumerate() {
            if token.matches(&device.token_hash) && found.is_none() {
                found = Some(index);
            }
        }
        self.admit(&mut devices, found?, now)
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.locked().iter().any(|device| device.id == id)
    }

    pub(crate) fn snapshot(&self) -> Vec<PairedDevice> {
        self.locked().clone()
    }

    /// The devices still signed in at `now`.
    pub(crate) fn live(&self, now: u64) -> Vec<PairedDevice> {
        let mut devices = self.snapshot();
        devices.retain(|device| !expired(device, now));
        devices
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
    let path = data_dir.join(COMPANION_FILE);
    // A damaged file is preserved: the next pairing would overwrite every other one.
    let devices = lumen_core::fsutil::load_store(&path, MAX_STATE_BYTES, |bytes| {
        serde_json::from_slice::<PersistedDevices>(bytes)
            .map(|persisted| persisted.devices)
            .ok()
    })
    .or_default();
    let mut seen = HashSet::new();
    let mut deduped: Vec<PairedDevice> = Vec::with_capacity(devices.len());
    for mut device in devices {
        // A device whose hash is not one Lumen writes can never sign in: it pairs again.
        if device.id.trim().is_empty() || !is_token_hash(&device.token_hash) {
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
    fn a_revoke_by_another_process_is_seen_by_the_running_list() -> Result<(), String> {
        let dir = scratch("reload")?;
        let server = Devices::load(&dir);
        server
            .add(device("a", &hash_token("tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        assert!(Devices::load(&dir).remove("a")?);
        assert_eq!(server.authenticate(&TokenHash::of("tok"), 1001), None);
        assert!(server.snapshot().is_empty());
        Ok(())
    }

    #[test]
    fn authenticate_touches_and_persists_at_most_once_a_minute() -> Result<(), String> {
        let dir = scratch("touch")?;
        let devices = Devices::load(&dir);
        devices
            .add(device("a", &hash_token("tok"), 1000))
            .map_err(|e| format!("{e:?}"))?;
        let tok = TokenHash::of("tok");
        assert_eq!(devices.authenticate(&TokenHash::of("nope"), 1100), None);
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
    fn a_device_stored_with_a_weak_hash_is_refused_and_pairs_again() -> Result<(), String> {
        let dir = scratch("weak-hash")?;
        let weak = format!("{:016x}", lumen_core::textutil::fnv1a64(b"tok"));
        persist_devices(
            &dir,
            &[
                device("weak", &weak, 1000),
                device("strong", &hash_token("other-tok"), 1000),
            ],
        )?;
        let devices = Devices::load(&dir);
        let tok = TokenHash::of("tok");
        assert_eq!(devices.authenticate(&tok, 1001), None);
        assert_eq!(devices.authenticate_basic("weak", &tok, 1001), None);
        assert!(!devices.contains("weak"), "not listed as paired");
        assert_eq!(
            devices
                .authenticate(&TokenHash::of("other-tok"), 1001)
                .as_deref(),
            Some("strong"),
            "the other device stays signed in"
        );
        // The same phone pairs again, and the weak entry is gone from disk.
        devices
            .add(device("weak", &hash_token("new-tok"), 1002))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            devices
                .authenticate(&TokenHash::of("new-tok"), 1003)
                .as_deref(),
            Some("weak")
        );
        let text = std::fs::read_to_string(dir.join(COMPANION_FILE)).map_err(|e| e.to_string())?;
        assert!(!text.contains(&weak), "{text}");
        Ok(())
    }

    #[test]
    fn a_stored_hash_is_not_a_credential() -> Result<(), String> {
        let dir = scratch("hash-as-token")?;
        let devices = Devices::load(&dir);
        let stored = hash_token("tok");
        devices
            .add(device("a", &stored, 1000))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(devices.authenticate(&TokenHash::of(&stored), 1001), None);
        assert_eq!(devices.snapshot()[0].token_hash, stored);
        Ok(())
    }

    /// A believable pairing date.
    const PAIRED: u64 = 1_800_000_000;
    const DAY: u64 = 86_400;

    fn paired_at(id: &str, token: &str, created: u64, seen: u64) -> PairedDevice {
        PairedDevice {
            created_unix: created,
            ..device(id, &hash_token(token), seen)
        }
    }

    #[test]
    fn a_device_older_than_thirty_days_is_refused() -> Result<(), String> {
        let dir = scratch("expiry")?;
        let devices = Devices::load(&dir);
        devices
            .add(paired_at("a", "tok", PAIRED, PAIRED))
            .map_err(|e| format!("{e:?}"))?;
        let tok = TokenHash::of("tok");
        assert!(devices.authenticate(&tok, PAIRED + 29 * DAY).is_some());
        assert_eq!(devices.authenticate(&tok, PAIRED + 31 * DAY), None);
        assert_eq!(
            devices.authenticate_basic("a", &tok, PAIRED + 31 * DAY),
            None
        );
        Ok(())
    }

    #[test]
    fn setting_the_clock_back_does_not_revive_a_device() -> Result<(), String> {
        let dir = scratch("clock-back")?;
        let devices = Devices::load(&dir);
        // Last seen by a clock that already passed the thirty days.
        devices
            .add(paired_at("a", "tok", PAIRED, PAIRED + 31 * DAY))
            .map_err(|e| format!("{e:?}"))?;
        let tok = TokenHash::of("tok");
        assert_eq!(devices.authenticate(&tok, PAIRED + DAY), None);
        Ok(())
    }

    #[test]
    fn a_pairing_date_from_an_unset_clock_starts_the_thirty_days_at_first_use() -> Result<(), String>
    {
        let dir = scratch("unset-clock")?;
        let devices = Devices::load(&dir);
        devices
            .add(paired_at("a", "tok", 1, 1))
            .map_err(|e| format!("{e:?}"))?;
        let tok = TokenHash::of("tok");
        assert!(devices.authenticate(&tok, PAIRED).is_some());
        assert_eq!(Devices::load(&dir).snapshot()[0].created_unix, PAIRED);
        assert_eq!(devices.authenticate(&tok, PAIRED + 31 * DAY), None);
        Ok(())
    }

    #[test]
    fn a_full_list_of_expired_devices_accepts_a_new_one() -> Result<(), String> {
        let dir = scratch("full-expired")?;
        let devices = Devices::load(&dir);
        for number in 0..MAX_DEVICES {
            devices
                .add(paired_at(&format!("d{number}"), "x", PAIRED, PAIRED))
                .map_err(|e| format!("{e:?}"))?;
        }
        let later = PAIRED + 31 * DAY;
        devices
            .add(paired_at("new", "tok", later, later))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(devices.snapshot().len(), 1);
        Ok(())
    }

    #[test]
    fn a_full_list_evicts_the_least_recently_used() -> Result<(), String> {
        let dir = scratch("full-lru")?;
        let devices = Devices::load(&dir);
        for number in 0..MAX_DEVICES as u64 {
            let seen = PAIRED + if number == 3 { 0 } else { 100 + number };
            devices
                .add(paired_at(&format!("d{number}"), "x", PAIRED, seen))
                .map_err(|e| format!("{e:?}"))?;
        }
        devices
            .add(paired_at("new", "tok", PAIRED + 500, PAIRED + 500))
            .map_err(|e| format!("{e:?}"))?;
        let ids: Vec<String> = devices.snapshot().into_iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), MAX_DEVICES);
        assert!(!ids.contains(&"d3".to_owned()), "{ids:?}");
        assert!(ids.contains(&"new".to_owned()));
        Ok(())
    }

    #[test]
    fn a_damaged_device_list_is_kept_aside_before_a_new_pairing_replaces_it() -> Result<(), String>
    {
        let dir = scratch("damaged")?;
        let path = dir.join(COMPANION_FILE);
        std::fs::write(&path, "{not json").map_err(|err| err.to_string())?;
        assert!(load_devices(&dir).is_empty());
        let kept = std::fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&path))
            .map_err(|err| err.to_string())?;
        assert_eq!(kept, "{not json");
        Ok(())
    }
}
