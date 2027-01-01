use super::*;

impl State {
    /// Open the diff of a panel row. Conflicts open the markers-aware conflict view.
    pub fn scm_open_entry(&mut self, entry: &ScmEntry) {
        if entry.area == ScmArea::Conflicts {
            self.open_conflict(&entry.path);
            return;
        }
        if entry.area == ScmArea::Branch && *self.scm_scope() == ChangeScope::LastTurn {
            match self.last_changed_turn().map(|turn| turn.id) {
                Some(turn_id) => {
                    self.open_turn_diff(turn_id, &entry.path);
                }
                None => self.status = StatusMessage::info(lumen_i18n::tr("git.scope.no_turn_diff")),
            }
            return;
        }
        let source = match entry.area {
            ScmArea::Staged => DiffSource::Staged,
            ScmArea::Untracked => DiffSource::Untracked,
            ScmArea::Branch => self.scm_scope_diff_source().unwrap_or_else(|| {
                DiffSource::Branch(
                    self.scm
                        .compare
                        .as_ref()
                        .map(|c| c.base.clone())
                        .unwrap_or_default(),
                )
            }),
            _ => DiffSource::Unstaged,
        };
        self.open_diff_for(&entry.path, entry.old_path.as_deref(), source, None);
    }

    /// The diff of one file as checkpoint turn `turn_id` changed it; it outlives a commit.
    pub(crate) fn open_turn_diff(&mut self, turn_id: u64, path: &str) -> bool {
        let Some((before, after)) = self.turn_file_texts(turn_id, path) else {
            self.status = StatusMessage::info(lumen_i18n::tr("git.scope.no_turn_diff"));
            return false;
        };
        let text = CompareText {
            disk: before,
            buffer: after,
        };
        self.open_diff_for(path, None, DiffSource::Turn(Arc::new(text)), None);
        true
    }

    /// Open the diff of `path` (a note's `reveal` brings that note into view).
    pub(crate) fn open_diff_for(
        &mut self,
        path: &str,
        old_path: Option<&str>,
        source: DiffSource,
        reveal: Option<u64>,
    ) {
        self.scm.menu = None;
        self.scm.confirm = None;
        let layout = self
            .scm
            .diff
            .as_ref()
            .map_or_else(|| self.default_diff_layout(), |d| d.layout);
        let ignore_ws = self.scm.diff.as_ref().is_some_and(|d| d.ignore_ws);
        let author_filter = self
            .scm
            .diff
            .as_ref()
            .map(|d| d.author_filter)
            .unwrap_or_default();
        let mut view = DiffView::new(path, old_path, source, layout);
        view.author_filter = author_filter;
        view.wrap = self.app.settings_ui.prefs.diff_wrap_lines;
        view.full_file = self.app.settings_ui.prefs.diff_collapse_unchanged
            && !matches!(view.source, DiffSource::All(_));
        view.ignore_ws = ignore_ws;
        view.reveal_note = reveal;
        self.scm.conflict = None;
        self.scm.diff = Some(view);
        if self.editor_in_centre() {
            self.show_diff_centre();
        } else {
            self.reveal_inspector();
        }
        self.set_focus(FocusArea::Viewer);
        self.reload_diff();
    }

    /// Read the open diff again (after a change to its file); the rows stay until it arrives.
    pub(crate) fn reload_diff(&mut self) {
        let root = self.scm_root();
        let timeout = self.ws.shell_timeout;
        let tracker = self.authorship_tracker();
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        if self.scm.pinned {
            return;
        }
        let (source, path, old, full_file, ignore_ws) = (
            diff.source.clone(),
            diff.path.clone(),
            diff.old_path.clone(),
            diff.full_file,
            diff.ignore_ws,
        );
        diff.job = Some(DiffJob {
            job: Job::spawn(lumen_i18n::inherit(move || {
                // Asked first: what is read after it is at most more filtered than it says.
                let unfiltered = matches!(source, DiffSource::Unstaged | DiffSource::Untracked)
                    && lumen_common::proc::is_read_unfiltered(&root, &path);
                let mut parsed = if let DiffSource::All(scope) = &source {
                    lumen_git::diff::read_all(&root, scope, ignore_ws, timeout)?
                } else {
                    parse_diff(read_diff(
                        &root,
                        &source,
                        &path,
                        old.as_deref(),
                        full_file,
                        ignore_ws,
                        timeout,
                    )?)
                };
                parsed.unfiltered = unfiltered;
                if let Some(tracker) = tracker {
                    lumen_git::authorship::annotate(
                        &tracker,
                        &root,
                        &source,
                        &path,
                        old.as_deref(),
                        timeout,
                        &mut parsed,
                    );
                }
                Ok(parsed)
            })),
        });
    }

