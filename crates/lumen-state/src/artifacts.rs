//! Artifacts: files the agent created or changed, collected from the edit tool events recorded in
//! session transcripts, with a bounded preview, copy and open/reveal actions.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::State;
use crate::model::{Session, ToolNote};
use crate::status::StatusMessage;
use crate::types::{FocusArea, PickerKind};

/// One edited file in a session.
#[derive(Clone, Debug, PartialEq)]
pub struct Artifact {
    pub session_id: String,
    pub session_title: String,
    /// Path as the tool event wrote it.
    pub path: String,
    /// Absolute path resolved against the session workspace (or the current workspace).
    pub abs_path: PathBuf,
    pub action: &'static str,
    pub tool: String,
    pub status: String,
    pub updated: u64,
}

/// Bounded text preview of the selected artifact.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArtifactPreview {
    pub path: String,
    pub text: String,
    pub lines: usize,
    pub bytes: u64,
    pub truncated: bool,
    pub binary: bool,
    pub error: Option<String>,
}

/// Action filter chips on the Artifacts page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArtifactActionFilter {
    #[default]
    All,
    Created,
    Edited,
    Written,
}

impl ArtifactActionFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Created, Self::Edited, Self::Written];

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Created => "created",
            Self::Edited => "edited",
            Self::Written => "written",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Created => "Created",
            Self::Edited => "Edited",
            Self::Written => "Written",
        }
    }

    pub(crate) fn matches(self, action: &str) -> bool {
        match self {
            Self::All => true,
            other => other.label() == action,
        }
    }
}

/// Most artifact rows the page paints (the selection bar covers only visible rows).
pub const ARTIFACTS_SHOWN: usize = 60;

#[derive(Debug, Default)]
pub(crate) struct ArtifactsState {
    entries: Vec<Artifact>,
    loaded: bool,
    pub(crate) filter_session: Option<String>,
    pub(crate) action_filter: ArtifactActionFilter,
    pub(crate) query: lumen_core::textfield::TextField,
    pub(crate) checked: HashSet<String>,
    /// Last toggled visible row, for Shift-click range selection.
    pub(crate) checked_anchor: Option<usize>,
    pub(crate) selected: usize,
    pub(crate) preview: Option<ArtifactPreview>,
}

/// Extract edited paths from one tool note as `(path, action)`.
pub(crate) fn edit_paths(note: &ToolNote) -> Vec<(String, &'static str)> {
    let name = note.name.as_str();
    let detail = note.detail.as_str();
    match name {
        "write_file" | "create_file" => {
            let rest = detail
                .strip_prefix("write_file ")
                .or_else(|| detail.strip_prefix("create_file "))
                .unwrap_or(detail);
            let path = strip_byte_suffix(rest);
            let action = if name == "create_file" {
                "Created"
            } else {
                "Written"
            };
            one(path, action)
        }
        "replace_in_file" | "edit_file" => {
            let rest = detail
                .strip_prefix("replace_in_file ")
                .or_else(|| detail.strip_prefix("edit_file "))
                .unwrap_or(detail);
            let path = rest.lines().next().unwrap_or(rest).trim();
            one(path, "Edited")
        }
        "file_change" => {
            let mut out = Vec::new();
            for item in detail.split(", ") {
                let item = item.trim();
                let Some((kind, path)) = item.split_once(' ') else {
                    continue;
                };
                let path = path.trim();
                if path.is_empty() || path == "?" {
                    continue;
                }
                let action = match kind.trim() {
                    "create" | "add" => "Created",
                    "delete" | "remove" => continue,
                    _ => "Edited",
                };
                out.push((path.to_owned(), action));
            }
            out
        }
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let action = if name == "Write" { "Written" } else { "Edited" };
            json_paths(detail)
                .into_iter()
                .map(|path| (path, action))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn one(path: &str, action: &'static str) -> Vec<(String, &'static str)> {
    let path = clean_path(path);
    if path.is_empty() {
        Vec::new()
    } else {
        vec![(path, action)]
    }
}

/// `"src/main.rs (123 bytes)"` → `"src/main.rs"`.
fn strip_byte_suffix(raw: &str) -> &str {
    let rest = raw.trim();
    if let Some(open) = rest.rfind(" (")
        && rest.ends_with(" bytes)")
    {
        let count = &rest[open + 2..rest.len() - " bytes)".len()];
        if !count.is_empty() && count.chars().all(|ch| ch.is_ascii_digit()) {
            return rest[..open].trim();
        }
    }
    rest.lines().next().unwrap_or(rest).trim()
}

fn clean_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(['"', '\'', '`']);
    if trimmed.is_empty() || trimmed == "(missing path)" || trimmed == "?" {
        String::new()
    } else {
        trimmed.to_owned()
    }
}

/// Pull `file_path`/`path` from a tool detail holding a JSON object (possibly truncated).
fn json_paths(detail: &str) -> Vec<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(detail) {
        for key in ["file_path", "path"] {
            if let Some(path) = value.get(key).and_then(serde_json::Value::as_str) {
                let path = clean_path(path);
                if !path.is_empty() {
                    return vec![path];
                }
            }
        }
        return Vec::new();
    }
    for key in ["\"file_path\":\"", "\"path\":\""] {
        if let Some(at) = detail.find(key) {
            let rest = &detail[at + key.len()..];
            if let Some(end) = rest.find('"') {
                let path = clean_path(&rest[..end]);
                if !path.is_empty() {
                    return vec![path];
                }
            }
        }
    }
    Vec::new()
}

