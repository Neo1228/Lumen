//! Deterministic Source Control scenes for the headless renderer: a repository, a diff and its
//! notes made of fixed data, so a capture never depends on the state of the checkout it runs in.

use super::{InspectorTab, ScmLoad, ScmMenu};
use crate::State;
use lumen_common::secrets::scan::scan_text;
use lumen_git::diff::{DiffLayout, DiffLoad, DiffSource, DiffView, DraftAnchor, parse_diff};
use lumen_git::notes::{NoteSide, ReviewNote};
use lumen_git::scm::{BranchCompare, ScmArea, ScmEntry, ScmKind, ScmSnapshot};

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
        self.scm.cwd = self.ws.cwd.clone();
        self.scm.load = ScmLoad::Ready;
        self.scm.snapshot = Some(ScmSnapshot {
            root: self.ws.cwd.clone(),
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
            submodules: Default::default(),
            unfiltered: Default::default(),
            held_by_filter: Default::default(),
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
        self.reveal_inspector();
        self.scm.tab = InspectorTab::SourceControl;
    }

    fn scene_scm_seed_notes(&mut self) {
        self.scm.notes.install(
            &self.ws.cwd.clone(),
            vec![
                ReviewNote {
                    id: 1,
                    path: "crates/provider/src/retry.rs".to_owned(),
                    line: 26,
                    side: NoteSide::New,
                    body: "Jitter should use a seeded rng so tests stay deterministic.".to_owned(),
                    created: 0,
                    sent: false,
                    end: 0,
                    quote: String::new(),
                    resolved: false,
                },
                ReviewNote {
                    id: 2,
                    path: "apps/lumen/src/view/status.rs".to_owned(),
                    line: 7,
                    side: NoteSide::New,
                    body: "Why does this chip need its own key?".to_owned(),
                    created: 0,
                    sent: true,
                    end: 0,
                    quote: String::new(),
                    resolved: false,
                },
            ],
        );
    }

    pub(crate) fn scene_scm_panel(&mut self) {
        self.scene_scm_base();
        self.scm.message.set_text("Add jitter to the retry backoff");
    }

    /// The Last turn scope: the files the latest turn changed, one marked viewed.
    pub(crate) fn scene_scm_turn(&mut self) {
        self.scene_scm_base();
        let session = self.active_session().map(|session| session.id.clone());
        let Some(session) = session else {
            return;
        };
        let cwd = self.ws.cwd.clone();
        self.chat.checkpoints.begin_turn(&session, 0, &cwd);
        for (path, before, after) in [
            (
                "crates/provider/src/backoff.rs",
                None,
                "pub const CAP_MS: u64 = 30_000;\n",
            ),
            (
                "crates/provider/src/retry.rs",
                Some("sleep(1000);\n"),
                "sleep(delay(attempt));\n",
            ),
        ] {
            self.chat.checkpoints.record_change(
                &session,
                lumen_provider::FileChange {
                    path: path.into(),
                    before: before.map(|text: &str| text.as_bytes().to_vec()).into(),
                    after: Some(after.as_bytes().to_vec()).into(),
                    added: 1,
                    removed: u32::from(before.is_some()),
                    executable: false,
                },
            );
        }
        self.chat.checkpoints.commit_turn(&session);
        self.scm_set_scope(super::ChangeScope::LastTurn);
        self.scm_toggle_viewed(ScmArea::Branch, "crates/provider/src/backoff.rs");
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

    /// A commit the secret scanner stopped, over the changes panel.
    pub(crate) fn scene_scm_secrets(&mut self) {
        self.scene_scm_panel();
        let mut leaks = Vec::new();
        let key = ["ghp", "_Ab3Cd5Ef7Gh9Jk2Lm4Np6Qr8St0Uv2Wx4"].concat();
        scan_text("crates/provider/src/backoff.rs", 42, &key, &mut leaks);
        let hook = [
            "https://hooks.slack.com/services/",
            "T024BE7LD/B08N2QK4/a9Xc3LmQ7vT1pR5sW8yZ2b",
        ]
        .concat();
        scan_text("deploy/notify.sh", 7, &hook, &mut leaks);
        self.open_secret_stop(crate::git::secrets::StopKind::Commit, leaks, |_, _| {});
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
        self.layout.inspector_wide = wide;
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
                from: at,
                end_number: view.lines[at].new.unwrap_or(1),
            });
            self.scm
                .note
                .set_text("Round to a whole number of ms before returning.");
            self.composer.fields.kb_focus = Some("scm.field.note".to_owned());
        }
        self.scm.diff = Some(view);
        self.show_diff_centre();
        // Line 26 of the new file is `let step = if jitter ...` in this diff.
        self.diff_rebuild();
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.go_to_change(true);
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
        self.layout.inspector_wide = false;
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
        self.show_diff_centre();
        self.diff_rebuild();
    }

    /// Full-file diff of a changed line inside a long unchanged region (folded).
    pub(crate) fn scene_scm_full(&mut self) {
        self.scene_scm_base();
        self.layout.inspector_wide = false;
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
        self.show_diff_centre();
        self.diff_rebuild();
    }

    /// Markers-aware conflict view of a file with ours, base and theirs.
    pub(crate) fn scene_scm_conflict(&mut self) {
        const CONFLICTED: &str = "top line before the conflict\n<<<<<<< HEAD\nlet cap = Duration::from_secs(30);\nlet retries = 3;\n||||||| merged common ancestors\nlet cap = Duration::from_secs(60);\nlet retries = 2;\n=======\nlet cap = Duration::from_secs(45);\nlet retries = 5;\nlet jitter = true;\n>>>>>>> feature/retry-backoff\ntail line after the conflict\n";
        self.scene_scm_base();
        self.scm.diff = None;
        let mut view = lumen_git::conflict::ConflictView::new("crates/provider/src/retry.rs");
        view.install(lumen_git::conflict::parse_conflict_markers(CONFLICTED));
        view.load = crate::ConflictLoad::Ready;
        self.scm.conflict = Some(view);
        self.show_diff_centre();
    }
}

