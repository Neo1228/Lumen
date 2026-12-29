//! Diff-based editing: unified diffs and search/replace blocks, fuzzy context matching,
//! atomic multi-file apply, and structured previews for approval cards.

mod apply;
mod edits_array;
mod plan;
mod preview;
mod search_replace;
mod unified;
pub use apply::line_counts;
pub(super) use apply::{apply_edit, apply_patch, plan_edit, tally_change};
use apply::{apply_search_blocks, apply_unified_hunks, keeping_eol};
use edits_array::parse_apply_patch_args;
use plan::plan_patch;
pub(crate) use plan::{apply_diff_text, apply_selected_hunks};
pub(super) use plan::{apply_preview_selection, patch_preview, planned_paths};
pub(super) use preview::build_preview_file;
#[cfg(test)]
pub(crate) use preview::multi_file_preview;
pub use preview::text_diff_preview;
pub(crate) use preview::{Side, sides_preview, single_file_preview};
use preview::{apply_selected_preview, full_diff, join_lines, lcs_ops};
use search_replace::{decode_patch_text, pick_str};
use unified::{parse_hunk_header, parse_unified_patch, strip_cr, unified_error};

use std::collections::HashMap;

use std::fs;

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::error::ToolError;

use super::fs_tools::{ToolOutcome, content_hash, is_executable, write_atomic};

use super::paths::{protected_write_target, resolve_tool_path};

use super::unseen::Content;

use crate::types::{
    ApprovalPreview, ChangeKind, ChangeKindLine, FileChange, FullDiff, PreviewFile, PreviewHunk,
    PreviewLine, Unseen,
};

use lumen_common::text_encoding::{self, Encoding};

use std::borrow::Cow;

/// Largest file a patch may edit.
const MAX_PATCH_FILE_BYTES: usize = 1_000_000;

/// Lines of preview kept per file before the preview is marked truncated.
const PREVIEW_MAX_LINES: usize = 800;

/// Files shown in one approval preview.
const PREVIEW_MAX_FILES: usize = 32;

/// Cells of the LCS table before falling back to one replace-all hunk.
const LCS_CELL_LIMIT: usize = 1_200_000;

/// Lines of context in generated preview hunks.
const PREVIEW_CONTEXT: usize = 3;

#[derive(Clone, Debug)]
struct UnifiedHunk {
    old_start: u32,
    header: String,
    lines: Vec<PreviewLine>,
}

#[derive(Clone, Debug)]
struct SearchBlock {
    old: String,
    new: String,
    replace_all: bool,
    /// Set for a `@@` hunk, which matches whole lines in file order.
    hunk: Option<HunkPlace>,
}

/// Where a `@@` hunk says it goes.
#[derive(Clone, Debug, Default)]
struct HunkPlace {
    /// Lines that come before the hunk, outermost first (the text after `@@`).
    anchors: Vec<String>,
    /// The hunk ends the file (`*** End of File`).
    at_end: bool,
}

#[derive(Clone, Debug)]
enum OpKind {
    Unified {
        hunks: Vec<UnifiedHunk>,
        create: bool,
        delete: bool,
    },
    Blocks {
        path: String,
        blocks: Vec<SearchBlock>,
    },
    Create {
        path: String,
        content: String,
    },
    Delete {
        path: String,
    },
}

#[derive(Clone, Debug)]
struct FileOp {
    path: String,
    old_path: Option<String>,
    kind: OpKind,
}

struct FileState {
    requested: String,
    resolved: PathBuf,
    rel: Option<String>,
    original: Option<String>,
    kind: ChangeKind,
    /// How the file is encoded on disk, kept by the write; UTF-8 for a new one.
    encoding: Encoding,
    /// The file as it is on disk.
    before_bytes: Option<Vec<u8>>,
}

struct PlannedFile {
    state: FileState,
    after: Option<String>,
}

pub(super) struct PatchPlan {
    root: PathBuf,
    files: Vec<PlannedFile>,
    preview: ApprovalPreview,
    /// Renames as (file on disk, where its content goes).
    moves: Vec<(PathBuf, PathBuf)>,
}

