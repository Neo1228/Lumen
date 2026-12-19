//! Skills and custom slash commands from `.claude`, `.agents` and `.lumen` (user and workspace):
//! discovery, descriptions, enable/disable state in `skills-state.json`, opening the file, and
//! creating a new skill or command from a template.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use crate::types::{FocusArea, PickerKind};

/// File in the data directory holding disabled skill and command paths.
pub(crate) const SKILLS_STATE_FILE: &str = "skills-state.json";
/// Largest skills/commands file read for its metadata.
const SKILL_META_BYTES: u64 = 16 * 1024;
/// Most entries listed per scope.
const SKILL_LIMIT: usize = 128;
/// Longest description shown.
const DESCRIPTION_CHARS: usize = 240;
/// Roots scanned under home and the workspace.
const ROOTS: [&str; 3] = [".claude", ".agents", ".lumen"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkillKind {
    Skill,
    Command,
}

impl SkillKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Skill => "Skill",
            Self::Command => "Command",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkillScope {
    User,
    Workspace,
}

impl SkillScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Workspace => "Workspace",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkillFilter {
    #[default]
    All,
    Skills,
    Commands,
}

impl SkillFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Skills => "Skills",
            Self::Commands => "Commands",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Skills,
            Self::Skills => Self::Commands,
            Self::Commands => Self::All,
        }
    }

    fn matches(self, kind: SkillKind) -> bool {
        match self {
            Self::All => true,
            Self::Skills => kind == SkillKind::Skill,
            Self::Commands => kind == SkillKind::Command,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    pub kind: SkillKind,
    pub scope: SkillScope,
    /// Which root it came from: `.claude`, `.agents` or `.lumen`.
    pub source: &'static str,
    /// Absolute path of the skill or command file.
    pub path: PathBuf,
    /// Path shown in the list (tilde-shortened for user entries).
    pub display: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct SkillsFile {
    #[serde(default)]
    disabled: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct SkillsState {
    entries: Vec<SkillEntry>,
    loaded_for: Option<PathBuf>,
    disabled_loaded: bool,
    disabled: HashSet<String>,
    pub(crate) filter: SkillFilter,
    pub(crate) query: String,
    pub(crate) selected: usize,
    ignore_user: bool,
}

fn split_frontmatter(text: &str) -> (String, String) {
    let Some((first, rest)) = text.split_once('\n') else {
        return (String::new(), text.to_owned());
    };
    if first.trim_end_matches('\r').trim() != "---" {
        return (String::new(), text.to_owned());
    }
    let mut meta = String::new();
    let mut body_start = 0usize;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']).trim() == "---" {
            body_start = offset;
            break;
        }
        meta.push_str(line);
    }
    if body_start == 0 {
        return (String::new(), text.to_owned());
    }
    let body = rest.get(body_start..).unwrap_or("").trim_start().to_owned();
    (meta, body)
}

fn frontmatter_value(meta: &str, key: &str) -> Option<String> {
    for line in meta.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value);
            return Some(value.to_owned());
        }
    }
    None
}

fn read_metadata(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(SKILL_META_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn clip_description(text: &str) -> String {
    let flat: String = text
        .lines()
        .find(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#') && trimmed != "---"
        })
        .unwrap_or("")
        .trim()
        .chars()
        .take(DESCRIPTION_CHARS)
        .collect();
    flat
}

fn entry_from_file(
    path: &Path,
    kind: SkillKind,
    name: String,
    scope: SkillScope,
    source: &'static str,
    display: String,
) -> Option<SkillEntry> {
    let text = read_metadata(path)?;
    let (front, body) = split_frontmatter(&text);
    let name = frontmatter_value(&front, "name")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(name);
    let description = frontmatter_value(&front, "description").unwrap_or_else(|| {
        body.lines()
            .find(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            })
            .unwrap_or("")
            .to_owned()
    });
    let argument_hint = frontmatter_value(&front, "argument-hint").unwrap_or_default();
    Some(SkillEntry {
        name: name.trim().to_owned(),
        description: clip_description(&description),
        argument_hint: argument_hint.trim().to_owned(),
        kind,
        scope,
        source,
        path: path.to_path_buf(),
        display,
        enabled: true,
    })
}

fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    children
}

fn collect_commands(
    dir: &Path,
    prefix: &str,
    depth: usize,
    scope: SkillScope,
    source: &'static str,
    home: Option<&Path>,
    out: &mut Vec<SkillEntry>,
) {
    if depth > 2 || out.len() >= SKILL_LIMIT {
        return;
    }
    for child in sorted_children(dir) {
        if out.len() >= SKILL_LIMIT {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(file_name) = child.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            if file_name.starts_with('.') {
                continue;
            }
            let nested = format!("{prefix}{file_name}:");
            collect_commands(&child, &nested, depth + 1, scope, source, home, out);
            continue;
        }
        if !meta.is_file() || !file_name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let stem = file_name.trim_end_matches(".md").trim_end_matches(".MD");
        if stem.is_empty() {
            continue;
        }
        let name = format!("{prefix}{stem}").to_ascii_lowercase();
        let display = crate::util::tilde_display(&child, home);
        if let Some(entry) =
            entry_from_file(&child, SkillKind::Command, name, scope, source, display)
        {
            out.push(entry);
        }
    }
}

fn scan_root(
    base: &Path,
    root_name: &'static str,
    scope: SkillScope,
    home: Option<&Path>,
    out: &mut Vec<SkillEntry>,
) {
    let root = base.join(root_name);
    let Ok(meta) = fs::symlink_metadata(&root) else {
        return;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return;
    }
    let skills = root.join("skills");
    if let Ok(meta) = fs::symlink_metadata(&skills)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
    {
        for dir in sorted_children(&skills) {
            if out.len() >= SKILL_LIMIT {
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&dir) else {
                continue;
            };
            if !meta.is_dir() || meta.file_type().is_symlink() {
                continue;
            }
            let Some(dir_name) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let skill_file = dir.join("SKILL.md");
            let display = crate::util::tilde_display(&skill_file, home);
            if let Some(entry) = entry_from_file(
                &skill_file,
                SkillKind::Skill,
                dir_name.to_owned(),
                scope,
                root_name,
                display,
            ) {
                out.push(entry);
            }
        }
    }
    let commands = root.join("commands");
    if let Ok(meta) = fs::symlink_metadata(&commands)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
    {
        collect_commands(&commands, "", 0, scope, root_name, home, out);
    }
}

fn scan_all(cwd: &Path, home: Option<&Path>) -> Vec<SkillEntry> {
    let mut out: Vec<SkillEntry> = Vec::new();
    if let Some(home) = home {
        for root in ROOTS {
            scan_root(home, root, SkillScope::User, Some(home), &mut out);
        }
    }
    let mut workspace: Vec<SkillEntry> = Vec::new();
    for root in ROOTS {
        scan_root(cwd, root, SkillScope::Workspace, home, &mut workspace);
    }
    // Workspace entries shadow user entries of the same kind and name.
    for entry in workspace {
        out.retain(|existing| !(existing.kind == entry.kind && existing.name == entry.name));
        out.push(entry);
    }
    out.sort_by(|a, b| {
        a.kind
            .label()
            .cmp(b.kind.label())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.scope.label().cmp(b.scope.label()))
    });
    out
}

/// Remove disabled skills from the generated system prompt's skills index lines.
pub(crate) fn filter_disabled_skills(prompt: String, cwd: &Path, disabled: &[String]) -> String {
    if disabled.is_empty() || !prompt.contains("Available skills") {
        return prompt;
    }
    let set: HashSet<&str> = disabled.iter().map(String::as_str).collect();
    let mut out = String::with_capacity(prompt.len());
    let mut first = true;
    for line in prompt.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let keep = match trimmed
            .rsplit_once('[')
            .and_then(|(_, tail)| tail.strip_suffix(']'))
        {
            Some(rel) if rel.ends_with(".md") => {
                let abs = cwd.join(rel);
                let abs_text = abs.to_string_lossy();
                !set.contains(abs_text.as_ref()) && !set.contains(rel)
            }
            _ => true,
        };
        if keep {
            if !first {
                out.push('\n');
            }
            out.push_str(trimmed);
            first = false;
        }
    }
    out
}