/// Depth-view scenes: history with its graph, the commit page, stashes, branches, bulk selection,
/// recovery after a failed push, an unfinished rebase and the pull-request dialog.
mod depth_scenes {
    use super::super::ops::OperationKind;
    use super::super::{ChangeScope, ScopeFiles};
    use super::entry;
    use crate::State;
    use lumen_git::scm::Operation;
    use lumen_git::scm::graph::{GraphInput, layout};
    use lumen_git::scm::history::{
        BranchInfo, CommitDetail, CommitRef, CommitRow, HistoryLoad, PrDialog, PrField, Recovery,
        RefKind, ScmView, StashEntry,
    };
    use lumen_git::scm::history::{FailureKind, RecoveryAction};
    use lumen_git::scm::{ScmArea, ScmKind};

    /// 2026-01-01 00:00:00 UTC, the moment the scenes measure relative times from.
    const NOW: i64 = 1_767_225_600;
    const HOUR: i64 = 3_600;
    const DAY: i64 = 86_400;

    fn id(n: u32) -> String {
        format!("{n:07x}{}", "a1b2c3d4e5".repeat(3) + "f0f0f")
    }

    fn commit(
        n: u32,
        parents: &[u32],
        author: &str,
        age: i64,
        refs: &[(&str, RefKind)],
        subject: &str,
    ) -> (CommitRow, GraphInput) {
        let ids: Vec<String> = parents.iter().map(|p| id(*p)).collect();
        (
            CommitRow {
                id: id(n),
                parents: ids.clone(),
                author: author.to_owned(),
                time: NOW - age,
                refs: refs
                    .iter()
                    .map(|(name, kind)| CommitRef {
                        name: (*name).to_owned(),
                        kind: *kind,
                    })
                    .collect(),
                subject: subject.to_owned(),
                graph: Default::default(),
            },
            GraphInput {
                id: id(n),
                parents: ids,
            },
        )
    }

