//! The review half of the pull/merge request page: the Files tab (changed files with +/- counts,
//! viewed marks kept per request, inline diffs), review threads (resolve, reply), file comments
//! and the auto-merge toggle. Every host call runs through [`State::spawn_task`].

use crate::forge_pages::ForgeUi;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lumen_input::KeyInput;
use lumen_integrations::forge::{PrFile, PrThreads, TaskKind, detect_remote, forge_for_cwd};

use super::model::{PrDiff, PrDraft, PrDraftTarget, PrFileView, PrLoad, PrTab};
use crate::State;
use crate::status::StatusMessage;
use lumen_git::diff::{DiffLayout, DiffSource, DiffView};

/// Longest reply or file comment, in characters.
const MAX_DRAFT_CHARS: usize = 4000;
const VIEWED_FILE: &str = "pr-viewed.json";

fn viewed_path(data_dir: &Path) -> PathBuf {
    data_dir.join(VIEWED_FILE)
}

fn read_viewed(data_dir: &Path, key: &str) -> BTreeSet<String> {
    crate::persist::read_capped_at(&viewed_path(data_dir), 4 * 1024 * 1024)
        .ok()
        .and_then(|text| serde_json::from_str::<BTreeMap<String, Vec<String>>>(&text).ok())
        .and_then(|mut map| map.remove(key))
        .map(|paths| paths.into_iter().collect())
        .unwrap_or_default()
}

fn write_viewed(data_dir: &Path, key: &str, viewed: &BTreeSet<String>) -> Result<(), String> {
    let path = viewed_path(data_dir);
    let mut map: BTreeMap<String, Vec<String>> = crate::persist::read_capped_at(&path, 4 << 20)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if viewed.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.to_owned(), viewed.iter().cloned().collect());
    }
    let text = serde_json::to_string_pretty(&map).map_err(|err| err.to_string())?;
    std::fs::create_dir_all(data_dir).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_atomic(&path, text).map_err(|err| err.to_string())
}

/// The viewed-store key of request `number` in the repository at `cwd`.
fn viewed_key(cwd: &Path, number: u64) -> String {
    let repo = detect_remote(cwd).map_or_else(
        || cwd.display().to_string(),
        |remote| format!("{}/{}", remote.host, remote.project_path()),
    );
    format!("{repo}#{number}")
}

