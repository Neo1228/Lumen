//! The parts of `sessions.json` every window shares: muted and recent folders, workspace notes
//! and the inbox. A window keeps its own change and takes everything else from the store; tabs
//! and layout stay per window.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::{InboxEntry, WorkspaceMeta};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SharedFields {
    muted: Vec<String>,
    meta: HashMap<String, WorkspaceMeta>,
    recent: Vec<String>,
    inbox: Vec<InboxEntry>,
}

/// What tells two notices apart: each window numbers its own, so the id cannot.
type NoticeKey = (u64, String, String, String, String);

fn notice_key(entry: &InboxEntry) -> NoticeKey {
    (
        entry.ts,
        entry.session_id.clone(),
        entry.kind.clone(),
        entry.title.clone(),
        entry.body.clone(),
    )
}

/// Three-way merge by key: mine where it differs from `base`, otherwise `disk`.
fn merge_map<K: Clone + Eq + std::hash::Hash, V: Clone + PartialEq>(
    base: &HashMap<K, V>,
    mine: &HashMap<K, V>,
    mut disk: HashMap<K, V>,
) -> HashMap<K, V> {
    for key in mine.keys().chain(base.keys()) {
        let value = mine.get(key);
        if value == base.get(key) {
            continue;
        }
        match value {
            Some(value) => disk.insert(key.clone(), value.clone()),
            None => disk.remove(key),
        };
    }
    disk
}

/// Recent folders are ordered: my order comes first, with what others added and without what
/// they removed. The folder I opened last always stays.
fn merge_recent(base: &[String], mine: &[String], disk: Vec<String>) -> Vec<String> {
    if mine == base {
        return disk;
    }
    let mut merged: Vec<String> = mine
        .iter()
        .enumerate()
        .filter(|(at, path)| *at == 0 || !base.contains(path) || disk.contains(path))
        .map(|(_, path)| path.clone())
        .collect();
    merged.extend(
        disk.into_iter()
            .filter(|path| !mine.contains(path) && !base.contains(path)),
    );
    merged.truncate(crate::workspace::RECENT_WORKSPACES_MAX);
    merged
}

fn merge_inbox(base: &[InboxEntry], mine: &[InboxEntry], disk: &[InboxEntry]) -> Vec<InboxEntry> {
    // The read mark is the only part of a notice that changes.
    let by_key = |entries: &[InboxEntry]| -> HashMap<NoticeKey, bool> {
        entries
            .iter()
            .map(|entry| (notice_key(entry), entry.read))
            .collect()
    };
    let mut kept = merge_map(&by_key(base), &by_key(mine), by_key(disk));
    let mut merged: Vec<InboxEntry> = mine
        .iter()
        .chain(disk)
        .filter_map(|entry| {
            let read = kept.remove(&notice_key(entry))?;
            Some(InboxEntry {
                read,
                ..entry.clone()
            })
        })
        .collect();
    merged.sort_by_key(|entry| std::cmp::Reverse(entry.ts));
    merged.truncate(crate::inbox::INBOX_MAX);
    let mut used = HashSet::new();
    let mut next = merged.iter().map(|entry| entry.id).max().unwrap_or(0);
    for entry in &mut merged {
        if !used.insert(entry.id) {
            next = next.saturating_add(1);
            entry.id = next;
        }
    }
    merged
}

impl SharedFields {
    pub(super) fn of(state: &State) -> Self {
        Self {
            muted: state.attention.muted_workspaces().to_vec(),
            meta: state.ws.workspace_meta.clone(),
            recent: state.ws.recent_workspaces.clone(),
            inbox: state.attention.inbox.clone(),
        }
    }

    fn stored(persisted: &Persisted) -> Self {
        let plain = |paths: &[String]| paths.iter().cloned().map(plain_path_text).collect();
        Self {
            muted: plain(&persisted.muted_workspaces),
            meta: plain_keys(persisted.workspace_meta.clone().into_owned()),
            recent: plain(&persisted.recent_workspaces),
            inbox: persisted.inbox.to_vec(),
        }
    }

    fn merge(base: &Self, mine: &Self, disk: Self) -> Self {
        let mut muted = disk.muted;
        muted.retain(|path| mine.muted.contains(path) || !base.muted.contains(path));
        for path in &mine.muted {
            if !base.muted.contains(path) && !muted.contains(path) {
                muted.push(path.clone());
            }
        }
        Self {
            muted,
            meta: merge_map(&base.meta, &mine.meta, disk.meta),
            recent: merge_recent(&base.recent, &mine.recent, disk.recent),
            inbox: merge_inbox(&base.inbox, &mine.inbox, &disk.inbox),
        }
    }
}

impl State {
    /// Take over what another window stored in the shared parts. True when something changed.
    pub(super) fn merge_shared_fields(&mut self, persisted: &Persisted) -> bool {
        let disk = SharedFields::stored(persisted);
        let mine = SharedFields::of(self);
        let merged = SharedFields::merge(&self.store.session_sync.shared, &mine, disk.clone());
        // The store is the new base, so a change not written yet stays one.
        self.store.session_sync.shared = disk;
        if merged == mine {
            return false;
        }
        let added = merged
            .recent
            .iter()
            .filter(|path| !mine.recent.contains(path));
        self.store
            .session_sync
            .adopted_recent
            .extend(added.cloned());
        self.attention.load_muted(merged.muted);
        self.ws.workspace_meta = merged.meta;
        self.ws.recent_workspaces = merged.recent;
        self.attention.inbox = merged.inbox;
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::support::fresh_state;

    #[test]
    fn two_windows_keep_each_others_mutes_notes_and_notices() {
        let (mut first, dir) = fresh_state("shared-store");
        first.attention.load_muted(vec!["/one".to_owned()]);
        first.save();
        let mut second = crate::State::new_with_data_dir(dir.join("data"));
        assert_eq!(second.attention.muted_workspaces(), ["/one"]);
        // The first window unmutes; the second, not knowing, mutes another folder.
        first.attention.load_muted(Vec::new());
        first.push_inbox("from first", "", "job", "");
        first.save();
        second
            .attention
            .load_muted(vec!["/one".to_owned(), "/two".to_owned()]);
        second
            .ws
            .workspace_meta
            .entry("/two".to_owned())
            .or_default()
            .comment = "kept".to_owned();
        second.push_inbox("from second", "", "job", "");
        second.save();
        first.ingest_external_sessions();
        for state in [&first, &second] {
            assert_eq!(state.attention.muted_workspaces(), ["/two"]);
            assert_eq!(state.ws.workspace_meta["/two"].comment, "kept");
            let titles: Vec<&str> = state
                .attention
                .inbox
                .iter()
                .map(|entry| entry.title.as_str())
                .collect();
            assert!(
                titles.contains(&"from first") && titles.contains(&"from second"),
                "{titles:?}"
            );
            assert_ne!(state.attention.inbox[0].id, state.attention.inbox[1].id);
        }
    }
}