fn status_succeeded(note: &ToolNote) -> bool {
    match note.state() {
        lumen_common::ToolStatus::Done => true,
        lumen_common::ToolStatus::Other => note.status.eq_ignore_ascii_case("done"),
        lumen_common::ToolStatus::Running
        | lumen_common::ToolStatus::Error
        | lumen_common::ToolStatus::Denied => false,
    }
}

fn resolve_path(raw: &str, workspace: Option<&str>, cwd: &Path) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    if let Some(workspace) = workspace.map(str::trim).filter(|w| !w.is_empty()) {
        let base = Path::new(workspace);
        if base.is_absolute() && base.is_dir() {
            return base.join(path);
        }
    }
    cwd.join(path)
}

fn session_artifacts(
    session: &Session,
    workspace: Option<&str>,
    cwd: &Path,
    out: &mut Vec<Artifact>,
    limit: usize,
) {
    let mut seen: Vec<(String, usize)> = Vec::new();
    for msg in &session.messages {
        for note in &msg.tools {
            if !status_succeeded(note) {
                continue;
            }
            for (raw, action) in edit_paths(note) {
                let abs_path = resolve_path(&raw, workspace, cwd);
                let key = abs_path.to_string_lossy().into_owned();
                if let Some((_, index)) = seen.iter().find(|(seen_key, _)| *seen_key == key) {
                    if let Some(existing) = out.get_mut(*index) {
                        existing.action = action;
                        existing.tool.clone_from(&note.name);
                        existing.status.clone_from(&note.status);
                        existing.updated = session.updated;
                    }
                    continue;
                }
                let index = out.len();
                out.push(Artifact {
                    session_id: session.id.clone(),
                    session_title: session.title.clone(),
                    path: raw,
                    abs_path,
                    action,
                    tool: note.name.clone(),
                    status: note.status.clone(),
                    updated: session.updated,
                });
                seen.push((key, index));
                if out.len() >= limit {
                    return;
                }
            }
        }
    }
}