impl State {
    /// Read review threads and comment reactions of the open request.
    pub(super) fn load_pr_threads(&mut self) {
        let Some(number) = self.forge.pr_number() else {
            return;
        };
        let generation = self.forge.pr.generation;
        self.forge.pr.threads_load = PrLoad::Loading;
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge threads",
            move || -> Result<PrThreads, String> { forge_for_cwd(&cwd)?.pr_threads(&cwd, number) },
            move |s, result| {
                if s.forge.pr.generation != generation {
                    return;
                }
                match result {
                    Ok(read) => s.forge.apply_pr_threads(read),
                    Err(err) => {
                        s.forge.pr.threads_load =
                            PrLoad::Failed(lumen_i18n::error_text::localize(&err))
                    }
                }
            },
        );
    }

    /// Read the changed files of the open request (and the viewed marks kept for it).
    pub(super) fn load_pr_files(&mut self) {
        let Some(number) = self.forge.pr_number() else {
            return;
        };
        let generation = self.forge.pr.generation;
        self.forge.pr.files.load = PrLoad::Loading;
        let cwd = self.ws.cwd.clone();
        let data_dir = self.host.data_dir.clone();
        self.spawn_task(
            "forge files",
            move || -> Result<(Vec<PrFile>, String, BTreeSet<String>), String> {
                let files = forge_for_cwd(&cwd)?.pr_files(&cwd, number)?;
                let key = viewed_key(&cwd, number);
                let viewed = read_viewed(&data_dir, &key);
                Ok((files, key, viewed))
            },
            move |s, result| {
                if s.forge.pr.generation != generation {
                    return;
                }
                match result {
                    Ok((files, key, viewed)) => s.forge.apply_pr_files(files, key, viewed),
                    Err(err) => {
                        s.forge.pr.files.load =
                            PrLoad::Failed(lumen_i18n::error_text::localize(&err))
                    }
                }
            },
        );
    }

    /// Expand or collapse the diff of file `index`.
    pub fn pr_toggle_file(&mut self, index: usize) {
        self.forge.pr_toggle_file(index)
    }

    /// Mark file `index` viewed or not; a viewed file collapses. Saved off the UI thread.
    pub fn pr_toggle_viewed(&mut self, index: usize) {
        let files = &mut self.forge.pr.files;
        let Some(view) = files.files.get_mut(index) else {
            return;
        };
        let path = view.file.path.clone();
        if files.viewed.remove(&path) {
            view.expanded = true;
        } else {
            files.viewed.insert(path);
            view.expanded = false;
        }
        let key = files.key.clone();
        let viewed = files.viewed.clone();
        let data_dir = self.host.data_dir.clone();
        if key.is_empty() {
            return;
        }
        self.spawn_task(
            "forge viewed",
            move || write_viewed(&data_dir, &key, &viewed),
            |s, result: Result<(), String>| {
                if let Err(err) = result {
                    s.status = StatusMessage::error(err);
                }
            },
        );
    }

    /// Number of files marked viewed.
    pub fn pr_viewed_count(&self) -> usize {
        self.forge.pr_viewed_count()
    }

    /// Show or hide the file tree panel of the Files tab.
    pub fn pr_toggle_file_tree(&mut self) {
        self.forge.pr_toggle_file_tree()
    }

    /// Open and focus the file tree filter.
    pub fn pr_focus_file_filter(&mut self) {
        self.forge.pr_focus_file_filter()
    }

    /// Clear the file tree filter and drop its focus.
    pub fn pr_clear_file_filter(&mut self) {
        self.forge.pr_clear_file_filter()
    }

    /// Collapse or expand a directory row of the file tree.
    pub fn pr_toggle_dir(&mut self, path: &str) {
        self.forge.pr_toggle_dir(path)
    }

    /// Switch the Files tab diff layout; rebuilt diffs follow the choice.
    pub fn pr_set_file_layout(&mut self, layout: DiffLayout) {
        self.forge.pr_set_file_layout(layout)
    }

    /// Collapse or expand every file section while showing the list.
    pub fn pr_toggle_all_files(&mut self) {
        self.forge.pr_toggle_all_files()
    }

    /// Open or close a review thread (resolved ones start closed).
    pub fn pr_toggle_thread(&mut self, id: &str) {
        self.forge.pr_toggle_thread(id)
    }

    /// Whether the thread's comments show: open threads by default, resolved ones when toggled.
    pub fn pr_thread_open(&self, id: &str) -> bool {
        self.forge.pr_thread_open(id)
    }

    /// Resolve or reopen a thread.
    pub fn pr_resolve_thread(&mut self, id: &str) {
        let Some(number) = self.forge.pr_number() else {
            return;
        };
        let Some(thread) = self.forge.pr.threads.iter().find(|t| t.id == id) else {
            return;
        };
        let resolved = !thread.resolved;
        let id = id.to_owned();
        let cwd = self.ws.cwd.clone();
        let task_id = id.clone();
        self.spawn_task(
            "forge thread",
            move || -> Result<(), String> {
                forge_for_cwd(&cwd)?.pr_resolve_thread(&cwd, number, &task_id, resolved)
            },
            move |s, result| match result {
                Ok(()) => {
                    if let Some(thread) = s.forge.pr.threads.iter_mut().find(|t| t.id == id) {
                        thread.resolved = resolved;
                    }
                    s.forge.pr.thread_toggled.remove(&id);
                }
                Err(err) => s.forge.pr.action_error = Some(lumen_i18n::error_text::localize(&err)),
            },
        );
    }

    /// Start typing a reply or file comment (a second press on the same target closes it).
    pub fn pr_open_draft(&mut self, target: PrDraftTarget) {
        self.forge.pr_open_draft(target)
    }

    pub fn pr_cancel_draft(&mut self) {
        self.forge.pr_cancel_draft()
    }

    /// Send the draft.
    pub fn pr_submit_draft(&mut self) {
        let Some(draft) = self.forge.pr.draft.clone() else {
            return;
        };
        let body = draft.text.trim().to_owned();
        let Some(number) = self.forge.pr_number() else {
            return;
        };
        if body.is_empty() || self.forge.pr.action.is_some() {
            return;
        }
        let head = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|d| d.head_oid.clone())
            .unwrap_or_default();
        let generation = self.forge.pr.generation;
        self.forge.pr.action = Some(lumen_i18n::tr("forge.pr.posting"));
        self.forge.pr.action_error = None;
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge review comment",
            move || -> Result<(), String> {
                let forge = forge_for_cwd(&cwd)?;
                match &draft.target {
                    PrDraftTarget::Thread(id) => forge.pr_thread_reply(&cwd, number, id, &body),
                    PrDraftTarget::File(path) => {
                        forge.pr_file_comment(&cwd, number, &head, path, &body)
                    }
                }
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.generation != generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        s.forge.pr.draft = None;
                        s.forge.pr.action_error = None;
                        s.load_pr_threads();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(lumen_i18n::error_text::localize(&err))
                    }
                }
            },
        );
    }

    /// Arm auto-merge with the chosen method, or disarm it when it is armed.
    pub fn pr_toggle_auto_merge(&mut self) {
        let Some(number) = self.forge.pr_number() else {
            return;
        };
        if self.forge.pr.action.is_some() {
            return;
        }
        let enable = self
            .forge
            .pr
            .detail
            .as_ref()
            .is_some_and(|d| d.auto_merge.is_none());
        let method = self.forge.pr.merge_method;
        self.forge.pr.action = Some(lumen_i18n::tr("forge.pr.auto_merge_working"));
        self.forge.pr.action_error = None;
        let cwd = self.ws.cwd.clone();
        let selector = self.forge.pr.selector.clone();
        self.spawn_task(
            "forge auto-merge",
            move || -> Result<String, String> {
                forge_for_cwd(&cwd)?.pr_auto_merge(&cwd, number, enable, method)
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(text) => {
                        s.status = StatusMessage::info(text);
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(lumen_i18n::error_text::localize(&err))
                    }
                }
            },
        );
    }

    /// Typing in a reply or file comment. True when the key was ours.
    pub(crate) fn pr_key(&mut self, key: &KeyInput) -> bool {
        if self.center_tab() != crate::types::CenterTab::PullRequest {
            return false;
        }
        if self.forge.pr.editor.is_some() {
            return self.pr_edit_key(key);
        }
        if self.forge.pr.tab == PrTab::Files
            && self.forge.pr.draft.is_none()
            && self.forge.pr.files.filter_focus
        {
            let files = &mut self.forge.pr.files;
            match key {
                KeyInput::Text(text) => {
                    let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                    if files.query.chars().count() + clean.chars().count() <= 120 {
                        files.query.push_str(&clean);
                    }
                }
                KeyInput::Backspace => {
                    files.query.pop();
                }
                KeyInput::Enter | KeyInput::Newline | KeyInput::Escape => {
                    files.filter_focus = false;
                }
                _ => return false,
            }
            return true;
        }
        let Some(draft) = self.forge.pr.draft.as_mut() else {
            return false;
        };
        match key {
            KeyInput::Text(text) => {
                let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if draft.text.chars().count() + clean.chars().count() <= MAX_DRAFT_CHARS {
                    draft.text.push_str(&clean);
                }
            }
            KeyInput::Backspace => {
                draft.text.pop();
            }
            KeyInput::Enter | KeyInput::Newline => self.pr_submit_draft(),
            KeyInput::Escape => self.forge.pr.draft = None,
            _ => return false,
        }
        true
    }

    /// Selecting the Files tab loads the files once.
    pub(super) fn pr_tab_entered(&mut self, tab: PrTab) {
        if tab == PrTab::Files
            && matches!(self.forge.pr.files.load, PrLoad::Idle | PrLoad::Failed(_))
        {
            self.load_pr_files();
        }
    }
}

