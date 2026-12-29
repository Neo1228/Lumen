//! What keeps a file restore from destroying later work: it belongs to one chat, expires, waits
//! for writers, names files that changed since the checkpoint and backs them up first.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::timeutil::now_secs;

use crate::State;
use crate::checkpoints::{MAX_OBJECT_BYTES, PendingFileRewind};
use crate::i18n::{Arg, display_arg, tr, tr_args};
use crate::status::StatusMessage;

/// How long a requested restore stays confirmable.
pub(crate) const RESTORE_EXPIRY: Duration = Duration::from_secs(600);
/// Backups kept before the oldest is removed.
const KEPT_BACKUPS: usize = 10;

/// The hash of the file at `path` now: `Ok(None)` when it does not exist, `Err` when it cannot be
/// compared (too large, unreadable, not a file).
pub(crate) fn disk_hash(path: &Path) -> Result<Option<String>, ()> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_OBJECT_BYTES as u64 => fs::read(path)
            .map(|bytes| Some(lumen_common::hash::sha256_hex(&bytes)))
            .map_err(|_unreadable| ()),
        _ => Err(()),
    }
}

/// Copy every file a restore is about to replace under `dir`. `None` when none of them exists.
pub(crate) fn back_up(
    dir: &Path,
    root: &Path,
    targets: &[PathBuf],
) -> std::io::Result<Option<PathBuf>> {
    let existing: Vec<&PathBuf> = targets.iter().filter(|target| target.is_file()).collect();
    if existing.is_empty() {
        return Ok(None);
    }
    lumen_core::fsutil::ensure_private_dir(dir)?;
    let stamp = now_secs();
    let mut serial = 0u32;
    let folder = loop {
        let folder = dir.join(format!("{stamp}-{serial:04}"));
        if !folder.exists() {
            break folder;
        }
        serial += 1;
    };
    lumen_core::fsutil::ensure_private_dir(&folder)?;
    for target in existing {
        let relative = target.strip_prefix(root).unwrap_or(target);
        let copy = folder.join(relative);
        if let Some(parent) = copy.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(target, copy)?;
    }
    let mut kept: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    kept.sort();
    let surplus = kept.len().saturating_sub(KEPT_BACKUPS);
    for old in kept.into_iter().take(surplus) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(Some(folder))
}

/// What the person should know before confirming: files a restore would overwrite although they
/// changed since, and files it cannot restore.
pub(crate) fn restore_warning(rewind: &PendingFileRewind) -> Option<String> {
    let changed = (!rewind.changed.is_empty()).then(|| {
        tr_args(
            "checkpoint.restore.changed",
            &[("files", Arg::Str(&display_arg(&rewind.changed.join(", "))))],
        )
    });
    let warnings: Vec<String> = changed
        .into_iter()
        .chain(kept_warning(&rewind.kept))
        .collect();
    (!warnings.is_empty()).then(|| warnings.join(" "))
}

/// Names the files a restore leaves as they are, if any.
pub(crate) fn kept_warning(kept: &[String]) -> Option<String> {
    (!kept.is_empty()).then(|| {
        tr_args(
            "checkpoint.restore.kept",
            &[("files", Arg::Str(&display_arg(&kept.join(", "))))],
        )
    })
}

impl State {
    /// `text` followed by the names of files changed since the pending restore's checkpoint.
    pub(crate) fn with_restore_warning(&self, text: String) -> String {
        match self.pending_file_rewind().and_then(restore_warning) {
            Some(warning) => format!("{text} {warning}"),
            None => text,
        }
    }

    /// Why the pending restore would lose later work, for the confirm row.
    pub fn restore_changed_warning(&self) -> Option<String> {
        self.pending_file_rewind().and_then(restore_warning)
    }

    pub fn confirm_file_rewind(&mut self) -> bool {
        let Some(rewind) = self.chat.checkpoints.pending_rewind() else {
            self.status =
                StatusMessage::error(tr("state.msg.no_file_restore_is_waiting_for_confirmation"));
            return false;
        };
        let workspace = rewind.workspace.clone();
        if rewind.session_id != self.active_session_id() {
            self.status = StatusMessage::error(tr("checkpoint.restore.other_chat"));
            return false;
        }
        if self.store.clock.since(rewind.requested) > RESTORE_EXPIRY {
            self.chat.checkpoints.cancel_rewind();
            self.status = StatusMessage::error(tr("checkpoint.restore.expired"));
            return false;
        }
        if self.folder_writer(&workspace, "").is_some() {
            self.status = StatusMessage::error(tr("checkpoint.restore.busy"));
            return false;
        }
        match self.chat.checkpoints.confirm_rewind() {
            Ok((count, backup)) => {
                let mut text = tr_args(
                    "a11y_i18n.plural.state.msg.restored_count_file_s_to_the_checkpoint",
                    &[("count", Arg::Str(&display_arg(&count)))],
                );
                if let Some(folder) = backup {
                    text.push(' ');
                    text.push_str(&tr_args(
                        "checkpoint.restore.backup",
                        &[("path", Arg::Str(&display_arg(&folder.display())))],
                    ));
                }
                self.status = StatusMessage::success(text);
                self.save();
                true
            }
            Err(message) => {
                self.status = StatusMessage::error(message);
                false
            }
        }
    }
}