pub(super) struct PatchResult {
    pub outcome: ToolOutcome,
    pub changes: Vec<FileChange>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_root(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-patch", tag).canonical()
    }

    fn outcome_text(result: PatchResult) -> (String, &'static str, Vec<FileChange>) {
        let status = match &result.outcome {
            ToolOutcome::Done(_) => "done",
            ToolOutcome::Denied(_) => "denied",
            ToolOutcome::Error(_) => "error",
        };
        let text = match result.outcome {
            ToolOutcome::Done(t) | ToolOutcome::Denied(t) | ToolOutcome::Error(t) => t,
        };
        (text, status, result.changes)
    }

    #[test]
    fn unified_diff_creates_updates_and_deletes_atomically() {
        let root = find_root("unified");
        let _ = fs::write(root.join("a.txt"), "alpha\nbeta\ngamma\n");
        let _ = fs::write(root.join("gone.txt"), "bye\n");
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,4 @@\n alpha\n+inserted\n beta\n gamma\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+first\n+second\n--- a/gone.txt\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-bye\n";
        let result = apply_patch(&root, &serde_json::json!({"patch": patch}), false, None);
        let (text, status, changes) = outcome_text(result);
        assert_eq!(status, "done", "{text}");
        assert_eq!(changes.len(), 3);
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "alpha\ninserted\nbeta\ngamma\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).unwrap_or_default(),
            "first\nsecond\n"
        );
        assert!(!root.join("gone.txt").exists());
    }

    #[test]
    fn fuzzy_context_handles_whitespace_drift_and_bad_hunk_fails_atomically() {
        let root = find_root("fuzzy");
        let _ = fs::write(root.join("a.txt"), "  alpha  \n beta\n gamma\n");
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n alpha\n beta\n-gamma\n+delta\n";
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": patch}),
            false,
            None,
        ));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "  alpha  \n beta\ndelta\n"
        );

        let before = fs::read_to_string(root.join("a.txt")).unwrap_or_default();
        let bad = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n missing\n-delta\n+other\n";
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": bad}),
            false,
            None,
        ));
        assert_eq!(status, "error");
        assert!(text.contains("did not match"), "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            before
        );
    }

    #[test]
    fn search_replace_blocks_and_partial_hunk_approval() {
        let root = find_root("blocks");
        let _ = fs::write(
            root.join("b.txt"),
            "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\nthirteen\nfourteen\n",
        );
        let patch = "*** Update File: b.txt\n<<<<<<< SEARCH\none\n=======\nONE\n>>>>>>> REPLACE\n<<<<<<< SEARCH\nfourteen\n=======\nFOURTEEN\n>>>>>>> REPLACE\n";
        let preview =
            patch_preview(&root, &serde_json::json!({"patch": patch}), false).unwrap_or_default();
        assert_eq!(preview.files.len(), 1);
        assert_eq!(preview.files[0].hunks.len(), 2);
        let first = preview.files[0].hunks[0].id.clone();
        let (text, status, _) = outcome_text(apply_patch(
            &root,
            &serde_json::json!({"patch": patch}),
            false,
            Some(std::slice::from_ref(&first)),
        ));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("b.txt")).unwrap_or_default(),
            "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\nthirteen\nfourteen\n"
        );
    }

    #[test]
    fn edits_keep_crlf_and_per_line_endings() {
        let root = find_root("crlf");
        let _ = fs::write(root.join("a.txt"), "one\r\ntwo\r\nthree\r\n");
        let args = serde_json::json!({"path": "a.txt", "old_text": "two", "new_text": "2\n2b"});
        let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "one\r\n2\r\n2b\r\nthree\r\n"
        );
        let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n-one\n+1\n 2\n";
        let args = serde_json::json!({"patch": patch});
        let (text, status, _) = outcome_text(apply_patch(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
            "1\r\n2\r\n2b\r\nthree\r\n"
        );
        // A mixed file keeps the ending of every line the edit did not write.
        let _ = fs::write(root.join("m.txt"), "a\r\nb\nc\r\nd\r\n");
        let args = serde_json::json!({"path": "m.txt", "old_text": "d", "new_text": "D"});
        let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
        assert_eq!(status, "done", "{text}");
        assert_eq!(
            fs::read_to_string(root.join("m.txt")).unwrap_or_default(),
            "a\r\nb\nc\r\nD\r\n"
        );
    }

    #[test]
    fn edit_keeps_indentation_when_the_snippet_has_none() {
        let root = find_root("indent");
        let edit = |file: &str, old: &str, new: &str| {
            let _ = fs::write(root.join("a.py"), file);
            let args = serde_json::json!({"path": "a.py", "old_text": old, "new_text": new});
            let (text, status, _) = outcome_text(apply_edit(&root, &args, false, None));
            assert_eq!(status, "done", "{text}");
            fs::read_to_string(root.join("a.py")).unwrap_or_default()
        };
        let file = "def f():\n    return None\n";
        assert_eq!(
            edit(file, "return None", "return 1"),
            "def f():\n    return 1\n"
        );
        assert_eq!(edit(file, "None", "1"), "def f():\n    return 1\n");
        assert_eq!(
            edit(file, "return None", "if x:\n    return 1"),
            "def f():\n    if x:\n        return 1\n"
        );
        assert_eq!(
            edit(
                "def f():\n    a = 1\n    return a\n",
                "a = 1\nreturn a",
                "a = 2\nreturn a"
            ),
            "def f():\n    a = 2\n    return a\n"
        );
    }

    #[test]
    fn symlink_targets_are_refused() {
        #[cfg(unix)]
        let root = find_root("symlink");
        let outside = find_root("symlink-outside");
        let _ = fs::write(outside.join("real.txt"), "old\n");
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(outside.join("real.txt"), root.join("link.txt"));
        #[cfg(unix)]
        {
            let patch = "--- a/link.txt\n+++ b/link.txt\n@@ -1,1 +1,1 @@\n-old\n+new\n";
            let (text, status, _) = outcome_text(apply_patch(
                &root,
                &serde_json::json!({"patch": patch}),
                false,
                None,
            ));
            assert_eq!(status, "error");
            assert!(text.contains("symlink"), "{text}");
            assert_eq!(
                fs::read_to_string(outside.join("real.txt")).unwrap_or_default(),
                "old\n"
            );
        }
    }
}

