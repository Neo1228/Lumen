//! Remote files in the editor, and the remote repository's changes.
//!
//! A remote file is copied below `<data dir>/remote-files/<host>/<folder>/` and opened from
//! there, so the editor, highlighting and undo work unchanged. Saving writes the copy, then
//! the host's file, refusing to overwrite one that changed there meanwhile.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::store::{HostKey, MirrorFile};
use super::{RemoteConnect, RemoteStatus};
use crate::State;
use crate::status::StatusMessage;

/// Directory under the data dir holding the local copies.
const MIRROR_DIR: &str = "remote-files";
/// Longest diff shown inside a chat message, in lines.
const CHAT_DIFF_LINES: usize = 400;
/// The expected version of a file that must not exist on the host.
const ABSENT: &str = "absent";

/// A short name usable as one path component.
fn component(text: &str) -> String {
    let mut name: String = text
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ') {
                ch
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    name = name.trim_matches(['.', ' ']).to_owned();
    if name.is_empty() {
        "host".to_owned()
    } else {
        name
    }
}

/// `path` as a relative path without `..`, or `None`.
fn inside(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let plain = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (plain && !path.as_os_str().is_empty()).then(|| path.to_path_buf())
}

/// The mirror's folder for one host workspace, with `/` separators.
fn mirror_folder(label: &str, key: &HostKey, workspace: &str) -> String {
    let digest = lumen_common::hash::sha256_hex(workspace.as_bytes());
    format!(
        "{}-{}/{}-{}",
        component(label),
        key.digest(),
        component(&super::short_path(workspace)),
        &digest[..8]
    )
}

fn call(
    connect: &RemoteConnect,
    workspace: &str,
    op: &str,
    params: Value,
) -> Result<Value, String> {
    connect.open(Some(workspace))?.call(op, params)
}

impl State {
    /// Where local copies of remote files live, registered as a place the editor may open.
    pub(crate) fn remote_mirror_base(&self) -> PathBuf {
        let base = self.host.data_dir.join(MIRROR_DIR);
        let _ = lumen_core::fsutil::ensure_private_dir(&base);
        let base = lumen_common::paths::canonicalize(&base).unwrap_or(base);
        lumen_editor::editor::allow_external_root(&base);
        base
    }

    /// The mirrored file at local `path`, with its key in the store.
    fn mirror_entry(&self, path: &str) -> Option<(String, MirrorFile)> {
        let relative = Path::new(path)
            .strip_prefix(self.remote_mirror_base())
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let entry = self.remote_store().files.get(&relative)?.clone();
        Some((relative, entry))
    }

    /// `host: path` for a mirrored file, so headers and tabs say where it really is.
    #[must_use]
    pub fn remote_file_label(&self, path: &str) -> Option<String> {
        if !Path::new(path).is_absolute() {
            return None;
        }
        let (_, entry) = self.mirror_entry(path)?;
        Some(crate::i18n::tr_with(
            "terminal_browser.remote.file_label",
            &[("host", &entry.label), ("path", &entry.path)],
        ))
    }

    /// Open `path` of the workspace open on saved host `index` in the editor.
    pub fn remote_open_file(&mut self, index: usize, path: &str) {
        self.remote_open_file_at(index, path, None);
    }