    fn history() -> Vec<CommitRow> {
        let list = [
            commit(
                0x9b7d0e2,
                &[0x3f2a1c4, 0x6d1e8b7],
                "Mina Park",
                2 * HOUR,
                &[("main", RefKind::Head), ("origin/main", RefKind::Remote)],
                "Merge branch 'feature/retry-backoff'",
            ),
            commit(
                0x3f2a1c4,
                &[0x1c8e5a0],
                "Mina Park",
                5 * HOUR,
                &[],
                "Tune the retry cap for slow providers",
            ),
            commit(
                0x6d1e8b7,
                &[0x4b9f2d3],
                "Jun Seo",
                DAY,
                &[("feature/retry-backoff", RefKind::Branch)],
                "Document the retry settings",
            ),
            commit(
                0x1c8e5a0,
                &[0x7a3c9e1],
                "Mina Park",
                DAY + 4 * HOUR,
                &[],
                "Stop approvals flickering when they resolve",
            ),
            commit(
                0x4b9f2d3,
                &[0x7a3c9e1],
                "Jun Seo",
                2 * DAY,
                &[],
                "Add the backoff module with jitter",
            ),
            commit(
                0x7a3c9e1,
                &[0x2e6b4f8],
                "Mina Park",
                4 * DAY,
                &[("v0.4.2", RefKind::Tag)],
                "Release 0.4.2",
            ),
            commit(
                0x2e6b4f8,
                &[0x5c0d7a9],
                "Ravi Patel",
                5 * DAY,
                &[("origin/release-0.4", RefKind::Remote)],
                "Reuse status chip keys across sessions",
            ),
            commit(0x5c0d7a9, &[], "Ravi Patel", 9 * DAY, &[], "Initial import"),
        ];
        let inputs: Vec<GraphInput> = list.iter().map(|(_, g)| g.clone()).collect();
        let laid = layout(&inputs);
        list.into_iter()
            .zip(laid)
            .map(|((mut row, _), graph)| {
                row.graph = graph;
                row
            })
            .collect()
    }

    const SCENE_GIT_ERROR: &str =
        "fatal: unable to read tree 9f1c2ab: object file is empty or corrupt";

    impl State {
        fn scene_depth(&mut self, view: ScmView) {
            self.scene_scm_base();
            self.scm.depth.view = view;
            self.scm.depth.now = Some(NOW);
        }

        pub(crate) fn scene_scm_history(&mut self) {
            self.scene_depth(ScmView::History);
            self.scm.depth.commits = history();
            self.scm.depth.history_load = HistoryLoad::Ready;
        }

        /// The History, Stashes or Branches view with nothing listed yet: loading, or the
        /// error git reported.
        pub(crate) fn scene_scm_unloaded(&mut self, view: ScmView, failed: bool) {
            self.scene_depth(view);
            let load = if failed {
                HistoryLoad::Failed(SCENE_GIT_ERROR.to_owned())
            } else {
                HistoryLoad::Loading
            };
            match view {
                ScmView::History => self.scm.depth.history_load = load,
                ScmView::Stashes => self.scm.depth.stashes_load = load,
                ScmView::Branches => self.scm.depth.branches_load = load,
                ScmView::Changes => {}
            }
        }

        /// A commit page whose detail failed to load.
        pub(crate) fn scene_scm_commit_failed(&mut self) {
            self.scene_scm_commit();
            if let Some(detail) = &mut self.scm.depth.detail {
                detail.files.clear();
                detail.message.clear();
                detail.load = HistoryLoad::Failed(SCENE_GIT_ERROR.to_owned());
            }
        }