/// Template for a new skill file.
pub(crate) fn skill_template(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Describe when the agent should use this skill.\n---\n\n# {name}\n\nExplain the workflow the agent should follow, step by step.\n"
    )
}

/// Template for a new command file.
pub(crate) fn command_template(name: &str) -> String {
    format!(
        "---\ndescription: Describe what this command does.\nargument-hint: <arguments>\n---\n\nPrompt for /{name}. Use $ARGUMENTS for the arguments.\n"
    )
}

impl State {
    fn skills_state_path(&self) -> PathBuf {
        self.data_dir.join(SKILLS_STATE_FILE)
    }

    fn skills_ensure_disabled(&mut self) {
        if self.pages.skills.disabled_loaded {
            return;
        }
        self.pages.skills.disabled_loaded = true;
        let path = self.skills_state_path();
        let Some(text) = crate::persist::read_capped_at(&path, 64 * 1024).ok() else {
            return;
        };
        if let Ok(file) = serde_json::from_str::<SkillsFile>(&text) {
            self.pages.skills.disabled = file.disabled.into_iter().collect();
        }
    }

    fn skills_save_disabled(&mut self) {
        let mut list: Vec<String> = self.pages.skills.disabled.iter().cloned().collect();
        list.sort();
        let file = SkillsFile { disabled: list };
        let Ok(text) = serde_json::to_string_pretty(&file) else {
            return;
        };
        if let Err(err) = lumen_core::fsutil::write_private(&self.skills_state_path(), text) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_skill_state_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
        }
    }

    /// Rescan user and workspace roots for skills and commands.
    pub(crate) fn skills_refresh(&mut self) {
        self.skills_ensure_disabled();
        let home = if self.pages.skills.ignore_user {
            None
        } else {
            crate::util::home_dir()
        };
        let mut entries = scan_all(&self.cwd, home.as_deref());
        for entry in &mut entries {
            let key = entry.path.to_string_lossy().into_owned();
            entry.enabled = !self.pages.skills.disabled.contains(&key);
        }
        self.pages.skills.entries = entries;
        self.pages.skills.loaded_for = Some(self.cwd.clone());
        self.pages.skills.selected = 0;
    }

    fn skills_ensure_loaded(&mut self) {
        if self.pages.skills.loaded_for.as_deref() != Some(self.cwd.as_path()) {
            self.skills_refresh();
        }
    }

    /// Disabled skill paths; used to drop them from the system prompt.
    pub(crate) fn disabled_skill_paths(&mut self) -> Vec<String> {
        self.skills_ensure_disabled();
        let mut out: Vec<String> = self.pages.skills.disabled.iter().cloned().collect();
        out.sort();
        out
    }

    /// True when the workspace custom command `command` (with or without leading `/`) is disabled.
    pub(crate) fn command_is_disabled(&mut self, command: &str) -> bool {
        self.skills_ensure_loaded();
        let name = command.trim().trim_start_matches('/').to_ascii_lowercase();
        self.pages.skills.entries.iter().any(|entry| {
            entry.kind == SkillKind::Command
                && entry.scope == SkillScope::Workspace
                && entry.name.eq_ignore_ascii_case(&name)
                && !entry.enabled
        })
    }

    pub fn skills_filter(&self) -> SkillFilter {
        self.pages.skills.filter
    }

    pub fn skills_query(&self) -> &str {
        &self.pages.skills.query
    }

    pub fn skills_selected(&self) -> usize {
        self.pages.skills.selected
    }

    /// Entries matching the active kind filter and search query.
    pub fn skills_visible(&self) -> Vec<SkillEntry> {
        let query = self.pages.skills.query.trim().to_lowercase();
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| self.pages.skills.filter.matches(entry.kind))
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query)
                    || entry.source.contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Every entry found, unfiltered (the Settings list).
    pub fn skills_all(&self) -> Vec<SkillEntry> {
        self.pages.skills.entries.clone()
    }

    /// Enabled skill entries (not custom commands) for slash suggestions.
    pub(crate) fn skills_enabled_skills(&self) -> Vec<SkillEntry> {
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.kind == SkillKind::Skill && entry.enabled)
            .cloned()
            .collect()
    }

    /// Find an enabled skill by name after refreshing when the workspace changed.
    pub(crate) fn find_enabled_skill(&mut self, name: &str) -> Option<SkillEntry> {
        self.skills_ensure_loaded();
        self.pages
            .skills
            .entries
            .iter()
            .find(|entry| {
                entry.kind == SkillKind::Skill
                    && entry.enabled
                    && entry.name.eq_ignore_ascii_case(name)
            })
            .cloned()
    }

    pub fn skills_count_enabled(&self) -> (usize, usize) {
        let total = self.pages.skills.entries.len();
        let enabled = self
            .pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.enabled)
            .count();
        (enabled, total)
    }

    /// Select the visible entry at `index` (keyboard and click highlight).
    pub fn skills_select(&mut self, index: usize) {
        self.skills_ensure_loaded();
        let count = self.skills_visible().len();
        if count > 0 {
            self.pages.skills.selected = index.min(count.saturating_sub(1));
        }
    }

    pub fn skills_cycle_filter(&mut self) {
        self.skills_ensure_loaded();
        self.pages.skills.filter = self.pages.skills.filter.next();
        self.pages.skills.selected = 0;
    }

    pub fn skills_set_query(&mut self, query: &str) {
        self.skills_ensure_loaded();
        self.pages.skills.query = query.to_owned();
        self.pages.skills.selected = 0;
    }

    pub fn skills_clear_query(&mut self) {
        self.pages.skills.query.clear();
    }

    /// Enable or disable the entry at absolute path `path`.
    pub fn skills_toggle_path(&mut self, path: &str) {
        self.skills_ensure_loaded();
        let key = path.to_owned();
        if self.pages.skills.disabled.contains(&key) {
            self.pages.skills.disabled.remove(&key);
        } else {
            self.pages.skills.disabled.insert(key.clone());
        }
        let enabled = !self.pages.skills.disabled.contains(&key);
        for entry in &mut self.pages.skills.entries {
            if entry.path.to_string_lossy() == key {
                entry.enabled = enabled;
            }
        }
        self.skills_save_disabled();
        self.status = StatusMessage::info(if enabled {
            crate::i18n::tr("state.msg.skill_enabled")
        } else {
            crate::i18n::tr("state.msg.skill_disabled")
        });
    }

    /// Open a skill or command file in the editor viewer.
    pub fn skills_open_path(&mut self, path: &str) -> bool {
        let path = Path::new(path).to_path_buf();
        if !path.is_file() {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.skill_file_is_missing"));
            return false;
        }
        let as_text = path.display().to_string();
        self.close_page();
        self.open_file(&as_text);
        true
    }

    /// Create a new skill or command in the workspace `.lumen` folder from a template.
    pub fn skills_new(&mut self, kind: SkillKind) -> Option<PathBuf> {
        self.skills_ensure_disabled();
        let base = self.cwd.join(lumen_core::paths::LUMEN_DIR);
        let (target, text) = match kind {
            SkillKind::Skill => {
                let (name, path) = unique_skill_path(&base.join("skills"));
                let text = skill_template(&name);
                (path, text)
            }
            SkillKind::Command => {
                let (name, path) = unique_command_path(&base.join("commands"));
                let text = command_template(&name);
                (path, text)
            }
        };
        if let Some(parent) = target.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_folder_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return None;
        }
        if target.exists() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.a_skill_with_that_name_already_exists",
            ));
            return None;
        }
        if let Err(err) = lumen_core::fsutil::write_atomic(&target, text) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_file_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return None;
        }
        self.skills_refresh();
        let key = target.to_string_lossy().into_owned();
        if let Some(index) = self
            .skills_visible()
            .iter()
            .position(|entry| entry.path.to_string_lossy() == key)
        {
            self.pages.skills.selected = index;
        }
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.created_arg0_arg1",
            &[
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(kind.label().to_lowercase()),
                    )),
                ),
                (
                    "arg1",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(target.strip_prefix(&self.cwd).unwrap_or(&target).display()),
                    )),
                ),
            ],
        ));
        self.save();
        Some(target)
    }

    /// `/skills [new|command]`: open the Skills page, optionally creating a templated file.
    pub(crate) fn slash_skills(&mut self, rest: &str) {
        self.open_skills_page();
        match rest.trim() {
            "new" | "skill" => {
                self.skills_new(SkillKind::Skill);
            }
            "command" | "cmd" => {
                self.skills_new(SkillKind::Command);
            }
            _ => {}
        }
    }

    /// Rescan skills and commands now (the page's Refresh button).
    pub fn refresh_skills(&mut self) {
        self.pages.skills.loaded_for = None;
        self.skills_refresh();
    }

    /// Open the Skills page.
    pub fn open_skills_page(&mut self) {
        self.exit_edit_mode();
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        self.close_context_menu();
        self.skills_refresh();
        self.pages.open(crate::pages::PageKind::Skills);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    /// Test hook: forget the scanned entries so the next open rescans the filesystem.
    #[cfg(any(test, feature = "test-support"))]
    pub fn skills_forget_cache(&mut self) {
        self.pages.skills.loaded_for = None;
    }
}