fn build_diff(file: &PrFile, base: &str, layout: DiffLayout) -> PrDiff {
    let old = (!file.old_path.is_empty()).then_some(file.old_path.as_str());
    PrDiff(DiffView::from_patch(
        &file.path,
        old,
        DiffSource::Branch(base.to_owned()),
        layout,
        file.patch.clone(),
    ))
}

impl ForgeUi {
    fn pr_number(&self) -> Option<u64> {
        self.pr
            .detail
            .as_ref()
            .map(|d| d.pr.number)
            .filter(|n| *n > 0 && self.pr.kind == TaskKind::PullRequest)
    }

    fn apply_pr_threads(&mut self, read: PrThreads) {
        let pr = &mut self.pr;
        if let Some(detail) = pr.detail.as_mut() {
            for comment in &mut detail.comments {
                if let Some((_, reactions)) = read
                    .comment_reactions
                    .iter()
                    .find(|(url, _)| *url == comment.url)
                {
                    comment.reactions.clone_from(reactions);
                }
            }
            if detail.head_oid.is_empty() {
                detail.head_oid = read.head_oid;
            }
        }
        pr.threads = read.threads;
        pr.threads_load = PrLoad::Ready;
        self.merge_pr_reactions();
    }

    fn apply_pr_files(&mut self, files: Vec<PrFile>, key: String, viewed: BTreeSet<String>) {
        let base = self
            .pr
            .detail
            .as_ref()
            .map(|d| d.pr.base_ref.clone())
            .unwrap_or_default();
        let state = &mut self.pr.files;
        // A refresh of the same PR keeps the user's view choices (layout, filter, collapsed dirs,
        // expanded files); switching PRs starts from the defaults.
        let same_pr = !state.key.is_empty() && state.key == key;
        let previous_expanded: BTreeSet<String> = if same_pr {
            state
                .files
                .iter()
                .filter(|f| f.expanded)
                .map(|f| f.file.path.clone())
                .collect()
        } else {
            state.layout = DiffLayout::Inline;
            state.query.clear();
            state.filter_focus = false;
            state.tree_collapsed = false;
            state.collapsed_dirs.clear();
            BTreeSet::new()
        };
        state.key = key;
        // A file changed since it was viewed shows up again: keep marks of paths still listed.
        state.viewed = viewed
            .into_iter()
            .filter(|path| files.iter().any(|f| f.path == *path))
            .collect();
        state.files = files
            .into_iter()
            .enumerate()
            .map(|(index, file)| {
                let expanded = if same_pr {
                    previous_expanded.contains(&file.path) && !state.viewed.contains(&file.path)
                } else {
                    index < 3 && !state.viewed.contains(&file.path)
                };
                let diff = expanded.then(|| build_diff(&file, &base, state.layout));
                PrFileView {
                    file,
                    diff,
                    expanded,
                }
            })
            .collect();
        state.load = PrLoad::Ready;
    }