#[cfg(test)]
mod cut_selection_tests {
    use super::*;
    use serde_json::json;

    /// A change over the preview's cap can still be approved hunk by hunk: the hunks past the
    /// cap are applied or skipped by the same ids the whole diff shows.
    #[test]
    fn a_cut_preview_keeps_the_whole_change_and_applies_a_hunk_selection() {
        // Tools resolve against the canonical workspace root (`/tmp` is a link on macOS).
        let dir =
            lumen_common::testutil::TestDir::with_prefix("lumen-patch-cut", "select").canonical();
        let before: String = (0..600).map(|n| format!("line {n}\n")).collect();
        fs::write(dir.join("big.txt"), &before).expect("write");
        let added: String = (0..900).map(|n| format!("added {n}\n")).collect();
        let args = json!({"edits": [
            {"path": "big.txt", "old_text": "line 5\n", "new_text": "five\n"},
            {"path": "big.txt", "old_text": "line 500\n", "new_text": added},
        ]});
        let preview = patch_preview(&dir, &args, false).expect("preview");
        assert!(preview.truncated);
        let whole = preview.complete().expect("the rest");
        let lines: usize = whole.files[0].hunks.iter().map(|h| h.lines.len()).sum();
        assert!(lines > PREVIEW_MAX_LINES, "{lines}");
        let second = whole.files[0].hunks[1].id.clone();

        let done = apply_patch(&dir, &args, false, Some(&[second]));
        assert!(matches!(done.outcome, ToolOutcome::Done(_)));
        let after = fs::read_to_string(dir.join("big.txt")).expect("read");
        assert!(after.contains("line 5\n") && after.contains("added 899\n"));
    }
}
