use super::*;
use lumen_git::scm::history::DepthConfirm;

pub(super) fn count_label(n: usize) -> String {
    if n == 1 {
        lumen_i18n::tr_args(
            "state.msg.n_file",
            &[("n", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&n)))],
        )
    } else {
        lumen_i18n::tr_args(
            "a11y_i18n.plural.state.msg.n_files",
            &[("n", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&n)))],
        )
    }
}

impl State {
    /// Stage one file (`git add -A -- path`, which also stages a deletion).
    pub fn scm_stage(&mut self, path: &str) {
        let steps = vec![paths_step("Stage", &["add", "-A"], vec![path.to_owned()])];
        let op = self.scm_op(
            ScmBusy::Stage,
            &format!("git add {path}"),
            steps,
            "",
            Effect::None,
        );
        self.scm_queue(op);
    }

    /// Stage every file of a section; the conflicts section marks them resolved.
    pub fn scm_stage_area(&mut self, area: ScmArea) {
        let paths = self.scm_paths_of(area);
        if paths.is_empty() {
            return;
        }
        let steps = vec![paths_step("Stage", &["add", "-A"], paths)];
        let op = self.scm_op(ScmBusy::Stage, "git add", steps, "", Effect::None);
        self.scm_queue(op);
    }

    /// Unstage one file; a rename gives back both paths.
    pub fn scm_unstage(&mut self, path: &str, old_path: Option<&str>) {
        let mut paths = vec![path.to_owned()];
        paths.extend(old_path.map(str::to_owned));
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
    }

    pub fn scm_unstage_all(&mut self) {
        let mut paths = Vec::new();
        for entry in self.scm_entries(ScmArea::Staged) {
            paths.push(entry.path.clone());
            paths.extend(entry.old_path.clone());
        }
        if paths.is_empty() {
            return;
        }
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
    }

    pub(super) fn scm_unstage_op(&self, paths: Vec<String>) -> ScmOp {
        let has_commits = self.scm.snapshot.as_ref().is_none_or(|s| s.has_commits);
        // Before the first commit there is no `HEAD` to restore from: dropping the path from the
        // index is the unstage.
        let args: &[&str] = if has_commits {
            &["restore", "--staged"]
        } else {
            &["rm", "--cached", "-r", "-q"]
        };
        self.scm_op(
            ScmBusy::Stage,
            "git unstage",
            vec![paths_step("Unstage", args, paths)],
            "",
            Effect::None,
        )
    }

    pub(super) fn scm_entries(&self, area: ScmArea) -> Vec<&ScmEntry> {
        self.scm
            .snapshot
            .as_ref()
            .map(|s| s.entries.iter().filter(|e| e.area == area).collect())
            .unwrap_or_default()
    }

    pub(super) fn scm_paths_of(&self, area: ScmArea) -> Vec<String> {
        self.scm_entries(area)
            .iter()
            .map(|e| e.path.clone())
            .collect()
    }

    /// Ask before discarding one file.
    pub fn scm_request_discard(&mut self, area: ScmArea, path: &str) {
        self.scm.menu = None;
        let paths = vec![path.to_owned()];
        self.scm.confirm_seen.left_out = false;
        self.scm.confirm_seen.files = self.scm_file_marks(&paths);
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }

    /// `paths` without the files whose filter was not applied: discarding those loses content
    /// git has no copy of, so each needs a question of its own. `None` when nothing is left.
    pub(super) fn scm_without_filtered(
        &mut self,
        area: ScmArea,
        mut paths: Vec<String>,
    ) -> Option<Vec<String>> {
        let found = paths.len();
        if area == ScmArea::Changes
            && let Some(snapshot) = self.scm.snapshot.as_ref()
        {
            paths.retain(|path| !snapshot.unfiltered.contains(path));
        }
        self.scm.confirm_seen.left_out = paths.len() < found;
        if !paths.is_empty() {
            return Some(paths);
        }
        if found > 0 {
            self.depth_notice(NoticeKind::Info, lumen_i18n::tr("git.filter.kept"));
        }
        None
    }