    /// Expand or collapse the diff of file `index`.
    pub(crate) fn pr_toggle_file(&mut self, index: usize) {
        let base = self
            .pr
            .detail
            .as_ref()
            .map(|d| d.pr.base_ref.clone())
            .unwrap_or_default();
        let layout = self.pr.files.layout;
        let Some(view) = self.pr.files.files.get_mut(index) else {
            return;
        };
        view.expanded = !view.expanded;
        if view.expanded && view.diff.is_none() {
            view.diff = Some(build_diff(&view.file, &base, layout));
        }
    }

    /// Number of files marked viewed.
    pub(crate) fn pr_viewed_count(&self) -> usize {
        let files = &self.pr.files;
        files
            .files
            .iter()
            .filter(|f| files.viewed.contains(&f.file.path))
            .count()
    }

    /// Show or hide the file tree panel of the Files tab.
    pub(crate) fn pr_toggle_file_tree(&mut self) {
        self.pr.files.tree_collapsed = !self.pr.files.tree_collapsed;
    }

    /// Open and focus the file tree filter.
    pub(crate) fn pr_focus_file_filter(&mut self) {
        self.pr.files.filter_focus = true;
    }

    /// Clear the file tree filter and drop its focus.
    pub(crate) fn pr_clear_file_filter(&mut self) {
        self.pr.files.query.clear();
        self.pr.files.filter_focus = false;
    }

    /// Collapse or expand a directory row of the file tree.
    pub(crate) fn pr_toggle_dir(&mut self, path: &str) {
        let dirs = &mut self.pr.files.collapsed_dirs;
        if !dirs.remove(path) {
            dirs.insert(path.to_owned());
        }
    }

    /// Switch the Files tab diff layout; rebuilt diffs follow the choice.
    pub(crate) fn pr_set_file_layout(&mut self, layout: DiffLayout) {
        let base = self
            .pr
            .detail
            .as_ref()
            .map(|d| d.pr.base_ref.clone())
            .unwrap_or_default();
        let files = &mut self.pr.files;
        if files.layout == layout {
            return;
        }
        files.layout = layout;
        for view in &mut files.files {
            if view.expanded {
                view.diff = Some(build_diff(&view.file, &base, layout));
            }
        }
    }

    /// Collapse or expand every file section while showing the list.
    pub(crate) fn pr_toggle_all_files(&mut self) {
        let base = self
            .pr
            .detail
            .as_ref()
            .map(|d| d.pr.base_ref.clone())
            .unwrap_or_default();
        let files = &mut self.pr.files;
        let layout = files.layout;
        let any_open = files.files.iter().any(|f| f.expanded);
        for view in &mut files.files {
            view.expanded = !any_open && !files.viewed.contains(&view.file.path);
            if view.expanded && view.diff.is_none() {
                view.diff = Some(build_diff(&view.file, &base, layout));
            }
        }
    }

    /// Open or close a review thread (resolved ones start closed).
    pub(crate) fn pr_toggle_thread(&mut self, id: &str) {
        let toggled = &mut self.pr.thread_toggled;
        if !toggled.remove(id) {
            toggled.insert(id.to_owned());
        }
    }

    /// Whether the thread's comments show: open threads by default, resolved ones when toggled.
    pub(crate) fn pr_thread_open(&self, id: &str) -> bool {
        let resolved = self
            .pr
            .threads
            .iter()
            .find(|t| t.id == id)
            .is_some_and(|t| t.resolved);
        resolved == self.pr.thread_toggled.contains(id)
    }

    /// Start typing a reply or file comment (a second press on the same target closes it).
    pub(crate) fn pr_open_draft(&mut self, target: PrDraftTarget) {
        if self.pr.draft.as_ref().is_some_and(|d| d.target == target) {
            self.pr.draft = None;
            return;
        }
        self.pr.draft = Some(PrDraft {
            target,
            text: String::new(),
        });
    }

    pub(crate) fn pr_cancel_draft(&mut self) {
        self.pr.draft = None;
    }
}