        /// The Changes list narrowed to a commit scope, with the scope menu open.
        pub(crate) fn scene_scm_scope_menu(&mut self) {
            self.scene_scm_history();
            self.scm.depth.view = ScmView::Changes;
            let pick = self.scm.depth.commits[1].id.clone();
            self.scene_scope_files(ChangeScope::Commit(pick));
            self.scm.menu = Some(super::super::ScmMenu::Scope);
        }

        /// The Changes list showing the files of the last commit.
        pub(crate) fn scene_scm_scope_commit(&mut self) {
            self.scene_scm_history();
            self.scm.depth.view = ScmView::Changes;
            self.scene_scope_files(ChangeScope::LastCommit);
        }

        /// The Changes list showing the files of a range of commits.
        pub(crate) fn scene_scm_scope_range(&mut self) {
            self.scene_scm_history();
            self.scm.depth.view = ScmView::Changes;
            let from = self.scm.depth.commits[3].id.clone();
            let to = self.scm.depth.commits[1].id.clone();
            self.scene_scope_files(ChangeScope::Range { from, to });
        }

        fn scene_scope_files(&mut self, scope: ChangeScope) {
            let mut renamed = entry(
                "docs/retry-settings.md",
                ScmArea::Branch,
                ScmKind::Renamed,
                Some((6, 2)),
            );
            renamed.old_path = Some("docs/retry.md".to_owned());
            self.scm.scope = scope.clone();
            self.scm.scope_files = Some(ScopeFiles {
                scope,
                load: HistoryLoad::Ready,
                entries: vec![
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
                    renamed,
                ],
                from: Some("5c0d7a9".to_owned()),
            });
        }

        pub(crate) fn scene_scm_commit(&mut self) {
            self.scene_scm_history();
            let top = self.scm.depth.commits[0].clone();
            self.scm.depth.selected_commit = Some(top.id.clone());
            let mut renamed = entry(
                "docs/retry-settings.md",
                ScmArea::Branch,
                ScmKind::Renamed,
                Some((6, 2)),
            );
            renamed.old_path = Some("docs/retry.md".to_owned());
            self.scm.depth.detail = Some(CommitDetail {
                id: top.id,
                author: "Mina Park".to_owned(),
                email: "mina@acme.dev".to_owned(),
                time: NOW - 2 * HOUR,
                message: "Merge branch 'feature/retry-backoff'\n\nBrings jitter and the documented retry settings into main. The cap is tuned for slow providers in a follow-up.".to_owned(),
                files: vec![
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
                    renamed,
                    entry(
                        "scripts/old-gate.sh",
                        ScmArea::Branch,
                        ScmKind::Deleted,
                        Some((0, 41)),
                    ),
                ],
                load: HistoryLoad::Ready,
            });
        }

        pub(crate) fn scene_scm_stashes(&mut self) {
            self.scene_depth(ScmView::Stashes);
            self.scm.depth.stashes = vec![
                StashEntry {
                    index: 0,
                    id: String::new(),
                    branch: "feature/retry-backoff".to_owned(),
                    message: "Half-done jitter test".to_owned(),
                    time: NOW - 3 * HOUR,
                },
                StashEntry {
                    index: 1,
                    id: String::new(),
                    branch: "main".to_owned(),
                    message: "Try the new status chip".to_owned(),
                    time: NOW - 3 * DAY,
                },
                StashEntry {
                    index: 2,
                    id: String::new(),
                    branch: "main".to_owned(),
                    message: "WIP: provider timeouts and a long description that does not fit"
                        .to_owned(),
                    time: NOW - 12 * DAY,
                },
            ];
            self.scm.depth.stashes_load = HistoryLoad::Ready;
        }