fn read_preview(artifact: &Artifact, max_bytes: u64) -> ArtifactPreview {
    let mut preview = ArtifactPreview {
        path: artifact.path.clone(),
        ..ArtifactPreview::default()
    };
    let meta = match fs::metadata(&artifact.abs_path) {
        Ok(meta) => meta,
        Err(err) => {
            preview.error = Some(crate::i18n::tr_args(
                "state.msg.file_is_not_readable_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return preview;
        }
    };
    preview.bytes = meta.len();
    if !meta.is_file() {
        preview.error = Some(crate::i18n::tr("state.msg.not_a_regular_file"));
        return preview;
    }
    let mut bytes = Vec::new();
    match fs::File::open(&artifact.abs_path)
        .and_then(|file| file.take(max_bytes).read_to_end(&mut bytes))
    {
        Ok(_) => {}
        Err(err) => {
            preview.error = Some(crate::i18n::tr_args(
                "state.msg.read_failed_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return preview;
        }
    }
    preview.truncated = meta.len() > bytes.len() as u64;
    if bytes.contains(&0) {
        preview.binary = true;
        return preview;
    }
    preview.text = String::from_utf8_lossy(&bytes).into_owned();
    preview.lines = preview.text.lines().count().max(1);
    preview
}

impl State {
    /// Rebuild the artifact list from every session transcript. Newest sessions first.
    pub fn artifacts_refresh(&mut self) {
        self.history_refresh();
        let mut sessions: Vec<&Session> = self.sessions.iter().collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
        let mut out: Vec<Artifact> = Vec::new();
        let limit = self.settings_ui.workflow().artifact_limit();
        for session in sessions {
            if out.len() >= limit {
                break;
            }
            let workspace = self.history_session_workspace(&session.id);
            session_artifacts(session, workspace.as_deref(), &self.cwd, &mut out, limit);
        }
        self.pages.artifacts.entries = out;
        self.pages.artifacts.loaded = true;
        self.pages.artifacts.selected = 0;
        self.artifacts_prune_checked();
        self.artifacts_reload_preview();
    }

    fn artifacts_reload_preview(&mut self) {
        let entry = self.selected_artifact();
        let max = self.settings_ui.workflow().artifact_preview_bytes();
        self.pages.artifacts.preview = entry.map(|artifact| read_preview(&artifact, max));
    }

    fn artifacts_ensure_loaded(&mut self) {
        if !self.pages.artifacts.loaded {
            self.artifacts_refresh();
        }
    }

    /// Artifacts matching the active session, action and search filters.
    pub fn artifacts(&self) -> Vec<Artifact> {
        let filter = self.pages.artifacts.filter_session.as_deref();
        let action = self.pages.artifacts.action_filter;
        let query = self.pages.artifacts.query.text().trim().to_lowercase();
        self.pages
            .artifacts
            .entries
            .iter()
            .filter(|artifact| filter.is_none_or(|id| id == artifact.session_id))
            .filter(|artifact| action.matches(artifact.action))
            .filter(|artifact| {
                query.is_empty()
                    || artifact.path.to_lowercase().contains(&query)
                    || artifact.session_title.to_lowercase().contains(&query)
                    || artifact.tool.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Keep only checked slugs that are on visible rows (the 60-row page cap and filters).
    fn artifacts_prune_checked(&mut self) {
        let visible: HashSet<String> = self
            .artifacts()
            .into_iter()
            .take(ARTIFACTS_SHOWN)
            .map(|artifact| artifact.path)
            .collect();
        self.pages
            .artifacts
            .checked
            .retain(|path| visible.contains(path));
        if self.pages.artifacts.checked.is_empty() {
            self.pages.artifacts.checked_anchor = None;
        }
    }

    /// Re-run selection after the search field changed through typed keys.
    pub(crate) fn artifacts_filter_changed(&mut self) {
        self.pages.artifacts.selected = 0;
        self.artifacts_prune_checked();
        self.artifacts_reload_preview();
    }

    pub fn artifacts_action_filter(&self) -> ArtifactActionFilter {
        self.pages.artifacts.action_filter
    }

    pub fn artifacts_set_action_filter(&mut self, filter: ArtifactActionFilter) {
        self.artifacts_ensure_loaded();
        self.pages.artifacts.action_filter = filter;
        self.pages.artifacts.selected = 0;
        self.artifacts_prune_checked();
        self.artifacts_reload_preview();
    }

    pub fn artifacts_query(&self) -> &str {
        self.pages.artifacts.query.text()
    }

    pub fn artifacts_query_field(&self) -> &lumen_core::textfield::TextField {
        &self.pages.artifacts.query
    }

    pub fn artifacts_set_query(&mut self, query: &str) {
        self.artifacts_ensure_loaded();
        self.pages.artifacts.query.set_text(query);
        self.pages.artifacts.query.move_doc_end(false);
        self.pages.artifacts.selected = 0;
        self.artifacts_prune_checked();
        self.artifacts_reload_preview();
    }

    pub fn artifacts_clear_query(&mut self) {
        self.artifacts_set_query("");
    }

    pub fn artifacts_is_checked(&self, path: &str) -> bool {
        self.pages.artifacts.checked.contains(path)
    }

    pub fn artifacts_checked_count(&self) -> usize {
        self.pages.artifacts.checked.len()
    }

    pub fn artifacts_toggle_checked(&mut self, path: &str) {
        let visible: Vec<String> = self
            .artifacts()
            .into_iter()
            .take(ARTIFACTS_SHOWN)
            .map(|artifact| artifact.path)
            .collect();
        let index = visible.iter().position(|entry| entry == path);
        if self.tools.shift_click
            && let (Some(anchor), Some(index)) = (self.pages.artifacts.checked_anchor, index)
        {
            let (from, to) = if anchor <= index {
                (anchor, index)
            } else {
                (index, anchor)
            };
            for entry in visible.iter().take(to + 1).skip(from) {
                self.pages.artifacts.checked.insert(entry.clone());
            }
            self.pages.artifacts.checked_anchor = Some(index);
            return;
        }
        if !self.pages.artifacts.checked.remove(path) {
            self.pages.artifacts.checked.insert(path.to_owned());
        }
        self.pages.artifacts.checked_anchor = index;
    }

    pub fn artifacts_clear_checked(&mut self) {
        self.pages.artifacts.checked.clear();
        self.pages.artifacts.checked_anchor = None;
    }

    pub fn artifacts_select_all_checked(&mut self) {
        let visible: Vec<String> = self
            .artifacts()
            .into_iter()
            .take(ARTIFACTS_SHOWN)
            .map(|artifact| artifact.path)
            .collect();
        self.pages.artifacts.checked.clear();
        self.pages.artifacts.checked.extend(visible);
        self.pages.artifacts.checked_anchor = None;
    }

    /// Copy the visible checked artifact paths, one per line (the selection bar's batch action).
    pub fn artifacts_copy_checked_paths(&mut self) -> bool {
        let visible: Vec<String> = self
            .artifacts()
            .into_iter()
            .take(ARTIFACTS_SHOWN)
            .map(|artifact| artifact.path)
            .filter(|path| self.pages.artifacts.checked.contains(path))
            .collect();
        if visible.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("artifacts.no_selected"));
            return false;
        }
        let text = visible.join("\n");
        self.copy_text(&text, "artifact paths");
        true
    }

    /// Sessions that have at least one artifact, newest first.
    pub fn artifact_sessions(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for artifact in &self.pages.artifacts.entries {
            if !out.iter().any(|(id, _)| id == &artifact.session_id) {
                out.push((artifact.session_id.clone(), artifact.session_title.clone()));
            }
        }
        out
    }

    pub fn artifacts_filter_session(&self) -> Option<&str> {
        self.pages.artifacts.filter_session.as_deref()
    }

    pub fn artifacts_selected(&self) -> usize {
        self.pages.artifacts.selected
    }

    pub fn artifacts_preview(&self) -> Option<&ArtifactPreview> {
        self.pages.artifacts.preview.as_ref()
    }

    /// Cycle the session filter: All → each session with artifacts → All.
    pub fn artifacts_cycle_session(&mut self) {
        self.artifacts_ensure_loaded();
        let options: Vec<String> = self
            .artifact_sessions()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let next = match self.pages.artifacts.filter_session.take() {
            None => options.first().cloned(),
            Some(current) => {
                let at = options.iter().position(|id| *id == current);
                match at {
                    Some(index) if index + 1 < options.len() => options.get(index + 1).cloned(),
                    _ => None,
                }
            }
        };
        self.pages.artifacts.filter_session = next;
        self.pages.artifacts.selected = 0;
        self.artifacts_prune_checked();
        self.artifacts_reload_preview();
    }

    /// Select the `index`-th visible artifact and load its preview.
    pub fn artifacts_select(&mut self, index: usize) {
        self.artifacts_ensure_loaded();
        let visible = self.artifacts().len();
        if visible == 0 {
            return;
        }
        self.pages.artifacts.selected = index.min(visible.saturating_sub(1));
        let entry = self.artifacts().get(self.pages.artifacts.selected).cloned();
        // The preview is always loaded from the visible entry so a session filter selects the
        // right file even when the filtered list drops earlier entries.
        let max = self.settings_ui.workflow().artifact_preview_bytes();
        self.pages.artifacts.preview = entry.map(|artifact| read_preview(&artifact, max));
    }

    fn selected_artifact(&self) -> Option<Artifact> {
        self.artifacts().get(self.pages.artifacts.selected).cloned()
    }

    pub fn artifacts_copy_path(&mut self) -> bool {
        self.artifacts_ensure_loaded();
        let Some(artifact) = self.selected_artifact() else {
            self.status = StatusMessage::info(crate::i18n::tr("artifacts.no_selected"));
            return false;
        };
        let path = artifact.path.clone();
        self.copy_text(&path, "artifact path");
        true
    }

    pub fn artifacts_copy_content(&mut self) -> bool {
        self.artifacts_ensure_loaded();
        let Some(preview) = self.pages.artifacts.preview.clone() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_artifact_preview"));
            return false;
        };
        if let Some(error) = preview.error {
            self.status = StatusMessage::info(error);
            return false;
        }
        if preview.binary {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.binary_file_copy_is_unavailable"));
            return false;
        }
        let text = preview.text.clone();
        self.copy_text(&text, "artifact content");
        true
    }

    /// Open the selected artifact in the inspector viewer.
    pub fn artifacts_reveal(&mut self) -> bool {
        self.artifacts_ensure_loaded();
        let Some(artifact) = self.selected_artifact() else {
            return false;
        };
        let path = artifact.abs_path.display().to_string();
        self.close_page();
        self.open_file(&path);
        true
    }

    /// Open the Artifacts page.
    pub fn open_artifacts_page(&mut self) {
        self.exit_edit_mode();
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        self.close_context_menu();
        self.artifacts_refresh();
        self.pages.open(crate::pages::PageKind::Artifacts);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    /// Test hook: forget cached artifacts so the next open collects again.
    #[cfg(any(test, feature = "test-support"))]
    pub fn artifacts_forget_cache(&mut self) {
        self.pages.artifacts.loaded = false;
    }
}

/// Scene: artifacts from edit tool events with a workspace file preview.
impl State {
    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    pub(crate) fn scene_artifacts(&mut self) {
        use crate::model::{Msg, Session, ToolNote};
        static SCENE_ARTIFACTS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _scene_guard = SCENE_ARTIFACTS_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Never write fixtures into a source checkout: when the working directory
        // sits inside a git worktree (tests, tooling), use a stable temp folder per variant.
        let inside_checkout = self.cwd.ancestors().any(|dir| dir.join(".git").exists());
        let variant = format!(
            "{}-{}",
            if self.lang() == crate::Language::Ko {
                "ko"
            } else {
                "en"
            },
            if self.theme_is_dark() {
                "dark"
            } else {
                "light"
            }
        );
        let root = if inside_checkout {
            std::env::temp_dir().join(format!("lumen-scene-artifacts-{variant}"))
        } else {
            self.cwd.join(format!("scene-workspace-{variant}"))
        };
        let files: [(&str, &str); 3] = [
            (
                "src/pipeline.rs",
                "pub fn run(input: &str) -> usize {\n    input.lines().filter(|line| !line.trim().is_empty()).count()\n}\n",
            ),
            (
                "docs/notes.md",
                "# Pipeline notes\n\n- Input is split per line.\n- Empty lines are skipped.\n",
            ),
            (
                "README.md",
                "# Atlas\n\nPipeline utilities for the workspace.\n",
            ),
        ];
        for (relative, body) in files {
            let path = root.join(relative);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&path, body);
        }
        let workspace = root.display().to_string();
        let mut sessions = Vec::new();
        let rows = [
            (
                "s1",
                "Stream reconnect fix",
                "write_file src/pipeline.rs (142 bytes)",
                "replace_in_file docs/notes.md",
            ),
            (
                "s2",
                "Release checklist",
                "write_file README.md (48 bytes)",
                "write_file docs/notes.md (76 bytes)",
            ),
        ];
        for (index, (id, title, first, second)) in rows.into_iter().enumerate() {
            let mut msg = Msg::assistant("Edited the workspace files.");
            msg.tools.push(ToolNote {
                name: "write_file".to_owned(),
                detail: first.to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            msg.tools.push(ToolNote {
                name: if second.starts_with("replace_in_file") {
                    "replace_in_file".to_owned()
                } else {
                    "write_file".to_owned()
                },
                detail: second.to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            let mut read = Msg::assistant("Read the file first.");
            read.tools.push(ToolNote {
                name: "read_file".to_owned(),
                detail: "read_file src/pipeline.rs".to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            sessions.push(Session {
                id: id.to_owned(),
                parent_id: None,
                title: title.to_owned(),
                badge: if index == 0 {
                    "A".to_owned()
                } else {
                    "B".to_owned()
                },
                badge_color: index as u8,
                messages: vec![Msg::user("Update the pipeline files."), read, msg],
                updated: 1_797_680_049 - index as u64 * 3_600,
                unread: false,
            });
        }
        self.sessions = sessions;
        self.active = 0;
        self.counter = self.sessions.len() as u64;
        let entries: Vec<crate::stats::UsageEntry> = ["s1", "s2"]
            .iter()
            .enumerate()
            .map(|(index, id)| crate::stats::UsageEntry {
                ts: 1_797_680_049 - index as u64 * 3_600,
                session_id: (*id).to_owned(),
                workspace: workspace.clone(),
                provider: "opengateway".to_owned(),
                model: "deepseek/deepseek-v4.1-flash-eco".to_owned(),
                input_tokens: 12_000,
                output_tokens: 2_000,
                cached_tokens: 3_000,
                cost_usd: 0.031,
            })
            .collect();
        let mut text = String::new();
        for entry in &entries {
            if let Ok(line) = serde_json::to_string(entry) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        let _ = lumen_core::fsutil::write_private(&crate::stats::usage_path(&self.data_dir), text);
        self.pages.stats.entries = entries;
        self.pages.stats.loaded = true;
        self.cwd = root;
        self.artifacts_refresh();
        self.pages.open(crate::pages::PageKind::Artifacts);
        self.artifacts_select(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(name: &str, detail: &str, status: &str) -> ToolNote {
        ToolNote {
            name: name.into(),
            detail: detail.into(),
            status: status.into(),
            result: String::new(),
        }
    }

    #[test]
    fn native_write_and_replace_details_give_paths() {
        let write = note("write_file", "write_file src/app.rs (128 bytes)", "done");
        assert_eq!(edit_paths(&write), vec![("src/app.rs".into(), "Written")]);
        let replace = note("replace_in_file", "replace_in_file docs/guide.md", "done");
        assert_eq!(
            edit_paths(&replace),
            vec![("docs/guide.md".into(), "Edited")]
        );
        let directory = note("write_file", "write_file dir/my file.txt (4 bytes)", "done");
        assert_eq!(
            edit_paths(&directory),
            vec![("dir/my file.txt".into(), "Written")]
        );
    }

    #[test]
    fn codex_file_change_lists_every_changed_path() {
        let change = note(
            "file_change",
            "update src/a.rs, create src/b.rs, delete src/c.rs",
            "done",
        );
        assert_eq!(
            edit_paths(&change),
            vec![
                ("src/a.rs".into(), "Edited"),
                ("src/b.rs".into(), "Created"),
            ]
        );
    }
}