    /// What the question on screen must add about files whose filter was not applied.
    #[must_use]
    pub fn scm_discard_note(&self) -> Option<String> {
        if self.scm_discard_opens().is_some() {
            return Some(lumen_i18n::tr("git.filter.discard_one"));
        }
        let about_files = matches!(self.scm.confirm, Some(ScmConfirm::Discard { .. }))
            || matches!(self.scm.depth.confirm, Some(DepthConfirm::DiscardSelection));
        let left_out = about_files && self.scm.confirm_seen.left_out;
        left_out.then(|| lumen_i18n::tr("git.filter.kept"))
    }

    /// The one file that is asked about, when discarding it loses what its filter removes.
    #[must_use]
    pub fn scm_discard_opens(&self) -> Option<&str> {
        let Some(ScmConfirm::Discard { area, paths }) = &self.scm.confirm else {
            return None;
        };
        let [path] = paths.as_slice() else {
            return None;
        };
        let unfiltered = &self.scm.snapshot.as_ref()?.unfiltered;
        (*area == ScmArea::Changes && unfiltered.contains(path)).then_some(path)
    }

    /// Open that file instead.
    pub fn scm_discard_open(&mut self) {
        if let Some(path) = self.scm_discard_opens().map(str::to_owned) {
            self.scm_cancel_confirm();
            self.open_file(&path);
        }
    }

    /// Ask before discarding a whole section.
    pub fn scm_request_discard_area(&mut self, area: ScmArea) {
        if !matches!(area, ScmArea::Changes | ScmArea::Untracked) {
            return;
        }
        let paths = self.scm_paths_of(area);
        let Some(paths) = self.scm_without_filtered(area, paths) else {
            return;
        };
        self.scm.menu = None;
        self.scm.confirm_seen.files = self.scm_file_marks(&paths);
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }

    /// Size and modification time of each of `paths` in the repository now.
    pub(crate) fn scm_file_marks(&self, paths: &[String]) -> Vec<crate::git::scm::FileMark> {
        let root = self.scm_root();
        paths
            .iter()
            .map(|path| {
                let meta = std::fs::symlink_metadata(root.join(path)).ok()?;
                Some((meta.len(), meta.modified().ok()?))
            })
            .collect()
    }

    pub fn scm_cancel_confirm(&mut self) {
        self.scm.confirm = None;
    }

    /// The user confirmed: run the discard.
    pub fn scm_confirm(&mut self) {
        let Some(confirm) = self.scm.confirm.take() else {
            return;
        };
        match confirm {
            ScmConfirm::Discard { area, paths } => {
                let marks = self.scm_file_marks(&paths);
                if marks != self.scm.confirm_seen.files {
                    // Written while the question was up: ask again about what is there now.
                    self.scm.confirm_seen.files = marks;
                    self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
                    self.depth_notice(
                        NoticeKind::Error,
                        lumen_i18n::tr("git.depth.changed_since_confirm"),
                    );
                    return;
                }
                let (steps, done) = if area == ScmArea::Untracked {
                    (
                        vec![paths_step("Delete", &["clean", "-f", "-q"], paths.clone())],
                        lumen_i18n::tr_args(
                            "state.msg.deleted_files",
                            &[("files", lumen_i18n::Arg::Str(&count_label(paths.len())))],
                        ),
                    )
                } else {
                    (
                        vec![paths_step("Discard", &["restore"], paths.clone())],
                        lumen_i18n::tr_args(
                            "state.msg.discarded_changes_in_files",
                            &[("files", lumen_i18n::Arg::Str(&count_label(paths.len())))],
                        ),
                    )
                };
                let op = self.scm_op(
                    ScmBusy::Stage,
                    "git discard",
                    steps,
                    &done,
                    Effect::ReloadDiff,
                );
                self.scm_queue(op);
            }
            ScmConfirm::DiscardHunk { hunk } => self.discard_hunk(hunk),
        }
    }

