//! Lifecycle actions of the open pull/merge request or issue page: close, reopen, draft and
//! ready, update branch and re-run checks. Each runs the forge command off the UI thread and
//! reloads the page when it ends.

use crate::forge_pages::ForgeUi;
use lumen_integrations::forge::{ForgeCaps, ForgeKind, TaskKind, forge_for_cwd, parse_remote};

use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, display_arg, tr, tr_args};

/// What a lifecycle button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrLifecycle {
    Close,
    Reopen,
    /// Mark a draft ready for review.
    Ready,
    /// Bring the branch up to date with its base.
    UpdateBranch,
    /// Re-run the failed checks.
    RerunChecks,
}

impl PrLifecycle {
    fn working(self) -> String {
        tr(match self {
            Self::Close => "git.forge.pr.working_close",
            Self::Reopen => "git.forge.pr.working_reopen",
            Self::Ready => "git.forge.pr.working_ready",
            Self::UpdateBranch => "git.forge.pr.working_update",
            Self::RerunChecks => "git.forge.pr.working_rerun",
        })
    }
}

impl State {
    /// Whether the open page's host can run `op`.
    pub fn forge_pr_lifecycle_supported(&self, op: PrLifecycle) -> bool {
        self.forge.forge_pr_lifecycle_supported(op)
    }

    /// Run `op` on the open page's request or issue.
    pub fn forge_pr_lifecycle(&mut self, op: PrLifecycle) {
        let selector = self.forge.pr.selector.trim().to_owned();
        if selector.is_empty() || self.forge.pr.action.is_some() {
            return;
        }
        self.forge.pr.confirm_merge = false;
        self.forge.pr.action = Some(op.working());
        self.forge.pr.action_error = None;
        let cwd = self.ws.cwd.clone();
        let kind = self.forge.pr.kind;
        let task_selector = selector.clone();
        self.spawn_task(
            "forge lifecycle",
            move || -> Result<String, String> {
                let forge = forge_for_cwd(&cwd)?;
                match op {
                    PrLifecycle::Close => forge.set_open(&cwd, &task_selector, kind, false),
                    PrLifecycle::Reopen => forge.set_open(&cwd, &task_selector, kind, true),
                    PrLifecycle::Ready => forge.set_draft(&cwd, &task_selector, false),
                    PrLifecycle::UpdateBranch => forge.update_branch(&cwd, &task_selector),
                    PrLifecycle::RerunChecks => forge.rerun_checks(&cwd, &task_selector),
                }
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(text) => {
                        s.status = StatusMessage::info(text);
                        s.forge.pr.action_error = None;
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(lumen_i18n::error_text::localize(&err));
                        s.status = StatusMessage::error(tr_args(
                            "git.forge.pr.action_failed",
                            &[("err", Arg::Str(&display_arg(&err)))],
                        ));
                    }
                }
            },
        );
    }
}

impl ForgeUi {
    /// What the open page's host offers: its own answer once loaded, else judged by the web
    /// address (GitHub and GitLab offer everything).
    pub(crate) fn forge_pr_caps(&self) -> ForgeCaps {
        let cli_host = self.forge_pr_cli_host();
        let mut caps = self.pr.caps.unwrap_or_else(|| {
            if cli_host {
                ForgeCaps::cli()
            } else {
                ForgeCaps::default()
            }
        });
        // The API hosts change pull requests only, not issues.
        if !cli_host && self.pr.kind == TaskKind::Issue {
            caps.close = false;
            caps.reopen = false;
            caps.edit = false;
        }
        caps
    }

    /// Whether the open page is on GitHub or GitLab.
    pub(super) fn forge_pr_cli_host(&self) -> bool {
        matches!(
            self.forge_pr_host(),
            Some(ForgeKind::GitHub | ForgeKind::GitLab)
        )
    }

    /// The host of the open page, from its web address.
    pub(super) fn forge_pr_host(&self) -> Option<ForgeKind> {
        let detail = self.pr.detail.as_ref()?;
        parse_remote(&detail.pr.url).map(|remote| remote.kind)
    }

    /// Whether the open page's host can run `op`.
    pub(crate) fn forge_pr_lifecycle_supported(&self, op: PrLifecycle) -> bool {
        let caps = self.forge_pr_caps();
        match op {
            PrLifecycle::Close => caps.close,
            PrLifecycle::Reopen => caps.reopen,
            PrLifecycle::Ready => caps.draft,
            PrLifecycle::UpdateBranch => caps.update_branch,
            PrLifecycle::RerunChecks => caps.rerun_checks,
        }
    }
}
