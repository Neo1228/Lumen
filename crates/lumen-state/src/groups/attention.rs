//! Inbox, toasts, sounds, keep-awake and the pet.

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
            pet: pet::PetState::new(data_dir),
        }
    }

    /// Workspaces whose notifications are silenced, as stored.
    pub(crate) fn muted_workspaces(&self) -> &[String] {
        &self.muted_workspaces
    }

    pub(crate) fn load_muted(&mut self, workspaces: Vec<String>) {
        self.muted_workspaces = workspaces;
    }

    /// Silence `key` once; an entry already there keeps its place.
    pub(crate) fn mute(&mut self, key: String) {
        if !self.muted_workspaces.contains(&key) {
            self.muted_workspaces.push(key);
        }
    }

    /// Silence or unsilence `key`; a silenced entry moves to the end of the list.
    pub(crate) fn set_muted(&mut self, key: &str, muted: bool) {
        self.muted_workspaces.retain(|entry| entry != key);
        if muted {
            self.muted_workspaces.push(key.to_owned());
        }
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