    /// [`Self::remote_open_file`] with the caret on `position` (1-based line and column).
    pub(crate) fn remote_open_file_at(
        &mut self,
        index: usize,
        path: &str,
        position: Option<(u32, u32)>,
    ) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let workspace = self
            .remote_session(index)
            .filter(|session| session.status == RemoteStatus::Connected)
            .and_then(|session| session.workspace.clone());
        let (Some(workspace), Some(connect), Some(relative)) =
            (workspace, self.remote_connect_for(index), inside(path))
        else {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.connect_first",
                &[("host", &host.label)],
            ));
            return;
        };
        let key = HostKey::of(&host);
        let folder = mirror_folder(&host.label, &key, &workspace);
        let (entry_key, local) = self.mirror_slot(&folder, path, &relative);
        // Unsaved typing keeps the version it started from: reading the host's copy again would
        // let the next save overwrite what changed there.
        let typing = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty && Path::new(&editor.path) == local.as_path());
        if typing {
            self.show_remote_file(&local);
            self.place_caret(position);
            return;
        }
        // Changes the host has not accepted are never replaced by its copy.
        if self
            .remote_store()
            .files
            .get(&entry_key)
            .is_some_and(|entry| entry.pending)
            && local.is_file()
        {
            self.show_remote_file(&local);
            self.place_caret(position);
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.file_unsent",
                &[("host", &host.label)],
            ));
            return;
        }
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "terminal_browser.remote.opening",
            &[("path", &path), ("host", &host.label)],
        ));
        let remote_path = path.to_owned();
        let label = host.label.clone();
        self.spawn_task(
            "ssh",
            {
                let (workspace, remote_path, local) =
                    (workspace.clone(), remote_path.clone(), local.clone());
                move || {
                    let reply = call(
                        &connect,
                        &workspace,
                        "read_file",
                        json!({"path": remote_path}),
                    )?;
                    let content = reply
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if let Some(parent) = local.parent() {
                        lumen_core::fsutil::ensure_private_dir(parent)
                            .map_err(|err| err.to_string())?;
                    }
                    lumen_core::fsutil::write_private(&local, content)
                        .map_err(|err| err.to_string())?;
                    Ok::<_, String>(reply)
                }
            },
            move |state, result| match result {
                Ok(reply) => {
                    let truncated = reply.get("truncated").and_then(Value::as_bool) == Some(true);
                    let sha256 = reply
                        .get("sha256")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    state.edit_remote_store(|store| {
                        store.files.insert(
                            entry_key,
                            MirrorFile {
                                host: key,
                                label: label.clone(),
                                workspace,
                                path: remote_path,
                                sha256,
                                pending: false,
                                truncated,
                            },
                        );
                    });
                    state.show_remote_file(&local);
                    state.place_caret(position);
                    if truncated {
                        state.status = StatusMessage::info(crate::i18n::tr_with(
                            "terminal_browser.remote.file_truncated",
                            &[("host", &label)],
                        ));
                    }
                }
                Err(err) => state.status = StatusMessage::error(err),
            },
        );
    }

    /// The store key and local copy of host file `path` in `folder`. A hash of the exact path
    /// is part of both: macOS and Windows ignore letter case, so `Makefile` and `makefile` of
    /// one host would otherwise share one copy and a save would write the wrong one.
    fn mirror_slot(&self, folder: &str, path: &str, relative: &Path) -> (String, PathBuf) {
        let base = self.remote_mirror_base();
        // A copy from before the hash that still holds edits the host never got stays in use.
        let old = format!("{folder}/{path}");
        let old_local = base.join(folder).join(relative);
        let unsent = self.remote_store().files.get(&old).is_some_and(|entry| {
            entry.path == path
                && (entry.pending && old_local.is_file()
                    || self.code.editor.as_ref().is_some_and(|editor| {
                        editor.dirty && Path::new(&editor.path) == old_local.as_path()
                    }))
        });
        if unsent {
            return (old, old_local);
        }
        let digest = lumen_common::hash::sha256_hex(path.as_bytes());
        let short = &digest[..8];
        (
            format!("{folder}/{short}/{path}"),
            base.join(folder).join(short).join(relative),
        )
    }

    /// Put the caret on a 1-based line and column of the open editor.
    fn place_caret(&mut self, position: Option<(u32, u32)>) {
        let (Some((line, column)), Some(editor)) = (position, self.code.editor.as_ref()) else {
            return;
        };
        let before: usize = editor
            .text
            .split_inclusive('\n')
            .take(line.saturating_sub(1) as usize)
            .map(str::len)
            .sum();
        let inside: usize = editor.text[before..]
            .chars()
            .take_while(|ch| *ch != '\n')
            .take(column.saturating_sub(1) as usize)
            .map(char::len_utf8)
            .sum();
        self.set_caret(before + inside);
    }

    /// Open the local copy, reading it again when it is already on screen.
    fn show_remote_file(&mut self, local: &Path) {
        self.close_settings();
        let path = local.display().to_string();
        let open = self
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path == path && !editor.dirty);
        self.open_file(&path);
        if open {
            self.reload_editor();
        }
    }

    /// After the editor saved `path`: write a mirrored file to its host.
    pub(crate) fn remote_after_save(&mut self, path: &str) {
        if !Path::new(path).is_absolute() {
            return;
        }
        let Some((entry_key, entry)) = self.mirror_entry(path) else {
            return;
        };
        if entry.truncated {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.not_saved_truncated",
                &[("host", &entry.label)],
            ));
            return;
        }
        self.edit_remote_store(|store| {
            if let Some(file) = store.files.get_mut(&entry_key) {
                file.pending = true;
            }
        });
        let Some(index) = self.remote_host_index(&entry.host) else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let Some(connect) = self.remote_connect_for(index) else {
            return;
        };
        // One write per file at a time: a second one would still expect the older version and
        // report the first as a change made on the host.
        if let Some(again) = self.app.settings_ui.remote.saving.get_mut(&entry_key) {
            *again = true;
            return;
        }
        self.app
            .settings_ui
            .remote
            .saving
            .insert(entry_key.clone(), false);
        self.status = StatusMessage::info(crate::i18n::tr_with(
            "terminal_browser.remote.saving",
            &[("host", &entry.label)],
        ));
        let local = PathBuf::from(path);
        let saved = path.to_owned();
        let (workspace, remote_path, expected) = (
            entry.workspace.clone(),
            entry.path.clone(),
            entry.sha256.clone(),
        );
        self.spawn_task(
            "ssh",
            move || {
                let content = std::fs::read_to_string(&local).map_err(|err| err.to_string())?;
                let mut params = json!({"path": remote_path, "content": content});
                if let (Some(object), Some(expected)) = (params.as_object_mut(), expected) {
                    object.insert("expected".to_owned(), json!(expected));
                }
                call(&connect, &workspace, "write_file", params)
            },
            move |state, result| {
                if state.remote_saved(&entry_key, &entry, result) {
                    state.remote_after_save(&saved);
                }
            },
        );
    }

    /// Record how a write ended; true when the file was saved again meanwhile and is to be sent.
    fn remote_saved(
        &mut self,
        entry_key: &str,
        entry: &MirrorFile,
        result: Result<Value, String>,
    ) -> bool {
        let again = self.app.settings_ui.remote.saving.remove(entry_key) == Some(true);
        let arguments: [(&str, &dyn std::fmt::Display); 2] =
            [("path", &entry.path), ("host", &entry.label)];
        match result {
            Ok(reply) => {
                let conflict = reply.get("conflict").and_then(Value::as_bool) == Some(true);
                // After a conflict the next save replaces the version reported here, and no
                // later one: the user was told about this one.
                let sha256 = reply
                    .get("sha256")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| conflict.then(|| ABSENT.to_owned()));
                self.edit_remote_store(|store| {
                    if let Some(file) = store.files.get_mut(entry_key) {
                        file.sha256 = sha256;
                        file.pending = conflict;
                    }
                });
                self.status = if conflict {
                    StatusMessage::error(crate::i18n::tr_with(
                        "terminal_browser.remote.save_conflict",
                        &arguments,
                    ))
                } else {
                    StatusMessage::success(crate::i18n::tr_with(
                        "terminal_browser.remote.saved",
                        &arguments,
                    ))
                };
                return again && !conflict;
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_with(
                    "terminal_browser.remote.save_remote_failed",
                    &[("host", &entry.label), ("err", &err)],
                ));
            }
        }
        false
    }

    /// Show the remote repository's status and diff: in the remote chat when one is open, and
    /// the whole diff in the editor. `workspace` defaults to the host's open one.
    pub fn remote_show_changes(&mut self, index: usize, workspace: Option<String>) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let workspace = workspace.or_else(|| {
            self.remote_session(index)
                .and_then(|session| session.workspace.clone())
        });
        let (Some(workspace), Some(connect)) = (workspace, self.remote_connect_for(index)) else {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.connect_first",
                &[("host", &host.label)],
            ));
            return;
        };
        let key = HostKey::of(&host);
        let file = self
            .remote_mirror_base()
            .join(mirror_folder(&host.label, &key, &workspace))
            .join(".changes")
            .join("changes.diff");
        let in_chat = self
            .active_remote_chat()
            .is_some_and(|chat| chat.host == key && chat.workspace == workspace);
        let label = host.label.clone();
        self.spawn_task(
            "ssh",
            {
                let (workspace, file) = (workspace.clone(), file.clone());
                move || {
                    let mut link = connect.open(Some(&workspace))?;
                    let status = link.call("git_status", json!({}))?;
                    let diff = link.call("git_diff", json!({}))?;
                    let text = diff.get("diff").and_then(Value::as_str).unwrap_or_default();
                    if let Some(parent) = file.parent() {
                        lumen_core::fsutil::ensure_private_dir(parent)
                            .map_err(|err| err.to_string())?;
                    }
                    lumen_core::fsutil::write_private(&file, text)
                        .map_err(|err| err.to_string())?;
                    Ok::<_, String>((status, diff))
                }
            },
            move |state, result| {
                let (status, diff) = match result {
                    Ok(replies) => replies,
                    Err(err) => {
                        state.status = StatusMessage::error(err);
                        return;
                    }
                };
                if status.get("repo").and_then(Value::as_bool) != Some(true) {
                    state.status = StatusMessage::info(crate::i18n::tr_with(
                        "terminal_browser.remote.not_a_repository",
                        &[("host", &label)],
                    ));
                    return;
                }
                let text = diff.get("diff").and_then(Value::as_str).unwrap_or_default();
                if in_chat {
                    state.push_system(changes_message(&label, &status, text));
                }
                if text.is_empty() {
                    state.status = StatusMessage::info(crate::i18n::tr_with(
                        "terminal_browser.remote.no_changes",
                        &[("host", &label)],
                    ));
                } else if !in_chat {
                    state.show_remote_file(&file);
                }
            },
        );
    }
}