        pub(crate) fn scene_scm_branches(&mut self) {
            self.scene_depth(ScmView::Branches);
            let local = |name: &str, current: bool, ahead, behind, subject: &str, age| BranchInfo {
                name: name.to_owned(),
                id: String::new(),
                current,
                remote: false,
                upstream: Some(format!("origin/{name}")),
                ahead,
                behind,
                subject: subject.to_owned(),
                time: NOW - age,
            };
            let remote = |name: &str, subject: &str, age| BranchInfo {
                name: name.to_owned(),
                id: String::new(),
                current: false,
                remote: true,
                upstream: None,
                ahead: 0,
                behind: 0,
                subject: subject.to_owned(),
                time: NOW - age,
            };
            self.scm.depth.branches = vec![
                local(
                    "feature/retry-backoff",
                    true,
                    2,
                    1,
                    "Add jitter to the retry backoff",
                    HOUR,
                ),
                local("main", false, 0, 0, "Release 0.4.2", 4 * DAY),
                local(
                    "fix/approval-flicker",
                    false,
                    0,
                    3,
                    "Stop approvals flickering",
                    6 * DAY,
                ),
                remote("origin/main", "Release 0.4.2", 4 * DAY),
                remote("origin/release-0.4", "Reuse status chip keys", 5 * DAY),
            ];
            self.scm.depth.branches_load = HistoryLoad::Ready;
        }

        pub(crate) fn scene_scm_branches_confirm(&mut self) {
            self.scene_scm_branches();
            self.scm.depth.confirm = Some(lumen_git::scm::history::DepthConfirm::DeleteBranch {
                name: "fix/approval-flicker".to_owned(),
                force: true,
            });
        }

        pub(crate) fn scene_scm_bulk(&mut self) {
            self.scene_depth(ScmView::Changes);
            self.scm.message.set_text("Add jitter to the retry backoff");
            self.scm_select_toggle(ScmArea::Changes, "crates/provider/src/retry.rs");
            self.scm_select_toggle(ScmArea::Changes, "scripts/old-gate.sh");
            self.scm_select_toggle(ScmArea::Untracked, "notes/scratch.txt");
        }

        pub(crate) fn scene_scm_recovery(&mut self) {
            self.scene_depth(ScmView::Changes);
            self.scm.message.set_text("Add jitter to the retry backoff");
            let said = "! [rejected]        feature/retry-backoff -> feature/retry-backoff (non-fast-forward)\nerror: failed to push some refs to 'github.com:acme/lumen.git'".to_owned();
            self.scm.notice = Some(super::super::ScmNotice {
                kind: super::super::NoticeKind::Error,
                text: said.clone(),
            });
            self.scm.depth.recovery = Some(Recovery {
                operation: "push",
                kind: FailureKind::Diverged,
                output: said,
                actions: vec![
                    RecoveryAction::Pull,
                    RecoveryAction::ForcePush,
                    RecoveryAction::FixWithAi,
                ],
            });
        }

        pub(crate) fn scene_scm_operation(&mut self) {
            self.scene_depth(ScmView::Changes);
            if let Some(snapshot) = self.scm.snapshot.as_mut() {
                snapshot.operation = Some(Operation::started_here("Rebase in progress"));
            }
            debug_assert_eq!(
                OperationKind::from_label("Rebase in progress"),
                Some(OperationKind::Rebase)
            );
        }

        /// An unfinished rebase nobody is known to have started.
        pub(crate) fn scene_scm_operation_found(&mut self) {
            self.scene_depth(ScmView::Changes);
            if let Some(snapshot) = self.scm.snapshot.as_mut() {
                let contents = [
                    "onto 4f1c2aa09be1d3c7",
                    "strategy ort",
                    "pick 81d2c0e Add the backoff module with jitter",
                    "pick 5b7e913 Tune the retry cap for slow providers",
                ];
                snapshot.operation = Some(Operation::found(
                    "Rebase in progress",
                    contents.map(str::to_owned).to_vec(),
                ));
            }
        }

