use super::*;

pub(super) fn primary(kind: PrimaryKind, label: &str, disabled: bool, title: &str) -> ScmPrimary {
    ScmPrimary {
        kind,
        label: lumen_i18n::tr_source(label),
        disabled,
        title: lumen_i18n::tr_source(title),
        spinning: false,
    }
}

/// Commit button for a branch that tracks an upstream: sync, pull, push or up to date.
pub(super) fn upstream_primary(snapshot: &super::super::ScmSnapshot) -> ScmPrimary {
    match (snapshot.ahead, snapshot.behind) {
        (a, b) if a > 0 && b > 0 => primary(
            PrimaryKind::Sync,
            "Sync",
            false,
            &lumen_i18n::tr_args(
                "korean.git.pull_and_push_commits",
                &[
                    ("b", lumen_i18n::Arg::Usize(b as usize)),
                    ("a", lumen_i18n::Arg::Usize(a as usize)),
                ],
            ),
        ),
        (0, b) if b > 0 => primary(
            PrimaryKind::Pull,
            "Pull",
            false,
            &lumen_i18n::tr_args(
                "korean.git.pull_commits",
                &[("b", lumen_i18n::Arg::Usize(b as usize))],
            ),
        ),
        (a, 0) if a > 0 => primary(
            PrimaryKind::Push,
            "Push",
            false,
            &lumen_i18n::tr_args(
                "korean.git.push_commits",
                &[("a", lumen_i18n::Arg::Usize(a as usize))],
            ),
        ),
        _ => primary(
            PrimaryKind::Commit,
            "Commit",
            true,
            "Nothing to commit · up to date",
        ),
    }
}

