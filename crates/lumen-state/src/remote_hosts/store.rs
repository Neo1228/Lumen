//! What the remote features remember between runs, in `<data dir>/remote.json`: which chat
//! works on which host, saved port forwards, hosts to reconnect and the mirrored files.
//!
//! Hosts are named by their address, port and jump host, so renaming a saved host or
//! reordering the list keeps the links.

use std::collections::BTreeMap;
use std::path::Path;

use lumen_terminal::terminal_store::RemoteTerminal;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::settings::RemoteHost;

const FILE: &str = "remote.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// The machine a remote item belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HostKey {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub jump: String,
}

impl HostKey {
    pub(crate) fn of(host: &RemoteHost) -> Self {
        Self {
            host: host.host.clone(),
            port: host.port,
            jump: host.jump_host.clone(),
        }
    }

    pub(crate) fn of_terminal(remote: &RemoteTerminal) -> Self {
        Self {
            host: remote.host.clone(),
            port: remote.port,
            jump: remote.jump_host.clone(),
        }
    }

    /// Short stable digest, for directory names.
    pub(crate) fn digest(&self) -> String {
        let text = format!("{}\0{:?}\0{}", self.host, self.port, self.jump);
        lumen_common::hash::sha256_hex(text.as_bytes())[..8].to_owned()
    }
}

/// A model of a host, chosen for a remote chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteModel {
    pub provider: String,
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<lumen_provider::Effort>,
}

/// A chat session whose turns run on a remote host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteChat {
    /// The host's model this chat runs on; its own choice without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<RemoteModel>,
    pub host: HostKey,
    /// Label of the saved host when the chat was created.
    pub label: String,
    /// Directory on the host the turns work in.
    pub workspace: String,
    /// Session on the host that holds the conversation the agent sees.
    #[serde(default)]
    pub remote_session: Option<String>,
    /// A turn that was started and has not been seen to finish.
    #[serde(default)]
    pub turn: Option<String>,
    /// Spend and file records of that turn already recorded here, so that following the turn
    /// again does not count them twice.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub recorded: usize,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference"
)]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// A port forward to start again when its host is connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedForward {
    pub host: HostKey,
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    #[serde(default)]
    pub label: String,
}

/// A remote file opened in the editor through a local copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MirrorFile {
    pub host: HostKey,
    pub label: String,
    pub workspace: String,
    /// Path inside the workspace, with `/` separators.
    pub path: String,
    /// SHA-256 the host's file had when it was last read or written; `None` overwrites.
    #[serde(default)]
    pub sha256: Option<String>,
    /// The local copy holds changes the host has not accepted.
    #[serde(default)]
    pub pending: bool,
    /// Only the start of the file was read: saving it would cut it on the host.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct RemoteStore {
    /// By local session id.
    #[serde(default)]
    pub chats: BTreeMap<String, RemoteChat>,
    #[serde(default)]
    pub forwards: Vec<SavedForward>,
    /// Hosts that were connected when the app closed.
    #[serde(default)]
    pub reconnect: Vec<HostKey>,
    /// The folder last opened on each host.
    #[serde(default)]
    folders: Vec<(HostKey, String)>,
    /// By path below the mirror directory, with `/` separators.
    #[serde(default)]
    pub files: BTreeMap<String, MirrorFile>,
    /// What this window last read or wrote, so that a save keeps other windows' changes.
    #[serde(skip)]
    file: lumen_core::fsutil::SharedFile,
}

impl RemoteStore {
    pub(crate) fn folder(&self, host: &HostKey) -> Option<String> {
        self.folders
            .iter()
            .find(|(key, _)| key == host)
            .map(|(_, folder)| folder.clone())
    }

    pub(crate) fn remember_folder(&mut self, host: &HostKey, folder: String) {
        self.folders.retain(|(key, _)| key != host);
        self.folders.push((host.clone(), folder));
    }

    fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let mut store: Self = lumen_common::store_file::load_json_capped(&path, MAX_BYTES);
        store.file = lumen_core::fsutil::SharedFile::read(&path, &store);
        store
    }

    fn save(&mut self, data_dir: &Path) -> std::io::Result<()> {
        let mut shared = std::mem::take(&mut self.file);
        let saved = shared.save(&data_dir.join(FILE), MAX_BYTES, self, |text| {
            serde_json::from_str(text).ok()
        });
        self.file = shared;
        saved
    }
}

impl State {
    pub(crate) fn remote_store(&self) -> &RemoteStore {
        self.app
            .settings_ui
            .remote
            .store
            .get_or_init(|| RemoteStore::load(&self.host.data_dir))
    }

    /// Change the remembered remote state and write it.
    pub(crate) fn edit_remote_store(&mut self, edit: impl FnOnce(&mut RemoteStore)) {
        self.remote_store();
        let Some(store) = self.app.settings_ui.remote.store.get_mut() else {
            return;
        };
        edit(store);
        if let Err(err) = store.save(&self.host.data_dir) {
            self.status = crate::status::StatusMessage::error(lumen_i18n::tr_with(
                "terminal_browser.remote.save_failed",
                &[("err", &err)],
            ));
        }
    }

    /// Position of the saved host for `key`.
    pub(crate) fn remote_host_index(&self, key: &HostKey) -> Option<usize> {
        self.remote_hosts()
            .iter()
            .position(|host| HostKey::of(host) == *key)
    }
}
