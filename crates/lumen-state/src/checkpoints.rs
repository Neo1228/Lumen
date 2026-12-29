//! Per-turn workspace checkpoints: content-addressed file snapshots taken from agent tool changes,
//! a bounded on-disk store in the data directory, and confirmed rollback to a chosen turn.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use lumen_core::timeutil::now_secs;
use lumen_provider::{FileChange, FileContent};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

mod record;
mod restore;
mod store;
mod turn;
mod undo;
use self::restore::{decoded, object_dir_bytes, remove_unreferenced, safe_relative};

const DIR_NAME: &str = "checkpoints";
const INDEX_FILE: &str = "index.json";
const OBJECTS_DIR: &str = "objects";
const BACKUPS_DIR: &str = "backups";
/// Separates the chat id from the agent number in the key of a subagent's checkpoint.
const AGENT_MARK: char = '\u{1}';
/// Separates a chat's (or its subagent's) pending key from another repository of its task.
const ROOT_MARK: char = '\u{2}';
/// Largest single blob kept; bigger changes are still previewed but cannot be rolled back.
pub(crate) const MAX_OBJECT_BYTES: usize = 2 * 1024 * 1024;
/// Turns kept before the oldest are pruned.
const MAX_TURNS: usize = 200;
/// Largest index file read or written.
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
/// Largest index file still read, so one written past the limit is trimmed and not dropped.
const MAX_INDEX_READ_BYTES: u64 = 16 * MAX_INDEX_BYTES;
/// Guards the index and objects, which every window of one data directory shares.
const INDEX_LOCK: &str = "index.lock";
/// How long a commit waits for another window to finish with the index.
const INDEX_LOCK_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(300)
} else {
    std::time::Duration::from_secs(5)
};
/// Stands where the hash of a side would be when the file existed but its bytes were never seen.
/// Always paired with `stored: false`.
const UNSEEN: &str = "";
/// Total object directory budget; oldest turns are pruned past this.
const MAX_OBJECT_STORE_BYTES: u64 = 64 * 1024 * 1024;
/// Most changed files recorded per turn.
const MAX_FILES_PER_TURN: usize = 200;
/// Longest relative path accepted in a checkpoint.
const MAX_PATH_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileAction {
    Added,
    Modified,
    Deleted,
}

impl FileAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
        }
    }
}

/// One file changed in a turn, as hashes into the content-addressed object store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnChange {
    pub path: String,
    pub action: FileAction,
    /// SHA-256 of the file before the turn (`None` when the file did not exist).
    pub before: Option<String>,
    /// SHA-256 of the file after the turn (`None` when the file was deleted).
    pub after: Option<String>,
    /// False when the blob was too large to snapshot.
    pub before_stored: bool,
    pub after_stored: bool,
    pub added: u32,
    pub removed: u32,
    /// The file the turn found was executable, so a restore that recreates it makes it so.
    #[serde(default)]
    pub executable: bool,
}

fn saved_workspace<'de, D: serde::Deserializer<'de>>(source: D) -> Result<String, D::Error> {
    String::deserialize(source).map(crate::util::plain_path_text)
}

/// All files changed by one agent turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointTurn {
    pub id: u64,
    pub session_id: String,
    pub message_index: usize,
    /// Canonical workspace root at the time of the turn.
    #[serde(deserialize_with = "saved_workspace")]
    pub workspace: String,
    pub created: u64,
    pub files: Vec<TurnChange>,
    /// More files were touched than `MAX_FILES_PER_TURN`.
    #[serde(default)]
    pub truncated: bool,
}

impl CheckpointTurn {
    pub fn added_total(&self) -> u32 {
        self.files.iter().map(|file| file.added).sum()
    }

