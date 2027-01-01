use super::*;
use crate::git::secrets::{Accepted, StopKind, Warnings};
use lumen_git::Blocked;
use std::sync::atomic::Ordering;

impl State {
    /// Queue `op` and start it when nothing else runs.
    pub(crate) fn scm_queue(&mut self, op: ScmOp) {
        self.scm.notice = None;
        self.scm.ops.waiting.push_back(op);
        self.scm_start_next();
    }

    pub(super) fn scm_start_next(&mut self) {
        if self.scm.ops.running {
            return;
        }
        let Some(op) = self.scm.ops.waiting.pop_front() else {
            return;
        };
        self.scm.ops.running = true;
        self.scm.busy = Some(op.busy);
        let root = self.scm_root();
        let data_dir = self.host.data_dir.clone();
        let cancel = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        self.scm.ops.cancel = op.can_cancel().then(|| std::sync::Arc::clone(&cancel));
        self.spawn_task(
            op.label.clone(),
            move || {
                let result = run_steps(
                    &root,
                    &op.steps,
                    op.timeout,
                    &op.accepted,
                    &cancel,
                    &data_dir,
                );
                (op, result)
            },
            |s, (op, result)| s.scm_op_finished(op, result),
        );
    }

    /// Stop the running commit, merge, rebase, stash or cherry-pick, its hooks first.
    /// False when nothing that can be stopped runs.
    pub fn scm_cancel_running(&mut self) -> bool {
        let Some(cancel) = &self.scm.ops.cancel else {
            return false;
        };
        cancel.store(true, Ordering::SeqCst);
        // What was queued behind it was meant to follow a success.
        self.scm.ops.waiting.clear();
        true
    }

    pub(super) fn scm_op_finished(
        &mut self,
        op: ScmOp,
        result: Result<(String, Warnings), GitError>,
    ) {
        self.scm.ops.running = false;
        self.scm.ops.cancel = None;
        self.scm.busy = None;
        let current = self.task_workspace_is_current();
        match result {
            Ok((text, warnings)) => {
                if current {
                    self.scm.depth.recovery = None;
                    self.scm_apply_effect(op.effect, &text);
                    let mut shown = if op.done.is_empty() {
                        headline(&text)
                    } else {
                        op.done
                    };
                    if let Some(warning) = warnings.text() {
                        shown = format!("{shown} {warning}");
                    }
                    self.scm.notice = (!shown.is_empty()).then(|| ScmNotice {
                        kind: NoticeKind::Info,
                        text: shown.clone(),
                    });
                    self.status = StatusMessage::success(shown);
                }
            }
            Err(GitError::Secrets(blocked)) => {
                if current {
                    self.scm_stopped_for_secrets(op, *blocked);
                }
            }
            Err(err) => {
                if current {
                    let said = err.to_string();
                    let what = match op.busy {
                        ScmBusy::Commit => lumen_i18n::tr("state.msg.commit"),
                        ScmBusy::Push => lumen_i18n::tr("state.msg.push"),
                        ScmBusy::Pull => lumen_i18n::tr("state.msg.pull"),
                        ScmBusy::Sync => lumen_i18n::tr("inspector.tabs.sync"),
                        ScmBusy::Fetch => lumen_i18n::tr("newws.fetch"),
                        ScmBusy::Stage => lumen_i18n::tr("settings.git"),
                    };
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.what_failed_arg0",
                        &[
                            (
                                "what",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&what)),
                            ),
                            (
                                "arg0",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(headline(&said)))),
                            ),
                        ],
                    ));
                    self.scm_depth_after_failure(&said);
                    self.scm_set_recovery(op.busy, &said);
                    self.scm.notice = Some(ScmNotice {
                        kind: NoticeKind::Error,
                        text: said,
                    });
                }
            }
        }
        if current {
            self.scm_refresh_now();
            if self.scm.depth.view != lumen_git::scm::history::ScmView::Changes {
                self.scm_depth_refresh();
            } else if !self.scm.depth.commits.is_empty() {
                self.scm_history_refresh();
            }
        }
        self.scm_start_next();
    }

    /// Ask about the findings; going on runs the operation again from the stopped step.
    fn scm_stopped_for_secrets(&mut self, mut op: ScmOp, blocked: Blocked) {
        let committed = op.steps[..blocked.step]
            .iter()
            .any(|s| matches!(&s.kind, StepKind::Git(a) if a.iter().any(|w| w == "commit")));
        if committed && op.effect == Effect::Committed {
            self.scm_apply_effect(op.effect, "");
            op.effect = Effect::None;
        }
        op.steps.drain(..blocked.step);
        let text = GitError::Secrets(Box::new(blocked.clone())).to_string();
        self.status = StatusMessage::error(text.clone());
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Error,
            text,
        });
        let push = blocked.push;
        let kind = if push {
            StopKind::Push
        } else {
            StopKind::Commit
        };
        self.open_secret_stop(kind, blocked.leaks, move |s, leaks| {
            op.accepted = Accepted { push, leaks };
            s.scm_queue(op);
        });
    }

    pub(super) fn scm_apply_effect(&mut self, effect: Effect, output: &str) {
        match effect {
            Effect::None => {}
            Effect::Committed => {
                self.scm.message.set_text("");
                self.scm.message.clear_history();
                self.scm.amending = false;
            }
            Effect::ReloadDiff => self.reload_diff(),
            Effect::LoadMessage => {
                self.scm.message.set_text(output.trim_end());
                self.scm.amending = true;
            }
            Effect::RestoreMessage => {
                self.scm.message.set_text(output.trim_end());
                self.scm.amending = false;
            }
        }
    }

    pub(super) fn scm_timeout(&self) -> Duration {
        self.ws.shell_timeout
    }

    pub(super) fn scm_op(
        &self,
        busy: ScmBusy,
        label: &str,
        steps: Vec<Step>,
        done: &str,
        effect: Effect,
    ) -> ScmOp {
        let remote = matches!(busy, ScmBusy::Push | ScmBusy::Pull | ScmBusy::Sync | ScmBusy::Fetch)
            || steps.iter().any(|s| {
                matches!(&s.kind, StepKind::Git(a) if a.first().is_some_and(|c| c == "push" || c == "pull"))
            });
        ScmOp {
            busy,
            label: label.to_owned(),
            steps,
            timeout: if remote {
                remote_timeout(self.scm_timeout())
            } else {
                self.scm_timeout()
            },
            done: done.to_owned(),
            effect,
            accepted: Accepted::default(),
        }
    }
}