    pub(super) fn poll_diff_job(&mut self) -> bool {
        let Some(diff) = self.scm.diff.as_mut() else {
            return false;
        };
        let Some(running) = diff.job.take() else {
            return false;
        };
        match running.job.poll() {
            JobPoll::Pending => {
                diff.job = Some(running);
                false
            }
            JobPoll::Lost => {
                diff.load = DiffLoad::Failed(lumen_i18n::tr(
                    "korean.msg.the_git_read_stopped_unexpectedly",
                ));
                true
            }
            JobPoll::Done(result) => {
                self.apply_diff(result);
                true
            }
        }
    }

    pub(super) fn apply_diff(&mut self, result: Result<ParsedDiff, GitError>) {
        let image_path = self.scm.diff.as_ref().map(|diff| diff.path.clone());
        let image_diff = image_path.as_deref().and_then(|path| {
            let lower = path.to_ascii_lowercase();
            let is_image = lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".gif")
                || lower.ends_with(".webp");
            is_image.then(|| self.load_image_diff(path))
        });
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        match result {
            Err(err) => {
                diff.load = DiffLoad::Failed(lumen_i18n::error_text::localize(&err.to_string()))
            }
            Ok(parsed) => {
                diff.summary = parsed.summary;
                diff.header = parsed.header;
                diff.raw = parsed.raw;
                diff.lines = parsed.lines;
                diff.hunks = parsed.hunks;
                diff.truncated = parsed.truncated;
                diff.unfiltered = parsed.unfiltered;
                if diff.unfiltered {
                    diff.summary.push(lumen_i18n::tr("git.filter.whole_file"));
                }
                diff.files = parsed.files;
                diff.authors = parsed.authors;
                if diff.authors.is_empty() {
                    diff.author_filter = lumen_git::authorship::AuthorFilter::All;
                }
                diff.image = if parsed.binary { image_diff } else { None };
                diff.load = if parsed.binary {
                    DiffLoad::Binary
                } else if diff.hunks.is_empty() && diff.files.is_empty() {
                    DiffLoad::Empty
                } else {
                    DiffLoad::Ready
                };
                // A line the draft or the selection pointed at may have moved.
                if diff.draft.is_some_and(|d| d.line >= diff.lines.len()) {
                    diff.draft = None;
                }
                diff.selected = diff.selected.filter(|l| *l < diff.lines.len());
            }
        }
        self.diff_rebuild();
    }

    /// Load before (HEAD) and after (working tree) image pixels for a binary image diff.
    pub(super) fn load_image_diff(&self, path: &str) -> lumen_git::diff::ImageDiff {
        let root = self.ws.cwd.clone();
        let after_bytes = std::fs::read(root.join(path)).ok();
        let before_bytes = lumen_workspace::worktree_scan::head_file_bytes(&root, path);
        match lumen_editor::image_compare::decode_pair(
            before_bytes.as_deref(),
            after_bytes.as_deref(),
        ) {
            Ok((before, after)) => lumen_git::diff::ImageDiff {
                mode: lumen_editor::image_compare::CompareMode::SideBySide,
                before,
                after,
                error: None,
            },
            Err(err) => lumen_git::diff::ImageDiff {
                mode: lumen_editor::image_compare::CompareMode::SideBySide,
                before: None,
                after: None,
                error: Some(lumen_i18n::error_text::localize(&err.to_string())),
            },
        }
    }
}