fn unique_skill_path(dir: &Path) -> (String, PathBuf) {
    for index in 1..=9999 {
        let name = if index == 1 {
            "new-skill".to_owned()
        } else {
            format!("new-skill-{index}")
        };
        let path = dir.join(&name).join("SKILL.md");
        if !path.exists() {
            return (name, path);
        }
    }
    (
        "new-skill".to_owned(),
        dir.join("new-skill").join("SKILL.md"),
    )
}

fn unique_command_path(dir: &Path) -> (String, PathBuf) {
    for index in 1..=9999 {
        let name = if index == 1 {
            "new-command".to_owned()
        } else {
            format!("new-command-{index}")
        };
        let path = dir.join(format!("{name}.md"));
        if !path.exists() {
            return (name, path);
        }
    }
    ("new-command".to_owned(), dir.join("new-command.md"))
}

/// Scene: workspace skills and commands from the three roots, with one disabled entry.
impl State {
    pub(crate) fn scene_skills(&mut self) {
        let root = self.cwd.join("scene-workspace");
        let files: [(&str, &str); 5] = [
            (
                ".claude/skills/release-notes/SKILL.md",
                "---\nname: release-notes\ndescription: Draft release notes from merged changes and tag them by area.\n---\n\nRead the recent changes and write the notes.\n",
            ),
            (
                ".agents/skills/rust-review/SKILL.md",
                "---\nname: rust-review\ndescription: Review Rust changes for ownership, error handling and test coverage.\n---\n\nInspect the diff with a Rust reviewer's checklist.\n",
            ),
            (
                ".lumen/skills/code-audit/SKILL.md",
                "---\nname: code-audit\ndescription: Audit a module for dead code, duplicated helpers and missing bounds checks.\n---\n\nWalk the module file by file.\n",
            ),
            (
                ".claude/commands/review.md",
                "---\ndescription: Review the staged diff and list findings by severity.\nargument-hint: <path>\n---\n\nReview $ARGUMENTS for bugs and missing tests.\n",
            ),
            (
                ".lumen/commands/changelog.md",
                "---\ndescription: Add an unreleased entry to CHANGELOG.md for the current changes.\n---\n\nWrite the changelog entry.\n",
            ),
        ];
        for (relative, body) in files {
            let path = root.join(relative);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&path, body);
        }
        self.pages.skills.ignore_user = true;
        self.cwd = root;
        self.pages.skills.loaded_for = None;
        self.skills_refresh();
        if let Some(path) = self
            .pages
            .skills
            .entries
            .iter()
            .find(|entry| entry.name == "rust-review")
            .map(|entry| entry.path.to_string_lossy().into_owned())
        {
            self.skills_toggle_path(&path);
            if let Some(path) = self
                .pages
                .skills
                .entries
                .iter()
                .find(|entry| entry.name == "rust-review")
                .map(|entry| entry.path.to_string_lossy().into_owned())
            {
                // Leave rust-review disabled for the capture (toggle once more if it came back on).
                if !self
                    .pages
                    .skills
                    .entries
                    .iter()
                    .any(|entry| entry.name == "rust-review" && !entry.enabled)
                {
                    self.skills_toggle_path(&path);
                }
            }
        }
        self.pages.skills.filter = SkillFilter::All;
        self.pages.skills.selected = 0;
        self.pages.open(crate::pages::PageKind::Skills);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_scan_user_and_workspace_with_workspace_shadowing() {
        let home = lumen_core::testutil::TestDir::with_prefix("lumen-home", "skills-home");
        let ws = lumen_core::testutil::TestDir::with_prefix("lumen-ws", "skills-ws");
        let user_skill = home.join(".claude/skills/alpha/SKILL.md");
        fs::create_dir_all(user_skill.parent().unwrap_or(home.as_ref())).ok();
        fs::write(
            &user_skill,
            "---\nname: alpha\ndescription: User alpha\n---\nBody\n",
        )
        .ok();
        let ws_cmd = ws.join(".lumen/commands/review.md");
        fs::create_dir_all(ws_cmd.parent().unwrap_or(ws.as_ref())).ok();
        fs::write(
            &ws_cmd,
            "---\ndescription: Review changes\nargument-hint: <path>\n---\nReview $ARGUMENTS\n",
        )
        .ok();
        let ws_skill = ws.join(".agents/skills/alpha/SKILL.md");
        fs::create_dir_all(ws_skill.parent().unwrap_or(ws.as_ref())).ok();
        fs::write(
            &ws_skill,
            "---\nname: alpha\ndescription: Workspace alpha\n---\nBody\n",
        )
        .ok();
        let entries = scan_all(&ws, Some(&home));
        let alphas: Vec<&SkillEntry> = entries.iter().filter(|e| e.name == "alpha").collect();
        assert_eq!(alphas.len(), 1, "workspace shadows user");
        assert_eq!(alphas[0].scope, SkillScope::Workspace);
        assert_eq!(alphas[0].description, "Workspace alpha");
        let command = entries
            .iter()
            .find(|e| e.kind == SkillKind::Command)
            .expect("command entry");
        assert_eq!(command.name, "review");
        assert_eq!(command.source, ".lumen");
        assert_eq!(command.argument_hint, "<path>");
    }

    #[test]
    fn templates_carry_frontmatter_and_name() {
        let skill = skill_template("deploy");
        assert!(skill.contains("name: deploy"));
        assert!(skill.contains("description:"));
        let command = command_template("audit");
        assert!(command.contains("argument-hint:"));
        assert!(command.contains("/audit"));
    }

    #[test]
    fn filter_disabled_skills_drops_matching_index_lines() {
        let prompt = "System.\nAvailable skills:\n- alpha: One [.claude/skills/alpha/SKILL.md]\n- beta: Two [.agents/skills/beta/SKILL.md]";
        let cwd = Path::new("/work");
        let disabled = vec!["/work/.claude/skills/alpha/SKILL.md".to_owned()];
        let filtered = filter_disabled_skills(prompt.to_owned(), cwd, &disabled);
        assert!(!filtered.contains("alpha"));
        assert!(filtered.contains("beta"));
        assert!(filtered.starts_with("System.\nAvailable skills:"));
        let unchanged = filter_disabled_skills(prompt.to_owned(), cwd, &[]);
        assert_eq!(unchanged, prompt);
    }
}