/// The chat message for a remote `git status` and diff.
fn changes_message(host: &str, status: &Value, diff: &str) -> String {
    let branch = status
        .get("branch")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut text = crate::i18n::tr_with(
        "terminal_browser.remote.changes_title",
        &[("host", &host), ("branch", &branch)],
    );
    let files = status.get("files").and_then(Value::as_array);
    if files.is_none_or(Vec::is_empty) {
        text.push_str("\n\n");
        text.push_str(&crate::i18n::tr_with(
            "terminal_browser.remote.no_changes",
            &[("host", &host)],
        ));
        return text;
    }
    text.push_str("\n\n```\n");
    for file in files.into_iter().flatten() {
        let field = |key: &str| file.get(key).and_then(Value::as_str).unwrap_or_default();
        text.push_str(&format!("{} {}\n", field("code"), field("path")));
    }
    text.push_str("```\n");
    if !diff.is_empty() {
        text.push_str("\n```diff\n");
        for line in diff.lines().take(CHAT_DIFF_LINES) {
            text.push_str(line);
            text.push('\n');
        }
        if diff.lines().count() > CHAT_DIFF_LINES {
            text.push_str("…\n");
        }
        text.push_str("```\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_paths_stay_below_the_mirror() {
        assert_eq!(inside("src/main.rs"), Some(PathBuf::from("src/main.rs")));
        for bad in ["", "../x", "a/../../x", "/etc/passwd"] {
            assert_eq!(inside(bad), None, "{bad}");
        }
        let key = HostKey {
            host: "me@box".to_owned(),
            ..HostKey::default()
        };
        let folder = mirror_folder("Build/../box", &key, "/srv/app");
        assert_eq!(folder.matches('/').count(), 1, "{folder}");
        assert_eq!(inside(&folder), Some(PathBuf::from(&folder)), "{folder}");
        assert_eq!(component(".."), "host");
    }
}
