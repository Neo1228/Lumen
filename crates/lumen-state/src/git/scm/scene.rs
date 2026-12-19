//! Deterministic Source Control scenes for the headless renderer: a repository, a diff and its
//! notes made of fixed data, so a capture never depends on the state of the checkout it runs in.

use super::{
    BranchCompare, InspectorTab, ScmArea, ScmEntry, ScmKind, ScmLoad, ScmMenu, ScmSnapshot,
};
use crate::State;
use crate::git::diff::{DiffLayout, DiffLoad, DiffSource, DiffView, DraftAnchor, parse_diff};
use crate::git::notes::{NoteSide, ReviewNote};

const DIFF: &str = "diff --git a/crates/provider/src/retry.rs b/crates/provider/src/retry.rs
index 3f2a1c4..9b7d0e2 100644
--- a/crates/provider/src/retry.rs
+++ b/crates/provider/src/retry.rs
@@ -12,14 +12,18 @@ use std::time::Duration;
 /// How long a request waits before the next attempt.
 pub struct Backoff {
     base: Duration,
-    cap: Duration,
-    attempt: u32,
+    cap: Duration,
+    attempt: u32,
+    jitter: bool,
 }
 
 impl Backoff {
-    pub fn new(base: Duration) -> Self {
-        Self { base, cap: base * 32, attempt: 0 }
+    pub fn new(base: Duration, jitter: bool) -> Self {
+        Self { base, cap: base * 32, attempt: 0, jitter }
     }
 
     pub fn next(&mut self) -> Duration {
         let step = self.base * 2u32.saturating_pow(self.attempt);
+        let step = if self.jitter { step / 2 + step / 4 } else { step };
         self.attempt += 1;
         step.min(self.cap)
     }
@@ -41,7 +45,7 @@ impl Backoff {
 
 #[cfg(test)]
 mod tests {
-    use super::*;
+    use super::{Backoff, Duration};
 
     #[test]
     fn doubles_until_the_cap() {
-        let mut b = Backoff::new(Duration::from_millis(100));
+        let mut b = Backoff::new(Duration::from_millis(100), false);
";

fn entry(path: &str, area: ScmArea, kind: ScmKind, counts: Option<(u32, u32)>) -> ScmEntry {
    ScmEntry {
        path: path.to_owned(),
        old_path: None,
        area,
        kind,
        counts,
        conflict: None,
    }
}

impl State {
    /// A feature branch with changes in every section, never read from disk.
    fn scene_scm_base(&mut self) {
        let mut conflict = entry("Cargo.lock", ScmArea::Conflicts, ScmKind::Conflict, None);
        conflict.conflict = Some("Both modified");
        let entries = vec![
            conflict,
            entry(
                "crates/provider/src/retry.rs",
                ScmArea::Staged,
                ScmKind::Modified,
                Some((11, 5)),
            ),
            entry(
                "crates/provider/src/lib.rs",
                ScmArea::Staged,
                ScmKind::Modified,
                Some((2, 0)),
            ),
            entry(
                "docs/retry.md",
                ScmArea::Staged,
                ScmKind::Added,
                Some((24, 0)),
            ),
            entry(
                "crates/provider/src/retry.rs",
                ScmArea::Changes,
                ScmKind::Modified,
                Some((3, 1)),
            ),
            entry(
                "apps/lumen/src/view/status.rs",
                ScmArea::Changes,
                ScmKind::Modified,
                Some((8, 8)),
            ),
            entry(
                "scripts/old-gate.sh",
                ScmArea::Changes,
                ScmKind::Deleted,
                Some((0, 41)),
            ),
            entry(
                "notes/scratch.txt",
                ScmArea::Untracked,
                ScmKind::Untracked,
                None,
            ),
            entry(
                "crates/provider/tests/retry_jitter.rs",
                ScmArea::Untracked,
                ScmKind::Untracked,
                None,
            ),
        ];
        let branch_entries = vec![
            entry(
                "crates/provider/src/backoff.rs",
                ScmArea::Branch,
                ScmKind::Added,
                Some((88, 0)),
            ),
            entry(
                "crates/provider/src/openai.rs",
                ScmArea::Branch,
                ScmKind::Modified,
                Some((14, 6)),
            ),
        ];
        self.scm.pinned = true;
        self.scm.cwd = self.cwd.clone();
        self.scm.load = ScmLoad::Ready;
        self.scm.snapshot = Some(ScmSnapshot {
            root: self.cwd.clone(),
            branch: Some("feature/retry-backoff".to_owned()),
            head: "9b7d0e2".to_owned(),
            detached: false,
            upstream: Some("origin/feature/retry-backoff".to_owned()),
            ahead: 2,
            behind: 1,
            has_commits: true,
            remote: Some("origin".to_owned()),
            operation: None,
            entries,
            truncated: false,
        });
        self.scm.compare = Some(BranchCompare {
            base: "origin/main".to_owned(),
            ahead: 3,
            behind: 0,
            entries: branch_entries,
            error: None,
        });
        self.scm.base_default = Some("origin/main".to_owned());
        self.scm.refs = [
            "origin/main",
            "main",
            "feature/retry-backoff",
            "origin/release-0.4",
        ]
        .map(str::to_owned)
        .to_vec();
        self.scene_scm_seed_notes();
        self.inspector_open = true;
        self.scm.tab = InspectorTab::SourceControl;
    }

    fn scene_scm_seed_notes(&mut self) {
        self.scm.notes.install(
            &self.cwd.clone(),
            vec![
                ReviewNote {
                    id: 1,
                    path: "crates/provider/src/retry.rs".to_owned(),
                    line: 26,
                    side: NoteSide::New,
                    body: "Jitter should use a seeded rng so tests stay deterministic.".to_owned(),
                    created: 0,
                    sent: false,
                },
                ReviewNote {
                    id: 2,
                    path: "apps/lumen/src/view/status.rs".to_owned(),
                    line: 7,
                    side: NoteSide::New,
                    body: "Why does this chip need its own key?".to_owned(),
                    created: 0,
                    sent: true,
                },
            ],
        );
    }

    pub(crate) fn scene_scm_panel(&mut self) {
        self.scene_scm_base();
        self.scm.message.set_text("Add jitter to the retry backoff");
    }

    pub(crate) fn scene_scm_menu(&mut self) {
        self.scene_scm_base();
        self.scm.message.set_text("Add jitter to the retry backoff");
        self.scm.menu = Some(ScmMenu::Commit);
    }

    pub(crate) fn scene_scm_base_picker(&mut self) {
        self.scene_scm_base();
        self.scm.menu = Some(ScmMenu::BaseRef);
    }

    pub(crate) fn scene_scm_confirm(&mut self) {
        self.scene_scm_base();
        self.scm.confirm = Some(super::ScmConfirm::Discard {
            area: ScmArea::Changes,
            paths: vec![
                "crates/provider/src/retry.rs".to_owned(),
                "apps/lumen/src/view/status.rs".to_owned(),
                "scripts/old-gate.sh".to_owned(),
            ],
        });
    }

    /// The open diff of `retry.rs` in `layout`, with two notes and (when `draft`) a card being typed.
    pub(crate) fn scene_scm_diff(
        &mut self,
        layout: DiffLayout,
        wide: bool,
        draft: bool,
        source: DiffSource,
    ) {
        self.scene_scm_base();
        self.inspector_wide = wide;
        let parsed = parse_diff(DIFF.to_owned());
        let mut view = DiffView::new("crates/provider/src/retry.rs", None, source, layout);
        view.header = parsed.header;
        view.raw = parsed.raw;
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.load = DiffLoad::Ready;
        view.selected = Some(8);
        if draft {
            let at = view
                .lines
                .iter()
                .position(|l| l.text.contains("self.attempt += 1"))
                .unwrap_or(0);
            view.draft = Some(DraftAnchor {
                edit: None,
                line: at,
                side: NoteSide::New,
                number: view.lines[at].new.unwrap_or(1),
            });
            self.scm
                .note
                .set_text("Round to a whole number of ms before returning.");
            self.fields.kb_focus = Some("scm.field.note".to_owned());
        }
        self.scm.diff = Some(view);
        // Line 26 of the new file is `let step = if jitter ...` in this diff.
        self.diff_rebuild();
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.go_to_change(true);
        }
    }
}

impl State {
    /// The tab on the real repository of the working directory (never pinned): the panel as a
    /// user sees it, for captures taken in a scratch repository.
    pub(crate) fn scene_scm_live(&mut self, open_first: bool) {
        self.set_inspector_tab(InspectorTab::SourceControl);
        self.settle_background_jobs(std::time::Duration::from_secs(10));
        for _ in 0..400 {
            self.tick();
            if self.scm.refresh.is_none() && self.scm.load != ScmLoad::Loading {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if open_first {
            let first = self.scm_rows().into_iter().find_map(|row| match row {
                super::ScmRow::Entry { entry, .. } => Some(entry.clone()),
                _ => None,
            });
            if let Some(entry) = first {
                self.scm_open_entry(&entry);
                for _ in 0..400 {
                    self.tick();
                    if self
                        .scm
                        .diff
                        .as_ref()
                        .is_some_and(|d| d.load != DiffLoad::Loading)
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
    }
}

/// Source Control panel with the file list as a directory tree.
impl State {
    pub(crate) fn scene_scm_tree(&mut self) {
        self.scene_scm_base();
        self.scm.tree_mode = true;
    }

    /// Inline diff of a file with a long added line, wrapped to the pane width.
    pub(crate) fn scene_scm_wrap(&mut self) {
        const LONG: &str = "diff --git a/crates/provider/src/retry.rs b/crates/provider/src/retry.rs\n--- a/crates/provider/src/retry.rs\n+++ b/crates/provider/src/retry.rs\n@@ -1,5 +1,5 @@\n fn backoff(attempt: u32) -> Duration {\n-    let base = Duration::from_millis(100);\n+    let base = Duration::from_millis(100) + Duration::from_millis(attempt as u64 * 25) + Duration::from_secs(0) + Duration::from_millis(0) + Duration::from_millis(attempt as u64 * 5);\n     let cap = base * 16;\n     let step = base.saturating_mul(attempt);\n     step.min(cap)\n";
        self.scene_scm_base();
        self.inspector_wide = false;
        let parsed = parse_diff(LONG.to_owned());
        let mut view = DiffView::new(
            "crates/provider/src/retry.rs",
            None,
            DiffSource::Unstaged,
            DiffLayout::Inline,
        );
        view.header = parsed.header;
        view.raw = parsed.raw;
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.load = DiffLoad::Ready;
        view.wrap = true;
        self.scm.diff = Some(view);
        self.diff_rebuild();
    }

    /// Full-file diff of a changed line inside a long unchanged region (folded).
    pub(crate) fn scene_scm_full(&mut self) {
        self.scene_scm_base();
        self.inspector_wide = false;
        let mut raw = String::from(
            "diff --git a/crates/provider/src/retry.rs b/crates/provider/src/retry.rs\n--- a/crates/provider/src/retry.rs\n+++ b/crates/provider/src/retry.rs\n@@ -1,28 +1,29 @@\n",
        );
        for line in 1..=28 {
            if line == 14 {
                raw.push_str("-    let base = Duration::from_millis(100);\n+    let base = Duration::from_millis(100) + jitter;\n");
            } else {
                raw.push_str(&format!("     let step_{line} = attempt + {line};\n"));
            }
        }
        let parsed = parse_diff(raw);
        let mut view = DiffView::new(
            "crates/provider/src/retry.rs",
            None,
            DiffSource::Unstaged,
            DiffLayout::Inline,
        );
        view.header = parsed.header;
        view.raw = parsed.raw;
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.load = DiffLoad::Ready;
        view.full_file = true;
        self.scm.diff = Some(view);
        self.diff_rebuild();
    }

    /// Markers-aware conflict view of a file with ours, base and theirs.
    pub(crate) fn scene_scm_conflict(&mut self) {
        const CONFLICTED: &str = "top line before the conflict\n<<<<<<< HEAD\nlet cap = Duration::from_secs(30);\nlet retries = 3;\n||||||| merged common ancestors\nlet cap = Duration::from_secs(60);\nlet retries = 2;\n=======\nlet cap = Duration::from_secs(45);\nlet retries = 5;\nlet jitter = true;\n>>>>>>> feature/retry-backoff\ntail line after the conflict\n";
        self.scene_scm_base();
        self.scm.diff = None;
        let mut view = crate::git::conflict::ConflictView::new("crates/provider/src/retry.rs");
        view.install(crate::git::conflict::parse_conflict_markers(CONFLICTED));
        view.load = crate::ConflictLoad::Ready;
        self.scm.conflict = Some(view);
    }
}