    /// Why committing is not possible right now.
    pub fn scm_commit_blocker(&self) -> Option<&'static str> {
        let scm = &self.scm;
        if scm.busy.is_some() {
            return Some("Another git command is running");
        }
        if scm.conflicts() > 0 {
            return Some("Resolve the conflicts before committing");
        }
        if scm.message_text().is_empty() {
            return Some("Enter a commit message");
        }
        if !scm.amending && scm.staged_count() == 0 {
            return Some("Stage a file to commit");
        }
        None
    }

    /// Commit the staged files (or amend the last commit) with the box's message.
    pub fn scm_commit(&mut self) {
        self.scm_commit_then(&[]);
    }

    pub(super) fn scm_commit_then(&mut self, then: &[Step]) {
        if let Some(reason) = self.scm_commit_blocker() {
            self.status = StatusMessage::info(lumen_i18n::tr_source(reason));
            return;
        }
        let message = self.scm.message_text();
        let amend = self.scm.amending;
        let mut args = vec!["commit"];
        if amend {
            args.push("--amend");
        }
        args.push("-m");
        args.push(&message);
        let mut steps = vec![git_step("Commit", &args)];
        steps.extend(then.iter().cloned());
        let label = if amend {
            "git commit --amend"
        } else {
            "git commit"
        };
        let done = match (amend, then.is_empty()) {
            (true, true) => lumen_i18n::tr("state.msg.amended_the_last_commit"),
            (true, false) => lumen_i18n::tr("state.msg.amended_and_pushed"),
            (false, true) => lumen_i18n::tr("state.msg.committed"),
            (false, false) => lumen_i18n::tr("state.msg.committed_and_pushed"),
        };
        let busy = if then.is_empty() {
            ScmBusy::Commit
        } else {
            ScmBusy::Push
        };
        let op = self.scm_op(busy, label, steps, &done, Effect::Committed);
        self.scm_queue(op);
    }

    /// Load the last commit's message into the box and commit with `--amend`; a second call
    /// leaves amend mode.
    pub fn scm_toggle_amend(&mut self) {
        self.scm.menu = None;
        if self.scm.amending {
            self.scm.amending = false;
            self.scm.message.set_text("");
            return;
        }
        if !self.scm.snapshot.as_ref().is_some_and(|s| s.has_commits) {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.there_is_no_commit_to_amend_yet"));
            return;
        }
        let steps = vec![Step {
            label: "Read message",
            kind: StepKind::Read(strings(&["log", "-1", "--format=%B"])),
        }];
        let op = self.scm_op(
            ScmBusy::Stage,
            "git log -1",
            steps,
            "Amending the last commit",
            Effect::LoadMessage,
        );
        self.scm_queue(op);
    }

    /// The rows of the commit button's menu.
    pub fn scm_menu_items(&self) -> Vec<ScmMenuItem> {
        let snapshot = self.scm.snapshot.as_ref();
        let blocker = self.scm_commit_blocker();
        let busy = self.scm.busy.is_some();
        let upstream = snapshot.and_then(|s| s.upstream.as_deref());
        let (ahead, behind) = snapshot.map_or((0, 0), |s| (s.ahead, s.behind));
        let commit_item = |action, label| ScmMenuItem {
            action,
            label,
            disabled: blocker.is_some(),
            status: blocker.map(lumen_i18n::tr_source),
        };
        let remote_item = |action, label, disabled: bool, status: Option<String>| ScmMenuItem {
            action,
            label,
            disabled: busy || disabled,
            status,
        };
        let no_upstream = upstream.is_none();
        vec![
            commit_item(ScmAction::CommitPush, "Commit & Push"),
            commit_item(ScmAction::CommitSync, "Commit & Sync"),
            ScmMenuItem {
                action: ScmAction::Amend,
                label: if self.scm.amending {
                    "Cancel amend"
                } else {
                    "Amend last commit"
                },
                disabled: busy || !snapshot.is_some_and(|s| s.has_commits),
                status: None,
            },
            remote_item(
                ScmAction::Pull,
                "Pull",
                no_upstream,
                (behind > 0).then(|| {
                    lumen_i18n::tr_args(
                        "korean.git.behind",
                        &[("n", lumen_i18n::Arg::Usize(behind as usize))],
                    )
                }),
            ),
            remote_item(
                ScmAction::Push,
                "Push",
                false,
                if no_upstream {
                    Some(lumen_i18n::tr("korean.git.publish"))
                } else {
                    (ahead > 0).then(|| {
                        lumen_i18n::tr_args(
                            "korean.git.ahead",
                            &[("n", lumen_i18n::Arg::Usize(ahead as usize))],
                        )
                    })
                },
            ),
            remote_item(ScmAction::Sync, "Sync", no_upstream, None),
            remote_item(ScmAction::Fetch, "Fetch", false, None),
            remote_item(
                ScmAction::ForcePush,
                "Force Push (with lease)",
                no_upstream,
                None,
            ),
            remote_item(
                ScmAction::Stash,
                "Stash changes",
                self.scm.stageable() == 0 && self.scm.staged_count() == 0,
                None,
            ),
            remote_item(
                ScmAction::UndoCommit,
                "Undo last commit",
                !snapshot.is_some_and(|s| s.has_commits),
                None,
            ),
            remote_item(
                ScmAction::RebaseBase,
                "Rebase onto base",
                !snapshot.is_some_and(|s| s.has_commits) || self.scm_base().is_none(),
                self.scm_base().map(str::to_owned),
            ),
            remote_item(
                ScmAction::CreatePr,
                "Create pull request…",
                !snapshot.is_some_and(|s| s.has_commits && s.branch.is_some()),
                None,
            ),
            remote_item(
                ScmAction::ForkSync,
                "Sync fork",
                !snapshot.is_some_and(|s| s.has_commits),
                None,
            ),
        ]
        .into_iter()
        .chain(
            snapshot
                .is_some_and(|s| s.root.join(".gitmodules").is_file())
                .then(|| {
                    remote_item(
                        ScmAction::UpdateSubmodules,
                        "Update submodules",
                        false,
                        None,
                    )
                }),
        )
        .collect()
    }

    /// Run an action of the commit menu.
    pub fn scm_do(&mut self, action: ScmAction) {
        self.scm.menu = None;
        match action {
            ScmAction::CommitPush => match self.push_steps(false) {
                Ok(push) => self.scm_commit_then(&push),
                Err(reason) => self.scm_refuse(reason),
            },
            ScmAction::CommitSync => {
                let mut then = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
                match self.push_steps(false) {
                    Ok(push) => then.extend(push),
                    Err(reason) => {
                        self.scm_refuse(reason);
                        return;
                    }
                }
                self.scm_commit_then(&then);
            }
            ScmAction::Amend => self.scm_toggle_amend(),
            ScmAction::Pull => self.scm_pull(),
            ScmAction::Push => self.scm_push(false),
            ScmAction::Sync => self.scm_sync(),
            ScmAction::Fetch => self.scm_fetch(),
            ScmAction::ForcePush => self.scm_push(true),
            ScmAction::Stash => self.scm_stash_push(),
            ScmAction::UndoCommit => self.scm_request_undo_commit(),
            ScmAction::RebaseBase => self.scm_rebase_onto_base(),
            ScmAction::CreatePr => self.scm_pr_open(),
            ScmAction::ForkSync => self.scm_fork_sync(),
            ScmAction::UpdateSubmodules => self.scm_submodule_update(None),
        }
    }

    /// Cmd+Enter in the commit box.
    pub fn scm_commit_shortcut(&mut self) {
        self.scm_commit();
    }

    /// Open or close a popover of the panel.
    pub fn scm_toggle_menu(&mut self, menu: super::super::ScmMenu) {
        if self.scm.menu == Some(menu) {
            self.scm.menu = None;
            return;
        }
        self.scm.menu = Some(menu);
        self.scm.confirm = None;
        if menu == super::super::ScmMenu::BaseRef {
            self.scm.filter.set_text("");
            self.scm_load_refs();
        }
    }

    /// Pick the comparison base; `None` goes back to the repository's default.
    pub fn scm_pick_base(&mut self, base: Option<String>) {
        self.scm.menu = None;
        self.scm.filter.set_text("");
        self.scm.base_pick = base;
        self.scm_refresh_now();
    }
}