    pub fn removed_total(&self) -> u32 {
        self.files.iter().map(|file| file.removed).sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredIndex {
    version: u32,
    next_id: u64,
    turns: Vec<CheckpointTurn>,
}

#[derive(Clone, Debug)]
struct PendingChange {
    before: FileContent,
    after: FileContent,
    added: u32,
    removed: u32,
    executable: bool,
}

struct PendingTurn {
    session_id: String,
    message_index: usize,
    workspace: PathBuf,
    ordered: Vec<String>,
    files: HashMap<String, PendingChange>,
    truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewindPath {
    pub path: String,
    /// Desired content hash; `None` removes the file.
    pub content: Option<String>,
    pub action: FileAction,
    /// Make the written file executable.
    pub executable: bool,
}

/// A confirmed-pending file rollback produced by `/rewind files` or the chat restore button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingFileRewind {
    pub target_turn: Option<u64>,
    pub session_id: String,
    pub workspace: PathBuf,
    pub target_label: String,
    pub paths: Vec<RewindPath>,
    /// Files changed since the checkpoint; restoring them loses that work (a backup is kept).
    pub changed: Vec<String>,
    /// Files the undone turns changed whose earlier content was never captured: left as they are.
    pub kept: Vec<String>,
    /// Takes changes back (to before a turn or a message), rather than returning to the end of
    /// one.
    pub undo: bool,
    pub(crate) requested: std::time::Instant,
    /// Turns after this id count as later than the restore point.
    base_turn: u64,
}

/// What a restore would write, and what it has to leave alone.
struct RestorePlan {
    paths: Vec<RewindPath>,
    kept: Vec<String>,
}

impl RestorePlan {
    fn nothing_to_restore(&self, otherwise: &'static str) -> String {
        crate::restore_guard::kept_warning(&self.kept)
            .unwrap_or_else(|| lumen_i18n::tr(otherwise).to_string())
    }
}

pub(crate) struct CheckpointState {
    data_dir: PathBuf,
    turns: Vec<CheckpointTurn>,
    next_id: u64,
    /// The changes of each running turn, by session id.
    pending: BTreeMap<String, PendingTurn>,
    rewind: Option<PendingFileRewind>,
    /// Bytes in the object directory once measured; kept current by `store_blob` and `prune` so a
    /// turn commit does not rescan every object (that made N commits cost N^2 file stats).
    object_bytes: std::cell::Cell<Option<u64>>,
    /// The index on disk could not be read, so its blobs must not be collected.
    keep_objects: bool,
    /// The last save failed: the turns in memory are newer than the index on disk.
    unsaved: bool,
}

impl CheckpointState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let mut state = Self {
            data_dir: data_dir.to_path_buf(),
            turns: Vec::new(),
            next_id: 1,
            pending: BTreeMap::new(),
            rewind: None,
            object_bytes: std::cell::Cell::new(None),
            keep_objects: false,
            unsaved: false,
        };
        state.load();
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_provider::HarnessMode;

    fn setup(
        tag: &str,
    ) -> (
        State,
        lumen_common::testutil::TestDir,
        lumen_common::testutil::TestDir,
    ) {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-ckpt-data", tag);
        let workspace =
            lumen_common::testutil::TestDir::with_prefix("lumen-ckpt-ws", tag).canonical();
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.ws.cwd = workspace.to_path_buf();
        (state, data, workspace)
    }

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            path: path.to_owned(),
            before: before.map(|text| text.as_bytes().to_vec()).into(),
            after: after.map(|text| text.as_bytes().to_vec()).into(),
            added: 1,
            removed: 1,
            executable: false,
        }
    }

    #[test]
    fn undo_takes_back_a_turn_and_leaves_files_it_never_touched() {
        let (mut state, _data, ws) = setup("undo-turn");
        let text = |name: &str| fs::read_to_string(ws.join(name)).unwrap_or_default();
        state.new_session();
        let session_id = state.active_session_id();
        let turn = |state: &mut State, row: usize, changes: Vec<FileChange>| {
            state.checkpoint_begin_turn(&session_id, row, &ws);
            for change in changes {
                state.checkpoint_record_change(&session_id, change);
            }
            state.checkpoint_commit_turn(&session_id).expect("turn").id
        };
        let first = turn(&mut state, 1, vec![change("a.txt", Some("a0"), Some("a1"))]);
        let second = turn(
            &mut state,
            3,
            vec![
                change("b.txt", Some("b0"), Some("b1")),
                change("new.txt", None, Some("n")),
            ],
        );
        for (name, contents) in [("a.txt", "by hand"), ("b.txt", "b1"), ("new.txt", "n")] {
            let _ = fs::write(ws.join(name), contents);
        }
        assert!(state.turn_has_later_changes(first));
        assert!(!state.turn_has_later_changes(second));

        // The latest turn: its own files only, previewed before anything is written.
        assert!(state.request_undo_turn_files(second));
        let preview: Vec<(&str, FileAction)> = state
            .pending_file_rewind()
            .map(|rewind| {
                assert!(rewind.undo);
                rewind
                    .paths
                    .iter()
                    .map(|path| (path.path.as_str(), path.action))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            preview,
            [
                ("b.txt", FileAction::Modified),
                ("new.txt", FileAction::Deleted)
            ]
        );
        assert_eq!(text("b.txt"), "b1", "nothing is written before the confirm");
        assert!(state.confirm_file_rewind());
        assert_eq!(text("b.txt"), "b0");
        assert!(!ws.join("new.txt").exists());
        assert_eq!(
            text("a.txt"),
            "by hand",
            "an earlier turn's file is left alone"
        );

        // Again there is nothing left to take back.
        assert!(!state.request_undo_turn_files(second));

        // An earlier turn takes the later ones with it and names what changed by hand.
        assert!(state.request_undo_turn_files(first));
        assert!(
            state
                .pending_file_rewind()
                .is_some_and(|rewind| rewind.changed == ["a.txt"])
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(text("a.txt"), "a0");
    }

    #[test]
    fn checkpoints_store_and_restore_created_modified_and_deleted_files() {
        let (mut state, _data, ws) = setup("restore");
        let _ = fs::write(ws.join("mod.txt"), "v1\n");
        let _ = fs::write(ws.join("del.txt"), "old\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 2, &ws);
        state.checkpoint_record_change(&session_id, change("mod.txt", Some("v1\n"), Some("v2\n")));
        state.checkpoint_record_change(&session_id, change("new.txt", None, Some("fresh\n")));
        state.checkpoint_record_change(&session_id, change("del.txt", Some("old\n"), None));
        let turn1 = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn 1 checkpoint");
        assert_eq!(turn1.files.len(), 3);
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v1\n"
        );

        // Simulate the tool output on disk as well, then a second turn.
        let _ = fs::write(ws.join("mod.txt"), "v2\n");
        let _ = fs::write(ws.join("new.txt"), "fresh\n");
        let _ = fs::write(ws.join("later.txt"), "later\n");
        let _ = fs::remove_file(ws.join("del.txt"));
        state.checkpoint_begin_turn(&session_id, 4, &ws);
        state.checkpoint_record_change(&session_id, change("mod.txt", Some("v2\n"), Some("v3\n")));
        state.checkpoint_record_change(&session_id, change("later.txt", None, Some("later\n")));
        let _ = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn 2 checkpoint");
        let _ = fs::write(ws.join("mod.txt"), "v3\n");

        // Back to the end of turn 1: the second checkpoint from the last.
        state.slash_rewind_files("2");
        assert_eq!(
            state.pending_file_rewind().and_then(|r| r.target_turn),
            Some(turn1.id)
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v2\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("new.txt")).unwrap_or_default(),
            "fresh\n"
        );
        assert!(!ws.join("del.txt").exists());
        assert!(!ws.join("later.txt").exists());

        // Restoring before the first turn brings back the deleted file and removes created ones.
        assert_eq!(
            state
                .chat
                .checkpoints
                .request_message_rewind(&session_id, 2),
            Ok(4)
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v1\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("del.txt")).unwrap_or_default(),
            "old\n"
        );
        assert!(!ws.join("new.txt").exists());
        assert!(!ws.join("later.txt").exists());
    }

    #[test]
    fn a_marked_file_has_a_turn_diff() {
        use lumen_common::text_encoding::{Encoding, encode};
        let (mut state, _data, ws) = setup("marked");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 1, &ws);
        let files = [
            ("le.txt", Encoding::Utf16Le),
            ("be.txt", Encoding::Utf16Be),
            ("bom.txt", Encoding::Utf8Bom),
        ];
        for (name, encoding) in files {
            let mut edit = change(name, None, None);
            edit.before = Some(encode("one\n", encoding)).into();
            edit.after = Some(encode("two\n", encoding)).into();
            state.checkpoint_record_change(&session_id, edit);
        }
        let turn = state.checkpoint_commit_turn(&session_id).expect("turn");
        for (name, _) in files {
            assert_eq!(
                state.turn_file_texts(turn.id, name),
                Some(("one\n".to_owned(), "two\n".to_owned())),
                "{name}"
            );
            let diff = state.turn_file_diff(turn.id, name).expect("diff");
            assert_eq!((diff.added, diff.removed), (1, 1), "{name}");
        }
    }

    #[test]
    fn restore_refuses_paths_outside_workspace_and_symlinks() {
        let (mut state, _data, ws) = setup("safe");
        let outside =
            lumen_common::testutil::TestDir::with_prefix("lumen-ckpt-out", "safe").canonical();
        let _ = fs::write(outside.join("secret.txt"), "secret\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 1, &ws);
        state.checkpoint_record_change(
            &session_id,
            change("escape.txt", Some("../secret.txt"), Some("../secret.txt")),
        );
        state.checkpoint_record_change(&session_id, change(".git/config", Some("x"), Some("y")));
        assert!(
            state.checkpoint_commit_turn(&session_id).is_none(),
            "unsafe paths are never recorded"
        );
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(outside.join("secret.txt"), ws.join("link.txt"));
            state.checkpoint_begin_turn(&session_id, 2, &ws);
            state.checkpoint_record_change(
                &session_id,
                change("link.txt", Some("old"), Some("new")),
            );
            let turn2 = state
                .checkpoint_commit_turn(&session_id)
                .expect("link entry");
            state.slash_rewind_files("1");
            assert_eq!(
                state.pending_file_rewind().and_then(|r| r.target_turn),
                Some(turn2.id)
            );
            assert!(!state.confirm_file_rewind());
            assert_eq!(
                fs::read_to_string(outside.join("secret.txt")).unwrap_or_default(),
                "secret\n"
            );
        }
    }

    #[test]
    fn scripted_turn_events_commit_checkpoint_and_slash_rewind_restores() {
        use lumen_provider::ChatEvent;
        use std::sync::mpsc;
        let (mut state, _data, ws) = setup("turn-events");
        let _ = fs::write(ws.join("edit.txt"), "before\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let session_index = state.active_index();
        let user_index = state
            .active_session()
            .map(|s| s.messages.len())
            .unwrap_or(0);
        if let Some(session) = state.chats.sessions.get_mut(session_index) {
            session.messages.push(crate::model::Msg::user("edit"));
            session.messages.push(crate::model::Msg::assistant(""));
        }
        let msg_index = user_index + 1;
        let (tx, rx) = mpsc::channel();
        state.script_turn((session_index, msg_index), rx);
        let _ = tx.send(ChatEvent::FileChange(change(
            "edit.txt",
            Some("before\n"),
            Some("after\n"),
        )));
        let _ = tx.send(ChatEvent::Done {
            text: "done".into(),
        });
        state.tick();
        let turn = state
            .turn_checkpoint(&session_id, msg_index)
            .cloned()
            .expect("turn checkpoint committed");
        assert_eq!(turn.files.len(), 1);
        assert_eq!(turn.files[0].path, "edit.txt");
        // `/rewind files` restores the workspace to the chosen turn's end state.
        let _ = fs::write(ws.join("edit.txt"), "drift\n");
        state.handle_command("/rewind files");
        assert!(state.status.contains("Restore"), "{}", state.status);
        state.handle_command("/rewind confirm");
        assert_eq!(
            fs::read_to_string(ws.join("edit.txt")).unwrap_or_default(),
            "after\n"
        );
        // Transcript rewind prepares a restore to the state before the removed turn.
        state.handle_command("/rewind 1");
        assert!(state.pending_file_rewind().is_some());
        state.handle_command("/rewind confirm");
        assert_eq!(
            fs::read_to_string(ws.join("edit.txt")).unwrap_or_default(),
            "before\n"
        );
    }

    #[test]
    fn store_prunes_old_turns_and_is_reloaded() {
        let (mut state, data, ws) = setup("reload");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        for index in 0..(MAX_TURNS + 5) {
            state.checkpoint_begin_turn(&session_id, index, &ws);
            let before = format!("before {index}\n");
            let after = format!("after {index}\n");
            state.checkpoint_record_change(
                &session_id,
                change(&format!("f{index}.txt"), Some(&before), Some(&after)),
            );
            let _ = state.checkpoint_commit_turn(&session_id);
        }
        assert!(state.checkpoint_turns().len() <= MAX_TURNS);
        let index = fs::read_to_string(data.join(DIR_NAME).join(INDEX_FILE)).unwrap_or_default();
        assert!(!index.is_empty());
        let reloaded = State::new_with_data_dir(data.to_path_buf());
        assert!(
            !reloaded.checkpoint_turns().is_empty()
                || reloaded.chat.checkpoints.turns.len() <= MAX_TURNS
        );
        assert!(reloaded.chat.checkpoints.turns.len() <= MAX_TURNS);
        // Unreferenced blobs were removed by pruning.
        let objects = data.join(DIR_NAME).join(OBJECTS_DIR);
        let referenced = reloaded.chat.checkpoints.referenced_hashes();
        if let Ok(entries) = fs::read_dir(&objects) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    assert!(referenced.contains(name), "orphan object {name}");
                }
            }
        }
        let _ = HarnessMode::Build;
    }

    #[test]
    fn review_opens_the_turns_diff_with_counts_from_its_first_and_last_content() {
        let (mut state, _data, ws) = setup("review");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 2, &ws);
        // Two edits of one file: the card counts the net change, as git does.
        state.checkpoint_record_change(
            &session_id,
            change("a.txt", Some("one\ntwo\n"), Some("one\nTWO\n")),
        );
        state.checkpoint_record_change(
            &session_id,
            change("a.txt", Some("one\nTWO\n"), Some("one\n2\nthree\n")),
        );
        let turn = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn checkpoint");
        assert_eq!((turn.files[0].added, turn.files[0].removed), (2, 1));

        assert!(state.review_turn_changes(turn.id));
        let diff = state.scm.diff.as_ref().expect("a diff is open");
        assert_eq!(diff.path, "a.txt");
        assert!(matches!(diff.source, crate::DiffSource::Turn(_)));
    }

    #[test]
    fn a_second_window_keeps_the_first_windows_turns_and_blobs() {
        let (mut first, data, ws) = setup("two-windows");
        let mut second = State::new_with_data_dir(data.to_path_buf());
        second.ws.cwd = ws.to_path_buf();
        second.checkpoint_begin_turn("b", 1, &ws);
        second.checkpoint_record_change("b", change("b.txt", Some("old-b\n"), Some("new-b\n")));
        let other = second.checkpoint_commit_turn("b").expect("second window");
        first.checkpoint_begin_turn("a", 1, &ws);
        first.checkpoint_record_change("a", change("a.txt", None, Some("new-a\n")));
        let mine = first.checkpoint_commit_turn("a").expect("first window");
        assert_ne!(mine.id, other.id);

        let reloaded = CheckpointState::new(&data);
        assert_eq!(reloaded.turns.len(), 2);
        let before = other.files[0].before.clone().expect("hash");
        assert_eq!(reloaded.read_blob(&before).expect("blob"), b"old-b\n");
    }

    #[test]
    fn an_index_past_the_size_limit_is_trimmed_and_still_loads() {
        let (mut state, data, ws) = setup("big-index");
        let folder = "d".repeat(100);
        let file = |turn: usize, index: usize| TurnChange {
            path: format!("{folder}/{index}"),
            action: FileAction::Added,
            before: None,
            after: Some("0".repeat(64)),
            before_stored: true,
            after_stored: false,
            added: u32::try_from(turn).unwrap_or(0),
            removed: 0,
            executable: false,
        };
        // Sixty-nine turns written at once: committing each would rewrite the whole index.
        state.chat.checkpoints.turns = (0..69)
            .map(|turn| CheckpointTurn {
                id: turn as u64 + 1,
                session_id: "a".to_owned(),
                message_index: turn,
                workspace: ws.to_string_lossy().into_owned(),
                created: 0,
                files: (0..MAX_FILES_PER_TURN)
                    .map(|index| file(turn, index))
                    .collect(),
                truncated: false,
            })
            .collect();
        state.chat.checkpoints.next_id = 70;
        state.chat.checkpoints.save_index();
        let index = state.chat.checkpoints.index_path();
        let size = || fs::metadata(&index).expect("index").len();
        assert!(
            size() > MAX_INDEX_BYTES,
            "the index must start past the limit"
        );
        state.checkpoint_begin_turn("a", 69, &ws);
        state.checkpoint_record_change("a", change("last", None, Some("x")));
        state.checkpoint_commit_turn("a");
        assert!(size() <= MAX_INDEX_BYTES, "{}", size());
        let reloaded = CheckpointState::new(&data);
        assert!(reloaded.turns.len() < 70, "the oldest turns were dropped");
        assert_eq!(reloaded.turns.len(), state.chat.checkpoints.turns.len());
        assert_eq!(
            reloaded.turns.last().map(|turn| turn.message_index),
            Some(69)
        );
    }

    #[test]
    fn a_file_whose_earlier_content_was_never_seen_is_left_alone_not_deleted() {
        let (mut state, _data, ws) = setup("unseen");
        fs::write(ws.join("data.bin"), "truncated").expect("data");
        fs::write(ws.join("small.txt"), "new").expect("small");
        state.checkpoint_begin_turn("a", 0, &ws);
        state.checkpoint_record_change("a", change("small.txt", Some("old"), Some("new")));
        let mut unseen = change("data.bin", None, Some("truncated"));
        unseen.before = FileContent::Unknown;
        state.checkpoint_record_change("a", unseen);
        let turn = state.checkpoint_commit_turn("a").expect("turn");
        let data_row = turn.files.iter().find(|file| file.path == "data.bin");
        assert_eq!(data_row.map(|file| file.action), Some(FileAction::Modified));
        assert_eq!(state.chat.checkpoints.request_message_rewind("a", 0), Ok(1));
        let pending = state.chat.checkpoints.pending_rewind().expect("pending");
        assert_eq!(pending.kept, ["data.bin"]);
        let warning = crate::restore_guard::restore_warning(pending).unwrap_or_default();
        assert!(warning.contains("data.bin"), "{warning}");
        state.chat.checkpoints.confirm_rewind().expect("restore");
        assert_eq!(
            fs::read_to_string(ws.join("small.txt")).ok().as_deref(),
            Some("old")
        );
        assert_eq!(
            fs::read_to_string(ws.join("data.bin")).ok().as_deref(),
            Some("truncated")
        );
    }

    #[test]
    fn a_commit_that_cannot_take_the_index_lock_never_writes_over_another_window() {
        let (mut state, data, ws) = setup("locked-index");
        state.checkpoint_begin_turn("a", 0, &ws);
        state.checkpoint_record_change("a", change("one", None, Some("1")));
        let held = lumen_core::fsutil::FileLock::acquire(
            &state.chat.checkpoints.dir().join(INDEX_LOCK),
            std::time::Duration::from_secs(1),
        )
        .expect("lock");
        state.checkpoint_commit_turn("a").expect("kept in memory");
        assert!(CheckpointState::new(&data).turns.is_empty());
        drop(held);
        // Another window writes meanwhile; the deferred turn joins it instead of replacing it.
        let mut other = State::new_with_data_dir(data.to_path_buf());
        other.ws.cwd = ws.to_path_buf();
        other.checkpoint_begin_turn("b", 0, &ws);
        other.checkpoint_record_change("b", change("two", None, Some("2")));
        other.checkpoint_commit_turn("b").expect("other window");
        state.checkpoint_begin_turn("a", 1, &ws);
        state.checkpoint_record_change("a", change("three", None, Some("3")));
        state.checkpoint_commit_turn("a").expect("locked commit");
        let reloaded = CheckpointState::new(&data);
        let mut paths: Vec<&str> = reloaded
            .turns
            .iter()
            .flat_map(|turn| turn.files.iter().map(|file| file.path.as_str()))
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, ["one", "three", "two"]);
    }
}

#[cfg(test)]
#[cfg(unix)]
mod mode_tests {
    use super::*;

    #[test]
    fn restoring_a_deleted_program_makes_it_runnable_again() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-restore", "mode");
        let root = lumen_common::paths::canonicalize(&dir).expect("canonical");
        let ws = root.join("w");
        fs::create_dir_all(&ws).expect("workspace");
        let mut state = CheckpointState::new(&root.join("data"));
        state.begin_turn("s", 0, &ws);
        state.record_change(
            "s",
            FileChange {
                path: "run.sh".into(),
                before: Some(b"#!/bin/sh\n".to_vec()).into(),
                after: None.into(),
                added: 0,
                removed: 1,
                executable: true,
            },
        );
        state.commit_turn("s");
        state.request_message_rewind("s", 0).expect("plan");
        state.confirm_rewind().expect("restore");
        assert!(lumen_core::fsutil::is_executable(&ws.join("run.sh")));
    }
}
