//! After a failed push or pull: classify what git said and offer the actions that fix it, one
//! of them handing the failure to the active agent.

use crate::State;
use crate::git::scm::depth::{FailureKind, Recovery, RecoveryAction};
use crate::git::scm::{NoticeKind, ScmArea, ScmBusy};
use crate::i18n::tr;
use crate::status::StatusMessage;

/// Output bytes handed to the agent.
const MAX_OUTPUT: usize = 4000;

/// What kind of failure `output` describes.
pub(crate) fn classify(output: &str) -> FailureKind {
    let said = output.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| said.contains(n));
    if has(&[
        "automatic merge failed",
        "merge conflict",
        "conflict (",
        "unmerged files",
    ]) {
        FailureKind::Conflict
    } else if has(&[
        "would be overwritten",
        "your local changes",
        "commit your changes or stash",
        "please commit or stash",
    ]) {
        FailureKind::DirtyTree
    } else if has(&["no upstream branch", "has no upstream", "set-upstream"]) {
        FailureKind::NoUpstream
    } else if has(&[
        "non-fast-forward",
        "fetch first",
        "tip of your current branch is behind",
        "failed to push some refs",
        "diverging branches",
        "not possible to fast-forward",
        "need to specify how to reconcile",
        "updates were rejected",
    ]) {
        FailureKind::Diverged
    } else if has(&[
        "authentication failed",
        "permission denied",
        "could not read username",
        "terminal prompts disabled",
        "publickey",
        "returned error: 403",
        "access denied",
        "repository not found",
    ]) {
        FailureKind::Auth
    } else if has(&[
        "could not resolve host",
        "unable to access",
        "connection refused",
        "connection timed out",
        "network is unreachable",
        "timed out",
        "could not read from remote",
    ]) {
        FailureKind::Network
    } else {
        FailureKind::Other
    }
}

/// The actions that follow a failure of `kind` in `operation` (`push`, `pull`, `sync`, `fetch`).
pub(crate) fn actions_for(kind: FailureKind, operation: &str) -> Vec<RecoveryAction> {
    use RecoveryAction::{FixWithAi, ForcePush, OpenConflicts, Publish, Pull, Retry, Stash};
    let pushing = operation == "push";
    match kind {
        FailureKind::Diverged if pushing => vec![Pull, ForcePush, FixWithAi],
        FailureKind::Diverged => vec![Retry, FixWithAi],
        FailureKind::NoUpstream => vec![Publish, FixWithAi],
        FailureKind::Auth => vec![Retry, FixWithAi],
        FailureKind::Conflict => vec![OpenConflicts, FixWithAi],
        FailureKind::DirtyTree => vec![Stash, Retry, FixWithAi],
        FailureKind::Network => vec![Retry],
        FailureKind::Other => vec![Retry, FixWithAi],
    }
}

impl State {
    /// Record a failed remote command so the panel offers a way out.
    pub(crate) fn scm_set_recovery(&mut self, busy: ScmBusy, said: &str) {
        let operation = match busy {
            ScmBusy::Push => "push",
            ScmBusy::Pull => "pull",
            ScmBusy::Sync => "sync",
            ScmBusy::Fetch => "fetch",
            _ => {
                self.scm.depth.recovery = None;
                return;
            }
        };
        let kind = classify(said);
        self.scm.depth.recovery = Some(Recovery {
            operation,
            kind,
            output: said.to_owned(),
            actions: actions_for(kind, operation),
        });
    }

    pub fn scm_recovery_dismiss(&mut self) {
        self.scm.depth.recovery = None;
    }

    /// Run one of the offered recovery actions.
    pub fn scm_recover(&mut self, action: RecoveryAction) {
        let Some(recovery) = self.scm.depth.recovery.clone() else {
            return;
        };
        self.scm.depth.recovery = None;
        match action {
            RecoveryAction::Pull => self.scm_pull(),
            RecoveryAction::Publish => self.scm_push(false),
            RecoveryAction::ForcePush => self.scm_push(true),
            RecoveryAction::OpenConflicts => {
                let first = self.scm.snapshot.as_ref().and_then(|s| {
                    s.entries
                        .iter()
                        .find(|e| e.area == ScmArea::Conflicts)
                        .map(|e| e.path.clone())
                });
                if let Some(path) = first {
                    self.open_conflict(&path);
                }
            }
            RecoveryAction::Stash => self.scm_stash_push(),
            RecoveryAction::Retry => match recovery.operation {
                "push" => self.scm_push(false),
                "pull" => self.scm_pull(),
                "sync" => self.scm_sync(),
                _ => self.scm_fetch(),
            },
            RecoveryAction::FixWithAi => self.scm_recovery_ask_agent(&recovery),
        }
    }

    /// The prompt that hands a failure to the active agent.
    pub(crate) fn recovery_prompt(&self, recovery: &Recovery) -> String {
        let branch = self
            .scm
            .snapshot
            .as_ref()
            .and_then(|s| s.branch.clone())
            .unwrap_or_else(|| "(detached)".to_owned());
        let upstream = self
            .scm
            .snapshot
            .as_ref()
            .and_then(|s| s.upstream.clone())
            .unwrap_or_else(|| "(none)".to_owned());
        let output = lumen_core::textutil::head(&recovery.output, MAX_OUTPUT);
        format!(
            "`git {}` failed in this repository. Find the cause and fix it with the smallest safe change. Do not force-push or discard work unless I confirm it.\n\nBranch: {branch}\nUpstream: {upstream}\n\nGit said:\n{output}",
            recovery.operation
        )
    }

    fn scm_recovery_ask_agent(&mut self, recovery: &Recovery) {
        if self.busy() {
            self.scm.notice = Some(crate::git::scm::ScmNotice {
                kind: NoticeKind::Error,
                text: tr("state.msg.stop_the_active_turn_before_sending_review_notes"),
            });
            self.scm.depth.recovery = Some(recovery.clone());
            return;
        }
        if self.sessions.is_empty() {
            self.new_session();
        }
        let prompt = self.recovery_prompt(recovery);
        let index = self.active_index();
        if self.start_chat(index, prompt) {
            self.status = StatusMessage::success(tr("git.depth.sent_to_agent"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_what_git_prints() {
        assert_eq!(
            classify(
                "! [rejected] main -> main (non-fast-forward)\nerror: failed to push some refs"
            ),
            FailureKind::Diverged
        );
        assert_eq!(
            classify("fatal: The current branch topic has no upstream branch."),
            FailureKind::NoUpstream
        );
        assert_eq!(
            classify("fatal: Authentication failed for 'https://x/y.git/'"),
            FailureKind::Auth
        );
        assert_eq!(
            classify("CONFLICT (content): Merge conflict in a.txt\nAutomatic merge failed"),
            FailureKind::Conflict
        );
        assert_eq!(
            classify(
                "error: Your local changes to the following files would be overwritten by merge"
            ),
            FailureKind::DirtyTree
        );
        assert_eq!(
            classify("fatal: unable to access 'https://x/': Could not resolve host: x"),
            FailureKind::Network
        );
        assert_eq!(classify("something odd"), FailureKind::Other);
    }

    #[test]
    fn diverged_push_offers_pull_before_force() {
        let acts = actions_for(FailureKind::Diverged, "push");
        assert_eq!(acts[0], RecoveryAction::Pull);
        assert!(acts.contains(&RecoveryAction::ForcePush));
        assert!(!actions_for(FailureKind::Diverged, "pull").contains(&RecoveryAction::ForcePush));
    }
}