        pub(crate) fn scene_scm_pr(&mut self) {
            self.scene_depth(ScmView::Changes);
            // A request can be opened from here: nothing is in conflict.
            if let Some(snapshot) = self.scm.snapshot.as_mut() {
                snapshot
                    .entries
                    .retain(|entry| entry.area != ScmArea::Conflicts);
                snapshot.operation = None;
            }
            self.scm.depth.pr = Some(PrDialog {
                base_open: false,
                title: "Add jitter to the retry backoff".to_owned(),
                reviewers: "mina, jun".to_owned(),
                draft: true,
                active: PrField::Title,
                base: "main".to_owned(),
                commits: vec![
                    "Document the retry settings".to_owned(),
                    "Add the backoff module with jitter".to_owned(),
                    "Tune the retry cap for slow providers".to_owned(),
                ],
                files: vec![
                    "crates/provider/src/backoff.rs".to_owned(),
                    "crates/provider/src/openai.rs".to_owned(),
                    "docs/retry.md".to_owned(),
                ],
                loaded: true,
                busy: false,
                error: None,
                created: None,
                generated: true,
                drafting: None,
            });
            self.scm.filter.set_text("Add jitter to the retry backoff");
            self.scm.note.set_text("## Summary\n\n- Add the backoff module with jitter\n- Document the retry settings\n- Tune the retry cap for slow providers\n\n## Changes\n\n- `crates/provider/src/backoff.rs`\n- `docs/retry.md`");
            self.composer.fields.kb_focus = Some("scm.field.filter".to_owned());
        }

        pub(crate) fn scene_scm_pr_done(&mut self) {
            self.scene_scm_pr();
            if let Some(dialog) = self.scm.depth.pr.as_mut() {
                dialog.created = Some("https://github.com/acme/lumen/pull/214".to_owned());
                dialog.draft = false;
            }
            self.composer.fields.kb_focus = None;
        }
    }
}

impl State {
    /// The unsaved buffer against the file on disk, as the banner's Compare opens it.
    pub(crate) fn scene_editor_compare(&mut self) {
        use std::sync::Arc;
        self.scene_scm_base();
        self.scm.cwd = self.ws.cwd.clone();
        let disk = "fn main() {\n    let config = load();\n    run(config);\n}\n";
        let buffer = "fn main() {\n    let config = load();\n    let config = config.with_defaults();\n    run(config);\n}\n";
        let text = Arc::new(lumen_git::diff::CompareText {
            disk: disk.to_owned(),
            buffer: buffer.to_owned(),
        });
        let parsed = parse_diff(lumen_git::diff::unified_diff(
            "src/main.rs",
            disk,
            buffer,
            3,
        ));
        let mut view = DiffView::new(
            "src/main.rs",
            None,
            DiffSource::Compare(text),
            DiffLayout::Split,
        );
        view.header = parsed.header;
        view.raw = parsed.raw;
        view.lines = parsed.lines;
        view.hunks = parsed.hunks;
        view.load = DiffLoad::Ready;
        self.scm.diff = Some(view);
        self.show_diff_centre();
        self.diff_rebuild();
    }

    /// A changed image in Source Control: 0 side by side, 1 onion skin, 2 swipe.
    pub(crate) fn scene_scm_image_diff(&mut self, mode: u8) {
        use lumen_editor::image_compare::CompareMode;
        self.scene_scm_base();
        let (before, after) = crate::scenes::viewers::image_diff_pair();
        let mut view = DiffView::new(
            "assets/images/checkout-card.png",
            None,
            DiffSource::Unstaged,
            DiffLayout::Split,
        );
        view.load = DiffLoad::Binary;
        view.image = Some(lumen_git::diff::ImageDiff {
            mode: match mode {
                1 => CompareMode::Onion(128),
                2 => CompareMode::Swipe(96),
                _ => CompareMode::SideBySide,
            },
            before: Some(before),
            after: Some(after),
            error: None,
        });
        self.scm.diff = Some(view);
        self.show_diff_centre();
    }
}