impl State {
    pub(super) fn push_steps(&self, force: bool) -> Result<Vec<Step>, &'static str> {
        // Before the panel has read the repository, plain `git push` says what is wrong itself.
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            let args: &[&str] = if force {
                &["push", "--force-with-lease"]
            } else {
                &["push"]
            };
            return Ok(vec![git_step("Push", args)]);
        };
        if snapshot.detached {
            return Err("Check out a branch before pushing");
        }
        if force {
            return Ok(vec![git_step("Push", &["push", "--force-with-lease"])]);
        }
        if snapshot.upstream.is_some() {
            return Ok(vec![git_step("Push", &["push"])]);
        }
        let remote = snapshot
            .remote
            .as_deref()
            .ok_or("This repository has no remote")?;
        Ok(vec![git_step(
            "Publish",
            &["push", "--set-upstream", remote, "HEAD"],
        )])
    }

    pub fn scm_push(&mut self, force: bool) {
        self.scm.menu = None;
        // A forced push takes a second press unless Settings turned the question off.
        if force
            && self.settings_ui().prefs().confirm_force_push
            && !self.settings_confirm(crate::settings::Confirm::ForcePush)
        {
            self.status = StatusMessage::info(lumen_i18n::tr("session.undo.confirm_again"));
            return;
        }
        match self.push_steps(force) {
            Ok(steps) => {
                let published = self
                    .scm
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.upstream.is_none() && !force);
                let done = if force {
                    lumen_i18n::tr("state.msg.force_pushed_with_lease")
                } else if published {
                    lumen_i18n::tr("state.msg.published_the_branch")
                } else {
                    lumen_i18n::tr("state.msg.pushed")
                };
                let op = self.scm_op(ScmBusy::Push, "git push", steps, &done, Effect::None);
                self.scm_queue(op);
            }
            Err(reason) => self.scm_refuse(reason),
        }
    }

    pub fn scm_pull(&mut self) {
        self.scm.menu = None;
        let steps = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
        let op = self.scm_op(
            ScmBusy::Pull,
            "git pull",
            steps,
            &lumen_i18n::tr("state.msg.pulled"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    pub fn scm_fetch(&mut self) {
        self.scm.menu = None;
        let steps = vec![git_step("Fetch", &["fetch", "--all", "--prune"])];
        let op = self.scm_op(
            ScmBusy::Fetch,
            "git fetch",
            steps,
            &lumen_i18n::tr("chat.tools.verb.fetch.completed"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    pub fn scm_sync(&mut self) {
        self.scm.menu = None;
        let mut steps = vec![git_step("Pull", &["pull", "--no-edit", "--no-rebase"])];
        match self.push_steps(false) {
            Ok(push) => steps.extend(push),
            Err(reason) => {
                self.scm_refuse(reason);
                return;
            }
        }
        let op = self.scm_op(
            ScmBusy::Sync,
            "git pull && git push",
            steps,
            &lumen_i18n::tr("state.msg.synced"),
            Effect::None,
        );
        self.scm_queue(op);
    }

    pub(super) fn scm_refuse(&mut self, reason: &str) {
        let text = lumen_i18n::tr_source(reason);
        self.status = StatusMessage::error(text.clone());
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Error,
            text,
        });
    }

    /// What the commit button does for the repository as it is now.
    #[must_use]
    pub fn scm_primary(&self) -> ScmPrimary {
        let scm = &self.scm;
        let make = primary;
        // The button that started it stops it: nothing else in the panel can while it runs.
        if scm.ops.cancel.is_some() {
            return ScmPrimary {
                spinning: true,
                ..make(
                    PrimaryKind::Cancel,
                    "Cancel",
                    false,
                    "Stop the running git command",
                )
            };
        }
        if let Some(busy) = scm.busy {
            let kind = match busy {
                ScmBusy::Push => PrimaryKind::Push,
                ScmBusy::Pull => PrimaryKind::Pull,
                ScmBusy::Sync => PrimaryKind::Sync,
                _ => PrimaryKind::Commit,
            };
            return ScmPrimary {
                spinning: true,
                ..make(kind, busy.label(), true, busy.label())
            };
        }
        let Some(snapshot) = scm.snapshot.as_ref() else {
            return make(PrimaryKind::Commit, "Commit", true, "No repository");
        };
        if scm.conflicts() > 0 {
            return make(
                PrimaryKind::Commit,
                "Commit",
                true,
                "Resolve the conflicts before committing",
            );
        }
        let has_message = !scm.message_text().is_empty();
        if scm.amending {
            return make(
                PrimaryKind::Amend,
                "Amend",
                !has_message,
                if has_message {
                    "Amend the last commit"
                } else {
                    "Enter a commit message"
                },
            );
        }
        if scm.staged_count() > 0 {
            return if has_message {
                make(
                    PrimaryKind::Commit,
                    "Commit",
                    false,
                    "Commit staged changes",
                )
            } else {
                make(
                    PrimaryKind::Commit,
                    "Commit",
                    true,
                    "Enter a commit message",
                )
            };
        }
        if scm.stageable() > 0 {
            return make(PrimaryKind::Stage, "Stage All", false, "Stage all changes");
        }
        if snapshot.upstream.is_none() {
            if snapshot.has_commits && snapshot.branch.is_some() && snapshot.remote.is_some() {
                return make(
                    PrimaryKind::Publish,
                    "Publish Branch",
                    false,
                    "Publish this branch to the remote",
                );
            }
            return make(PrimaryKind::Commit, "Commit", true, "Nothing to commit");
        }
        upstream_primary(snapshot)
    }

    /// Press the commit button.
    pub fn scm_primary_press(&mut self) {
        let primary = self.scm_primary();
        if primary.disabled {
            self.status = StatusMessage::info(lumen_i18n::tr_source(&primary.title));
            return;
        }
        match primary.kind {
            PrimaryKind::Cancel => {
                self.scm_cancel_running();
            }
            PrimaryKind::Commit | PrimaryKind::Amend => self.scm_commit(),
            PrimaryKind::Stage => self.scm_stage_all_changes(),
            PrimaryKind::Push | PrimaryKind::Publish => self.scm_push(false),
            PrimaryKind::Pull => self.scm_pull(),
            PrimaryKind::Sync => self.scm_sync(),
        }
    }

    /// Stage everything that is not staged yet.
    pub fn scm_stage_all_changes(&mut self) {
        let mut paths = self.scm_paths_of(ScmArea::Changes);
        paths.extend(self.scm_paths_of(ScmArea::Untracked));
        if paths.is_empty() {
            return;
        }
        let op = self.scm_op(
            ScmBusy::Stage,
            "git add",
            vec![paths_step("Stage", &["add", "-A"], paths)],
            "",
            Effect::None,
        );
        self.scm_queue(op);
    }
}
