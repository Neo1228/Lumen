use super::*;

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
        let steps = op.steps.clone();
        let timeout = op.timeout;
        let effect = op.effect;
        let done_text = op.done.clone();
        let busy = op.busy;
        self.spawn_task(
            op.label,
            move || run_steps(&root, &steps, timeout),
            move |s, result| s.scm_op_finished(busy, effect, &done_text, result),
        );
    }

    pub(super) fn scm_op_finished(
        &mut self,
        busy: ScmBusy,
        effect: Effect,
        done: &str,
        result: Result<String, GitError>,
    ) {
        self.scm.ops.running = false;
        self.scm.busy = None;
        let current = self.task_workspace_is_current();
        match result {
            Ok(text) => {
                if current {
                    self.scm.depth.recovery = None;
                    self.scm_apply_effect(effect, &text);
                    let shown = if done.is_empty() {
                        headline(&text)
                    } else {
                        done.to_owned()
                    };
                    self.scm.notice = (!shown.is_empty()).then(|| ScmNotice {
                        kind: NoticeKind::Info,
                        text: shown.clone(),
                    });
                    self.status = StatusMessage::success(shown);
                }
            }
            Err(err) => {
                if current {
                    let said = err.to_string();
                    let what = match busy {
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
                    self.scm_set_recovery(busy, &said);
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
        }
    }
}
