use super::*;

impl State {
    /// The conflict view open in the Source Control tab.
    pub fn conflict(&self) -> Option<&ConflictView> {
        self.scm.conflict.as_ref()
    }

    /// Open the markers-aware conflict view of `path`.
    pub(crate) fn open_conflict(&mut self, path: &str) {
        self.scm.menu = None;
        self.scm.confirm = None;
        self.scm.diff = None;
        self.scm.conflict = Some(ConflictView::new(path));
        if self.editor_in_centre() {
            self.show_diff_centre();
        } else {
            self.reveal_inspector();
        }
        self.set_focus(FocusArea::Viewer);
        self.reload_conflict();
    }

    /// Read the open conflict file again.
    pub(crate) fn reload_conflict(&mut self) {
        if self.scm.pinned {
            return;
        }
        let root = self.scm_root();
        let Some(view) = self.scm.conflict.as_mut() else {
            return;
        };
        let path = root.join(&view.path);
        view.load = ConflictLoad::Loading;
        view.job = Some(lumen_git::conflict::ConflictJob {
            job: Job::spawn(lumen_i18n::inherit(move || {
                std::fs::read_to_string(&path)
                    .map_err(|e| ConflictError::Read(path.clone(), e.to_string()))
                    .map(|content| lumen_git::conflict::parse_conflict_markers(&content))
            })),
        });
    }

    pub fn close_conflict(&mut self) {
        self.scm.conflict = None;
    }

    /// Paths of every conflicted file of the repository, in list order.
    pub fn conflict_paths(&self) -> Vec<String> {
        self.scm_snapshot()
            .map(|snapshot| {
                snapshot
                    .entries
                    .iter()
                    .filter(|entry| entry.area == ScmArea::Conflicts)
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Move the conflict view to the next (`forward`) or previous conflicted file.
    pub fn conflict_step(&mut self, forward: bool) {
        let Some(current) = self.scm.conflict.as_ref().map(|view| view.path.clone()) else {
            return;
        };
        let list = self.conflict_paths();
        if list.len() < 2 {
            return;
        }
        let index = list.iter().position(|path| *path == current).unwrap_or(0);
        let next = if forward {
            (index + 1) % list.len()
        } else {
            (index + list.len() - 1) % list.len()
        };
        self.open_conflict(&list[next]);
    }

    /// Accept `choice` for one conflict block; when the last block goes the file is staged.
    pub fn conflict_accept(&mut self, block: usize, choice: ConflictChoice) {
        let Some(view) = self.scm.conflict.as_ref() else {
            return;
        };
        if view.resolving || view.load != ConflictLoad::Ready {
            return;
        }
        let path = self.scm_root().join(&view.path);
        let rel = view.path.clone();
        let seen = view.blocks.get(block).cloned();
        if let Some(view) = self.scm.conflict.as_mut() {
            view.resolving = true;
        }
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.resolve_conflict_in", &[("rel", &rel)]),
            move || ConflictView::resolve(&path, block, choice, seen.as_ref()),
            move |s, result| {
                if let Some(view) = s.scm.conflict.as_mut() {
                    view.resolving = false;
                }
                match result {
                    Err(err) => {
                        let message = err.to_string();
                        if let Some(view) = s.scm.conflict.as_mut() {
                            view.load = ConflictLoad::Failed(message.clone());
                        }
                        s.status = StatusMessage::error(message.clone());
                        s.scm.notice = Some(crate::git::scm::ScmNotice {
                            kind: crate::git::scm::NoticeKind::Error,
                            text: message,
                        });
                        if matches!(err, ConflictError::Gone) {
                            s.reload_conflict();
                        }
                    }
                    Ok(parsed) => {
                        let resolved = parsed.blocks.is_empty();
                        if let Some(view) = s.scm.conflict.as_mut() {
                            view.install(parsed);
                            view.load = if resolved {
                                ConflictLoad::Resolved
                            } else {
                                ConflictLoad::Ready
                            };
                        }
                        if resolved {
                            s.scm_stage(&rel);
                            s.status = StatusMessage::success(lumen_i18n::tr_args(
                                "state.msg.resolved_rel_and_staged_it",
                                &[("rel", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&rel)))],
                            ));
                        } else {
                            s.status = StatusMessage::info(lumen_i18n::tr_args(
                                "state.msg.resolved_one_conflict_in_rel",
                                &[("rel", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&rel)))],
                            ));
                        }
                    }
                }
            },
        );
    }

    /// Stage the file of the open conflict view.
    pub fn conflict_stage_file(&mut self) {
        let Some(path) = self.scm.conflict.as_ref().map(|v| v.path.clone()) else {
            return;
        };
        self.scm_stage(&path);
        if let Some(view) = self.scm.conflict.as_mut() {
            view.load = ConflictLoad::Resolved;
        }
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.staged_path",
            &[(
                "path",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
            )],
        ));
    }

    pub(super) fn poll_conflict_job(&mut self) -> bool {
        let Some(view) = self.scm.conflict.as_mut() else {
            return false;
        };
        let Some(running) = view.job.take() else {
            return false;
        };
        match running.job.poll() {
            JobPoll::Pending => {
                view.job = Some(running);
                false
            }
            JobPoll::Lost => {
                view.load = ConflictLoad::Failed(lumen_i18n::tr(
                    "korean.msg.the_file_read_stopped_unexpectedly",
                ));
                true
            }
            JobPoll::Done(result) => {
                match result {
                    Ok(parsed) => {
                        view.install(parsed);
                        view.load = ConflictLoad::Ready;
                    }
                    Err(err) => {
                        view.load =
                            ConflictLoad::Failed(lumen_i18n::error_text::localize(&err.to_string()))
                    }
                }
                true
            }
        }
    }
}
