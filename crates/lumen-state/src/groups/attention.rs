//! Inbox, toasts, sounds, keep-awake and the pet.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use lumen_integrations::keepawake::KeepAwakeGuard;
use lumen_integrations::keepawake::KeepAwakeMode;

use crate::notify;
use crate::pet;
use crate::types::InboxEntry;

/// Inbox, toasts, sounds, keep-awake and the pet.
pub(crate) struct Attention {
    pub(crate) keepawake_mode: KeepAwakeMode,
    keepawake_guard: Option<KeepAwakeGuard>,
    pub(crate) notifications: bool,
    pub(crate) inbox: Vec<InboxEntry>,
    pub(crate) notify: notify::NotifyState,
    muted_workspaces: Vec<String>,
    /// Canonical form of each path the mute check saw (`None`: it did not resolve), so the
    /// sidebar does not resolve every row and entry again on every frame.
    canonical: RefCell<HashMap<String, Option<String>>>,
    /// Desktop pet feature gate, visibility and animation frame.
    pub(crate) pet: pet::PetState,
}

impl Attention {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            keepawake_mode: KeepAwakeMode::Off,
            keepawake_guard: None,
            notifications: false,
            inbox: Vec::new(),
            notify: notify::NotifyState::new(),
            muted_workspaces: Vec::new(),
            canonical: RefCell::default(),
            pet: pet::PetState::new(data_dir),
        }
    }

    /// Workspaces whose notifications are silenced, as stored.
    pub(crate) fn muted_workspaces(&self) -> &[String] {
        &self.muted_workspaces
    }

    pub(crate) fn load_muted(&mut self, workspaces: Vec<String>) {
        self.muted_workspaces = workspaces;
        self.forget_canonical_paths();
    }

    /// Whether `path` is silenced, as stored or after resolving links.
    pub(crate) fn is_muted(&self, path: &Path) -> bool {
        if self.muted_workspaces.is_empty() {
            return false;
        }
        let text = path.to_string_lossy();
        if self.muted_workspaces.iter().any(|entry| *entry == text) {
            return true;
        }
        let mut cache = self.canonical.borrow_mut();
        let Some(wanted) = canonical(&mut cache, &text) else {
            return false;
        };
        self.muted_workspaces
            .iter()
            .any(|entry| *entry == wanted || canonical(&mut cache, entry).as_ref() == Some(&wanted))
    }

    /// Resolve paths again: the folders on disk may have changed.
    pub(crate) fn forget_canonical_paths(&self) {
        self.canonical.borrow_mut().clear();
    }

    /// Silence `key` once; an entry already there keeps its place.
    pub(crate) fn mute(&mut self, key: String) {
        if !self.muted_workspaces.contains(&key) {
            self.muted_workspaces.push(key);
            self.forget_canonical_paths();
        }
    }

    /// Silence or unsilence `key`; a silenced entry moves to the end of the list.
    pub(crate) fn set_muted(&mut self, key: &str, muted: bool) {
        self.muted_workspaces.retain(|entry| entry != key);
        if muted {
            self.muted_workspaces.push(key.to_owned());
        }
        self.forget_canonical_paths();
    }

    /// True while the system is being kept awake.
    pub(crate) fn keepawake_held(&self) -> bool {
        self.keepawake_guard
            .as_ref()
            .is_some_and(KeepAwakeGuard::active)
    }

    /// Acquire or release the keep-awake guard; true when that changed something.
    pub(crate) fn hold_keepawake(&mut self, want: bool) -> bool {
        if want == self.keepawake_guard.is_some() {
            return false;
        }
        self.keepawake_guard = want.then(KeepAwakeGuard::acquire);
        true
    }
}

fn canonical(cache: &mut HashMap<String, Option<String>>, path: &str) -> Option<String> {
    if let Some(found) = cache.get(path) {
        return found.clone();
    }
    let found = lumen_common::paths::canonicalize(Path::new(path))
        .ok()
        .map(|resolved| resolved.to_string_lossy().into_owned());
    cache.insert(path.to_owned(), found.clone());
    found
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_link_to_a_muted_folder_is_muted_and_new_folders_are_seen_after_forgetting() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mute", "links");
        let real = dir.join("real");
        let link = dir.join("link");
        let mut attention = Attention::new(&dir);
        assert!(!attention.is_muted(&link), "nothing is muted");
        attention.set_muted(&link.to_string_lossy(), true);
        assert!(attention.is_muted(&link), "the stored text matches");
        assert!(!attention.is_muted(&real));
        std::fs::create_dir(&real).expect("real");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        attention.forget_canonical_paths();
        assert!(
            attention.is_muted(&real),
            "the entry resolves to the folder"
        );
        attention.set_muted(&link.to_string_lossy(), false);
        assert!(!attention.is_muted(&real), "unmuting drops the cache");
    }
}
