//! Skills and custom slash commands from `.claude`, `.agents` and `.lumen` (user and workspace):
//! discovery, descriptions, enable/disable state in `skills-state.json`, opening the file, and
//! creating a new skill or command from a template.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::content_pins::{self, Snapshot};
use crate::status::StatusMessage;
use crate::types::FocusArea;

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
    /// A project instructions file (LUMEN.md, AGENTS.md, CLAUDE.md), sent with every turn.
    Instructions,
}

/// When an entry's text reaches the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoadMode {
    /// Its name and description are listed (skills) and the text is read when it is used.
    #[default]
    OnDemand,
    /// The whole text is part of every request.
    Always,
}

/// Cost, warnings and approval state of an entry's current contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ContentReview {
    pub load: LoadMode,
    /// Estimated tokens of the text.
    pub tokens: usize,
    /// Estimated tokens of its line in the skills list sent with every request.
    pub index_tokens: usize,
    /// Changed since it was approved: not used until reviewed.
    pub held: bool,
    /// Static check findings.
    pub warnings: usize,
}

impl SkillKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Skill => "Skill",
            Self::Command => "Command",
            Self::Instructions => "Instructions",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkillScope {
    User,
    Workspace,
    /// Contributed by an installed plugin.
    Plugin,
}

impl SkillScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Workspace => "Workspace",
            Self::Plugin => "Plugin",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkillTab {
    #[default]
    All,
    Home,
    Workspace,
    Bundled,
    Plugins,
    SharedLinks,
}

impl SkillTab {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Home,
        Self::Workspace,
        Self::Bundled,
        Self::Plugins,
        Self::SharedLinks,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Home => "Home",
            Self::Workspace => "Workspace",
            Self::Bundled => "Bundled",
            Self::Plugins => "Plugins",
            Self::SharedLinks => "Shared links",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Home => "home",
            Self::Workspace => "workspace",
            Self::Bundled => "bundled",
            Self::Plugins => "plugins",
            Self::SharedLinks => "shared",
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

/// Freshness of a skill entry relative to its install source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SkillFreshness {
    /// Found locally in a skills root; no install source to compare against.
    #[default]
    Local,
    UpToDate,
    UpdateAvailable,
}

impl SkillFreshness {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::UpToDate => "up_to_date",
            Self::UpdateAvailable => "update_available",
        }
    }
}

/// Wall-clock limit for `git clone` of a skill source.
const SKILL_CLONE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// Wall-clock limit for `git ls-remote` of a skill source.
const SKILL_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// Skill sources probed at once.
const SKILL_PROBE_WORKERS: usize = 3;

/// Run `git` with prompts off and a deadline; stdout on success, stderr text on failure.
fn skills_git(args: &[&std::ffi::OsStr], timeout: std::time::Duration) -> Result<Vec<u8>, String> {
    use lumen_common::proc::{CaptureLimits, WaitOutcome, capture};
    let mut child = lumen_common::proc::command("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| crate::i18n::tr_with("korean.msg.could_not_run_git", &[("err", &err)]))?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: 64 * 1024,
            grace: std::time::Duration::from_secs(1),
            timeout_grace: std::time::Duration::from_millis(200),
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => Ok(captured.stdout),
        WaitOutcome::Exited(_) => {
            let message = String::from_utf8_lossy(&captured.stderr).trim().to_owned();
            Err(if message.is_empty() {
                crate::i18n::tr("korean.msg.git_failed")
            } else {
                message
            })
        }
        WaitOutcome::TimedOut => Err(crate::i18n::tr("korean.msg.git_timed_out")),
        WaitOutcome::Failed(err) => Err(crate::i18n::tr_with(
            "korean.msg.git_failed_2",
            &[("err", &err)],
        )),
    }
}

/// Shallow-clone `source` into `dest`; the cloned commit.
fn skills_git_clone(source: &str, dest: &Path) -> Result<String, String> {
    use std::ffi::OsStr;
    let _ = fs::remove_dir_all(dest);
    skills_git(
        &[
            OsStr::new("clone"),
            OsStr::new("--depth"),
            OsStr::new("1"),
            OsStr::new("--quiet"),
            OsStr::new("--"),
            OsStr::new(source),
            dest.as_os_str(),
        ],
        SKILL_CLONE_TIMEOUT,
    )?;
    let head = skills_git(
        &[
            OsStr::new("-C"),
            dest.as_os_str(),
            OsStr::new("rev-parse"),
            OsStr::new("HEAD"),
        ],
        SKILL_PROBE_TIMEOUT,
    );
    Ok(head
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .unwrap_or_default())
}

/// What a source fetch produced: the directory holding the skill, the commit of a git source and
/// the staging directory to delete afterwards.
struct SkillFetch {
    origin: PathBuf,
    commit: String,
    staging: Option<PathBuf>,
}

/// Fetch `source` (clone a git URL into `staging`, or point at a local path).
fn skills_fetch_update(source: &str, staging: &Path) -> Option<SkillFetch> {
    if skills_is_git_source(source) {
        let commit = skills_git_clone(source, staging).ok()?;
        Some(SkillFetch {
            origin: staging.to_path_buf(),
            commit,
            staging: Some(staging.to_path_buf()),
        })
    } else {
        Some(SkillFetch {
            origin: PathBuf::from(source),
            commit: String::new(),
            staging: None,
        })
    }
}

/// Latest commit (git source) or content fingerprint (local path) of an installed skill's source.
fn skills_probe_latest(item: &InstalledSkill) -> Option<String> {
    if skills_is_git_source(&item.source) {
        use std::ffi::OsStr;
        let out = skills_git(
            &[
                OsStr::new("ls-remote"),
                OsStr::new("--"),
                OsStr::new(&item.source),
                OsStr::new("HEAD"),
            ],
            SKILL_PROBE_TIMEOUT,
        )
        .ok()?;
        String::from_utf8_lossy(&out)
            .split_whitespace()
            .next()
            .map(str::to_owned)
    } else {
        find_skill_dir(Path::new(&item.source)).map(|dir| skill_fingerprint(&dir.join("SKILL.md")))
    }
}

/// Probe every installed skill, [`SKILL_PROBE_WORKERS`] at a time.
fn skills_probe_all(installed: Vec<InstalledSkill>) -> Vec<(String, Option<String>)> {
    let queue = std::sync::Mutex::new(installed.iter().enumerate());
    let results = std::sync::Mutex::new(Vec::with_capacity(installed.len()));
    std::thread::scope(|scope| {
        for _ in 0..SKILL_PROBE_WORKERS.min(installed.len()) {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().ok().and_then(|mut it| it.next());
                    let Some((index, item)) = next else { break };
                    let latest = skills_probe_latest(item);
                    if let Ok(mut out) = results.lock() {
                        out.push((index, item.key.clone(), latest));
                    }
                }
            });
        }
    });
    let mut out = results.into_inner().unwrap_or_default();
    out.sort_by_key(|(index, ..)| *index);
    out.into_iter()
        .map(|(_, key, latest)| (key, latest))
        .collect()
}

/// Metadata recorded when a skill was installed from a path or git URL.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct InstalledSkill {
    /// Absolute SKILL.md (or command file) path of the installed copy.
    pub key: String,
    /// Original source: a filesystem path or a git URL.
    pub source: String,
    /// Commit hash for a git source, empty for a local path.
    #[serde(default)]
    pub commit: String,
    /// Content fingerprint of the source at install time.
    #[serde(default)]
    pub hash: String,
    /// Unix seconds of the last successful check.
    #[serde(default)]
    pub checked_unix: u64,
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
    /// Whether this entry came from an install source and how fresh it is.
    pub freshness: SkillFreshness,
    /// Key of its approval in the content pins.
    pub pin_key: String,
    pub review: ContentReview,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct SkillsFile {
    #[serde(default)]
    disabled: Vec<String>,
    #[serde(default)]
    installed: Vec<InstalledSkill>,
}

#[derive(Debug)]
pub(crate) struct SkillsState {
    entries: Vec<SkillEntry>,
    loaded_for: Option<PathBuf>,
    disabled_loaded: bool,
    disabled: HashSet<String>,
    installed: Vec<InstalledSkill>,
    freshness: HashMap<String, SkillFreshness>,
    pub(crate) filter: SkillFilter,
    pub(crate) tab: SkillTab,
    pub(crate) query: String,
    pub(crate) selected: usize,
    ignore_user: bool,
    pub(crate) install_open: bool,
    install_source: lumen_core::textfield::TextField,
    pub(crate) share_path: Option<String>,
    remove_armed: Option<String>,
    /// The open review of one entry.
    pub(crate) review: Option<crate::skill_review::SkillReview>,
    /// Held items the chat was already told about.
    pub(crate) announced_held: Option<Vec<String>>,
    /// A skill is being drafted from a chat.
    pub(crate) drafting: bool,
    /// Where the unsaved draft will be saved; that save approves its contents.
    pub(crate) draft_target: Option<PathBuf>,
    /// Import preview awaiting the trust decision, with its verified archive.
    pub(crate) import_preview: Option<lumen_share::ImportPreview>,
    pub(crate) import_error: Option<String>,
}

impl Default for SkillsState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            loaded_for: None,
            disabled_loaded: false,
            disabled: HashSet::new(),
            installed: Vec::new(),
            freshness: HashMap::new(),
            filter: SkillFilter::default(),
            tab: SkillTab::default(),
            query: String::new(),
            selected: 0,
            ignore_user: false,
            install_open: false,
            install_source: crate::workspaces::dialog::field(""),
            share_path: None,
            remove_armed: None,
            review: None,
            announced_held: None,
            drafting: false,
            draft_target: None,
            import_preview: None,
            import_error: None,
        }
    }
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
    let pin_key = match (kind, path.parent()) {
        (SkillKind::Skill, Some(dir)) => content_pins::skill_key(dir),
        _ => content_pins::file_key(path),
    };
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
        freshness: SkillFreshness::Local,
        pin_key,
        review: ContentReview::default(),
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
    // Compared as paths: disabled entries are native spellings, index lines use `/`.
    let set: HashSet<&Path> = disabled.iter().map(Path::new).collect();
    let mut out = String::with_capacity(prompt.len());
    let mut first = true;
    for line in prompt.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let keep = match trimmed
            .rsplit_once('[')
            .and_then(|(_, tail)| tail.strip_suffix(']'))
        {
            Some(rel) if rel.ends_with(".md") => {
                !set.contains(cwd.join(rel).as_path()) && !set.contains(Path::new(rel))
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
        self.host.data_dir.join(SKILLS_STATE_FILE)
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
            self.pages.skills.installed = file.installed;
        }
    }

    fn skills_save_disabled(&mut self) {
        let mut list: Vec<String> = self.pages.skills.disabled.iter().cloned().collect();
        list.sort();
        let file = SkillsFile {
            disabled: list,
            installed: self.pages.skills.installed.clone(),
        };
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
    pub fn skills_refresh(&mut self) {
        self.skills_ensure_disabled();
        let home = if self.pages.skills.ignore_user {
            None
        } else {
            crate::util::home_dir()
        };
        let mut entries = scan_all(&self.ws.cwd, home.as_deref());
        entries.extend(crate::chat_context::plugin_skill_entries());
        for entry in &mut entries {
            let key = entry.path.to_string_lossy().into_owned();
            entry.enabled = !self.pages.skills.disabled.contains(&key);
            if self
                .pages
                .skills
                .installed
                .iter()
                .any(|item| item.key == key)
            {
                entry.freshness = self
                    .pages
                    .skills
                    .freshness
                    .get(&key)
                    .copied()
                    .unwrap_or(SkillFreshness::UpToDate);
            } else {
                entry.freshness = SkillFreshness::Local;
            }
        }
        entries.splice(0..0, self.instruction_entries());
        self.inspect_entries(&mut entries);
        if let Some(review) = &self.pages.skills.review
            && !entries.iter().any(|entry| entry.path == review.path)
        {
            self.pages.skills.review = None;
        }
        self.pages.skills.entries = entries;
        self.pages.skills.loaded_for = Some(self.ws.cwd.clone());
        self.pages.skills.selected = 0;
    }

    /// Force the next read to rescan (a plugin changed what it contributes).
    pub(crate) fn skills_invalidate(&mut self) {
        self.pages.skills.loaded_for = None;
    }

    fn skills_ensure_loaded(&mut self) {
        if self.pages.skills.loaded_for.as_deref() != Some(self.ws.cwd.as_path()) {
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

    pub fn skills_tab(&self) -> SkillTab {
        self.pages.skills.tab
    }

    pub fn skills_set_tab(&mut self, tab: SkillTab) {
        self.pages.skills.tab = tab;
        self.pages.skills.selected = 0;
    }

    /// Leave the user's home out of the list: captures must not show this machine's skills.
    pub(crate) fn skills_ignore_user(&mut self) {
        self.pages.skills.ignore_user = true;
    }

    /// True when the Remove button of the skill at `path` waits for its confirming press.
    pub fn skills_remove_armed(&self, path: &str) -> bool {
        self.pages.skills.remove_armed.as_deref() == Some(path)
    }

    /// The row's Remove button: the first press arms it, the second moves the skill to the Trash.
    pub fn skills_remove_press(&mut self, path: &str) {
        if !self.skills_remove_armed(path) {
            self.pages.skills.remove_armed = Some(path.to_owned());
            return;
        }
        self.pages.skills.remove_armed = None;
        if let Err(message) = self.skills_remove_path(path) {
            self.status = StatusMessage::error(message);
        }
    }

    /// Move the user or workspace skill (its folder) or command (its file) at `path` to the
    /// Trash; `/undelete` brings it back. Returns what was removed.
    ///
    /// # Errors
    ///
    /// The reason nothing was removed.
    pub fn skills_remove_path(&mut self, path: &str) -> Result<PathBuf, String> {
        self.skills_ensure_loaded();
        let entry = self
            .pages
            .skills
            .entries
            .iter()
            .find(|entry| entry.path.to_string_lossy() == path)
            .cloned()
            .ok_or_else(|| crate::i18n::tr("fixup.skills.remove_unknown"))?;
        if entry.scope == SkillScope::Plugin {
            return Err(crate::i18n::tr("fixup.skills.remove_plugin"));
        }
        let target = match entry.kind {
            SkillKind::Skill => entry.path.parent().map(Path::to_path_buf),
            SkillKind::Command => Some(entry.path.clone()),
            // Project instructions are the repository's own files, not something installed.
            SkillKind::Instructions => None,
        }
        .ok_or_else(|| crate::i18n::tr("fixup.skills.remove_unknown"))?;
        let trash = self
            .files
            .trash_dir
            .clone()
            .ok_or_else(|| crate::i18n::tr("fixup.skills.remove_no_trash"))?;
        let trashed =
            crate::file_trash::move_to_trash(&target, &trash).map_err(|err| match err {
                crate::file_trash::TrashError::Unavailable => {
                    crate::i18n::tr("fixup.skills.remove_no_trash")
                }
                crate::file_trash::TrashError::Failed(reason) => reason,
            })?;
        self.files.remember_trashed(trashed);
        self.pages.skills.installed.retain(|item| item.key != path);
        self.pages.skills.disabled.remove(path);
        self.skills_save_disabled();
        self.refresh_skills();
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "fixup.skills.removed",
            &[("name", crate::i18n::Arg::Str(&entry.name))],
        ));
        Ok(target)
    }

    /// Open the share dialog for the selected skill (or the first visible one).
    pub fn skills_share_current(&mut self) -> Option<String> {
        let entries = self.skills_visible();
        let path = entries
            .get(self.pages.skills.selected)
            .filter(|entry| entry.kind != SkillKind::Instructions)
            .or_else(|| {
                entries
                    .iter()
                    .find(|entry| entry.kind != SkillKind::Instructions)
            })
            .map(|entry| entry.path.to_string_lossy().into_owned())?;
        self.skills_share_path(&path)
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
            .filter(|entry| match self.pages.skills.tab {
                SkillTab::All => true,
                SkillTab::Home => entry.scope == SkillScope::User,
                SkillTab::Workspace => entry.scope == SkillScope::Workspace,
                SkillTab::Bundled => entry.freshness != SkillFreshness::Local,
                SkillTab::Plugins => entry.scope == SkillScope::Plugin,
                SkillTab::SharedLinks => false,
            })
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query)
                    || entry.source.contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Every skill and command found, unfiltered (the Settings list).
    pub fn skills_all(&self) -> Vec<SkillEntry> {
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.kind != SkillKind::Instructions)
            .cloned()
            .collect()
    }

    /// Everything the page lists, instruction files included.
    pub(crate) fn skills_listed(&self) -> &[SkillEntry] {
        &self.pages.skills.entries
    }

    /// Enabled skill entries (not custom commands) for slash suggestions.
    pub(crate) fn skills_enabled_skills(&self) -> Vec<SkillEntry> {
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.kind == SkillKind::Skill && entry.enabled && !entry.review.held)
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
        let installed = || {
            self.pages
                .skills
                .entries
                .iter()
                .filter(|entry| entry.kind != SkillKind::Instructions)
        };
        (
            installed().filter(|entry| entry.enabled).count(),
            installed().count(),
        )
    }

    /// Select the visible entry at `index` (keyboard and click highlight).
    pub fn skills_select(&mut self, index: usize) {
        self.skills_ensure_loaded();
        let count = self.skills_visible().len();
        if count > 0 {
            self.pages.skills.selected = index.min(count.saturating_sub(1));
        }
    }

    pub(crate) fn skills_set_filter(&mut self, filter: SkillFilter) {
        self.pages.skills.filter = filter;
        self.pages.skills.selected = 0;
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
        if self.pages.skills.entries.iter().any(|entry| {
            entry.kind == SkillKind::Instructions && entry.path.to_string_lossy() == path
        }) {
            return;
        }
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
        let base = self.ws.cwd.join(lumen_core::paths::LUMEN_DIR);
        let (target, text) = match kind {
            SkillKind::Instructions => return None,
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
                        &(target
                            .strip_prefix(&self.ws.cwd)
                            .unwrap_or(&target)
                            .display()),
                    )),
                ),
            ],
        ));
        self.save();
        Some(target)
    }

    /// Open the install dialog.
    pub fn skills_install_open(&mut self) {
        self.pages.skills.install_open = true;
        self.pages.skills.install_source.set_text("");
        self.pages.skills.share_path = None;
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
    }

    pub fn skills_install_is_open(&self) -> bool {
        self.pages.skills.install_open
    }

    pub fn skills_install_close(&mut self) {
        self.pages.skills.install_open = false;
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
    }

    pub fn skills_install_field(&self) -> &lumen_core::textfield::TextField {
        &self.pages.skills.install_source
    }

    pub fn skills_install_field_mut(&mut self) -> &mut lumen_core::textfield::TextField {
        &mut self.pages.skills.install_source
    }

    pub fn skills_install_set_source(&mut self, source: &str) {
        let field = &mut self.pages.skills.install_source;
        field.set_text(source);
        field.move_doc_end(false);
    }

    pub fn skills_install_source(&self) -> String {
        self.pages.skills.install_source.text().to_owned()
    }

    /// Submit the install dialog: fetch a trust preview first; the preview dialog's trust
    /// action performs the actual install (never clones/copies straight from the URL field).
    pub fn skills_install_submit(&mut self) {
        if self.pages.skills.import_preview.is_some() {
            self.skills_import_trust();
            return;
        }
        let source = self.pages.skills.install_source.text().trim().to_owned();
        if source.is_empty() {
            self.pages.skills.import_error =
                Some(crate::i18n::tr("korean.msg.enter_a_source_path_or_git_url"));
            return;
        }
        self.skills_import_preview_task();
    }

    /// Install a skill from a local path or git URL into the workspace `.lumen/skills` root.
    pub fn skills_install_from(&mut self, source: &str) -> Result<PathBuf, String> {
        self.skills_ensure_disabled();
        let source = source.trim();
        if source.is_empty() {
            return Err(crate::i18n::tr("korean.msg.enter_a_source_path_or_git_url"));
        }
        let git_source = skills_is_git_source(source);
        let mut staging: Option<PathBuf> = None;
        let (origin_dir, commit) = if git_source {
            let staging_dir = self.host.data_dir.join(format!(
                "skills-staging-{}",
                lumen_core::timeutil::now_secs()
            ));
            let _ = fs::remove_dir_all(&staging_dir);
            let commit = skills_git_clone(source, &staging_dir)?;
            staging = Some(staging_dir.clone());
            (staging_dir, commit)
        } else {
            let path = PathBuf::from(source);
            if !path.exists() {
                return Err(crate::i18n::tr_with(
                    "korean.msg.source_does_not_exist",
                    &[("source", &source)],
                ));
            }
            (path, String::new())
        };
        let skill_dir = match find_skill_dir(&origin_dir) {
            Some(dir) => dir,
            None => {
                if let Some(staging) = &staging {
                    let _ = fs::remove_dir_all(staging);
                }
                return Err(crate::i18n::tr(
                    "korean.msg.no_skill_md_found_in_the_source",
                ));
            }
        };
        let skill_file = skill_dir.join("SKILL.md");
        let meta_text = fs::read_to_string(&skill_file).unwrap_or_default();
        let (front, _) = split_frontmatter(&meta_text);
        let name = frontmatter_value(&front, "name")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| {
                skill_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "skill".to_owned())
            });
        let hash = skill_fingerprint(&skill_dir.join("SKILL.md"));
        let base = self
            .ws
            .cwd
            .join(lumen_core::paths::LUMEN_DIR)
            .join("skills");
        let (slug, dest) = unique_install_destination(&base, &name);
        let _ = slug;
        if let Err(err) = fs::create_dir_all(&dest) {
            if let Some(staging) = &staging {
                let _ = fs::remove_dir_all(staging);
            }
            return Err(crate::i18n::tr_with(
                "korean.msg.could_not_create",
                &[("dest", &dest.display()), ("err", &err)],
            ));
        }
        let copy_result = copy_skill_dir(&skill_dir, &dest);
        if let Some(staging) = &staging {
            let _ = fs::remove_dir_all(staging);
        }
        copy_result?;
        // A new install: an approval left by a skill removed from this folder does not apply.
        let _ = self.content_pins().forget(&content_pins::skill_key(&dest));
        let target = dest.join("SKILL.md");
        let key = target.to_string_lossy().into_owned();
        let entry = InstalledSkill {
            key: key.clone(),
            source: source.to_owned(),
            commit,
            hash,
            checked_unix: lumen_core::timeutil::now_secs(),
        };
        self.pages.skills.installed.retain(|item| item.key != key);
        self.pages.skills.installed.push(entry);
        self.pages
            .skills
            .freshness
            .insert(key, SkillFreshness::UpToDate);
        self.skills_save_disabled();
        self.skills_refresh();
        self.save();
        Ok(target)
    }

    /// Check every installed skill against its source. Local paths compare content; git sources
    /// ask `git ls-remote` for the current HEAD. Blocks on the network: the window uses
    /// [`State::skills_check_updates_task`].
    pub fn skills_check_updates(&mut self) -> usize {
        self.skills_ensure_disabled();
        let installed = self.pages.skills.installed.clone();
        let results = installed
            .iter()
            .map(|item| (item.key.clone(), skills_probe_latest(item)))
            .collect();
        self.skills_apply_check(results)
    }

    /// [`State::skills_check_updates`] off the UI thread: sources are probed on workers (three at
    /// a time) and the result lands on a later tick.
    pub fn skills_check_updates_task(&mut self) {
        self.skills_ensure_disabled();
        let installed = self.pages.skills.installed.clone();
        if installed.is_empty() {
            self.skills_apply_check(Vec::new());
            return;
        }
        self.spawn_task(
            "skills",
            move || skills_probe_all(installed),
            |state, results| {
                state.skills_apply_check(results);
            },
        );
    }

    /// Record probe results (`key`, latest commit or fingerprint) and report the count.
    fn skills_apply_check(&mut self, results: Vec<(String, Option<String>)>) -> usize {
        let mut updates = 0usize;
        let now = lumen_core::timeutil::now_secs();
        for (key, latest) in results {
            let Some(item) = self
                .pages
                .skills
                .installed
                .iter_mut()
                .find(|known| known.key == key)
            else {
                continue;
            };
            let git = skills_is_git_source(&item.source);
            let changed = latest.as_deref().is_some_and(|value| {
                if git {
                    !value.is_empty() && value != item.commit
                } else {
                    value != item.hash
                }
            });
            item.checked_unix = now;
            let fresh = if changed {
                updates += 1;
                SkillFreshness::UpdateAvailable
            } else {
                SkillFreshness::UpToDate
            };
            self.pages.skills.freshness.insert(key, fresh);
        }
        self.skills_save_disabled();
        for entry in &mut self.pages.skills.entries {
            let key = entry.path.to_string_lossy().into_owned();
            if let Some(fresh) = self.pages.skills.freshness.get(&key) {
                entry.freshness = *fresh;
            }
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.skill_updates_found_n",
            &[("n", crate::i18n::Arg::Usize(updates))],
        ));
        updates
    }

    pub fn skills_freshness_for(&self, path: &str) -> SkillFreshness {
        self.pages
            .skills
            .freshness
            .get(path)
            .copied()
            .unwrap_or(SkillFreshness::Local)
    }

    pub fn skills_is_installed(&self, path: &str) -> bool {
        self.pages
            .skills
            .installed
            .iter()
            .any(|item| item.key == path)
    }

    /// Reinstall an installed skill from its recorded source, replacing the local copy. Blocks on
    /// the network for a git source: the window uses [`State::skills_update_path_task`].
    pub fn skills_update_path(&mut self, path: &str) -> bool {
        self.skills_ensure_disabled();
        let Some(meta) = self.skills_installed_meta(path) else {
            return false;
        };
        let fetched = skills_fetch_update(&meta.source, &self.skills_update_staging());
        self.skills_finish_update(path, meta, fetched)
    }

    /// [`State::skills_update_path`] with the clone on a worker thread.
    pub fn skills_update_path_task(&mut self, path: &str) -> bool {
        self.skills_ensure_disabled();
        let Some(meta) = self.skills_installed_meta(path) else {
            return false;
        };
        let staging = self.skills_update_staging();
        let source = meta.source.clone();
        let path = path.to_owned();
        self.spawn_task(
            "skills",
            move || skills_fetch_update(&source, &staging),
            move |state, fetched| {
                state.skills_finish_update(&path, meta, fetched);
            },
        );
        true
    }

    fn skills_installed_meta(&self, path: &str) -> Option<InstalledSkill> {
        self.pages
            .skills
            .installed
            .iter()
            .find(|item| item.key == path)
            .cloned()
    }

    fn skills_update_staging(&self) -> PathBuf {
        self.host.data_dir.join(format!(
            "skills-update-{}",
            lumen_core::timeutil::now_secs()
        ))
    }

    /// Copy a fetched source over the installed skill and record it.
    fn skills_finish_update(
        &mut self,
        path: &str,
        meta: InstalledSkill,
        fetched: Option<SkillFetch>,
    ) -> bool {
        let Some(fetch) = fetched else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.skill_update_failed"));
            return false;
        };
        let staging = fetch.staging.clone();
        let cleanup = || {
            if let Some(staging) = &staging {
                let _ = fs::remove_dir_all(staging);
            }
        };
        let Some(skill_dir) = find_skill_dir(&fetch.origin) else {
            cleanup();
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.skill_update_failed"));
            return false;
        };
        let Some(dest) = Path::new(path).parent().map(Path::to_path_buf) else {
            cleanup();
            return false;
        };
        // A SKILL.md that no longer matches what was installed was edited here: keep that copy.
        let edited =
            !meta.hash.is_empty() && skill_fingerprint(&dest.join("SKILL.md")) != meta.hash;
        let backup = edited.then(|| {
            let name = dest.file_name().unwrap_or_default().to_string_lossy();
            self.host
                .data_dir
                .join("skill-backups")
                .join(format!("{name}-{}", lumen_core::timeutil::now_secs()))
        });
        // Approve what is installed now if it was never seen, so the new contents are compared.
        let pin_key = content_pins::skill_key(&dest);
        if let Some(installed) = Snapshot::of_dir(&dest) {
            let _ = self.content_pins().check(pin_key.clone(), installed, &dest);
        }
        let copied = replace_skill_dir(&skill_dir, &dest, backup.as_deref());
        let commit = if fetch.staging.is_some() {
            fetch.commit
        } else {
            meta.commit.clone()
        };
        let hash = skill_fingerprint(&dest.join("SKILL.md"));
        cleanup();
        if copied.is_err() {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.skill_update_failed"));
            return false;
        }
        if let Some(existing) = self
            .pages
            .skills
            .installed
            .iter_mut()
            .find(|item| item.key == path)
        {
            existing.commit = commit;
            existing.hash = hash;
            existing.checked_unix = lumen_core::timeutil::now_secs();
        }
        self.pages
            .skills
            .freshness
            .insert(path.to_owned(), SkillFreshness::UpToDate);
        self.skills_save_disabled();
        self.skills_refresh();
        let held = Snapshot::of_dir(&dest)
            .is_none_or(|now| self.content_pins().check(pin_key, now, &dest).held());
        self.status = StatusMessage::success(match &backup {
            Some(kept) => crate::i18n::tr_with(
                "state_fix.skill.updated_backup",
                &[("path", &kept.display())],
            ),
            None if held => crate::i18n::tr("sidebar_home.pins.updated_review"),
            None => crate::i18n::tr("state.msg.skill_updated"),
        });
        self.save();
        true
    }

    /// Publish a skill as a redacted immutable bundle and copy its link/path. A destination or
    /// packaging failure is reported and leaves the raw SKILL.md untouched (never exported raw).
    pub fn skills_share_path(&mut self, path: &str) -> Option<String> {
        let skill = Path::new(path);
        if !skill.is_file() {
            return None;
        }
        self.publish_skill_path(path)
    }

    pub fn skills_share_path_open(&self) -> Option<&str> {
        self.pages.skills.share_path.as_deref()
    }

    pub fn skills_close_share(&mut self) {
        self.pages.skills.share_path = None;
    }

    /// Editing keys for the open Skills install dialog; true when consumed.
    pub(crate) fn skills_page_key(&mut self, key: &KeyInput) -> bool {
        if !self.pages.skills.install_open {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            self.pages.skills.install_open = false;
            return true;
        }
        if matches!(key, KeyInput::Enter) {
            self.skills_install_submit();
            return true;
        }
        crate::composer_field::field::edit_field_key(&mut self.pages.skills.install_source, key)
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
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.skills_refresh();
        self.route_to_page(crate::pages::PageKind::Skills);
        self.set_focus(FocusArea::Chat);
        self.save();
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
    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    pub(crate) fn scene_skills(&mut self) {
        // The scene installs and mutates skills on disk; parallel scene renders (dark, light, ko,
        // determinism shards) must not share one fixture directory.
        static SCENE_SKILLS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _scene_guard = SCENE_SKILLS_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _file_guard = lumen_core::fsutil::FileLock::acquire(
            &std::env::temp_dir().join("lumen-scene-skills.lock"),
            std::time::Duration::from_secs(30),
        );
        // Never write fixtures into a source checkout: when the working directory
        // sits inside a git worktree (tests, tooling), use a stable temp folder.
        let inside_checkout = self.ws.cwd.ancestors().any(|dir| dir.join(".git").exists());
        let root = if inside_checkout {
            std::env::temp_dir().join("lumen-scene-workspace")
        } else {
            self.ws.cwd.join("scene-workspace")
        };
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
        self.ws.cwd = root.clone();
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
        // Seed one installed skill with an available update: install from a local source, then
        // change the source and run the freshness check. Clear any copy a previous scene run left.
        let dest_root = root.join(lumen_core::paths::LUMEN_DIR).join("skills");
        if let Ok(entries) = fs::read_dir(&dest_root) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("release-digest")
                {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
        let mut installed_clean = false;
        if let Some(store_path) = self
            .pages
            .skills
            .installed
            .iter()
            .position(|item| item.key.contains("release-digest"))
        {
            let _ = store_path;
            installed_clean = true;
        }
        if installed_clean {
            self.pages
                .skills
                .installed
                .retain(|item| !item.key.contains("release-digest"));
            self.skills_save_disabled();
        }
        let source = root.join("sources").join("release-digest");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: release-digest\ndescription: Summarize merged changes into a release digest.\n---\n\nDraft the release digest.\n",
        );
        let _ = self.skills_install_from(&source.to_string_lossy());
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: release-digest\ndescription: Summarize merged changes into a release digest.\n---\n\nDraft the release digest with owners and links.\n",
        );
        let _ = self.skills_check_updates();
        self.pages.skills.install_open = false;
        self.pages.skills.share_path = None;
        self.pages.skills.filter = SkillFilter::All;
        self.pages.skills.selected = 0;
        self.route_to_page(crate::pages::PageKind::Skills);
    }
}

fn skills_is_git_source(source: &str) -> bool {
    source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("ssh://")
        || source.starts_with("file://")
        || source.starts_with("git@")
        || source.ends_with(".git")
}

fn find_skill_dir(root: &Path) -> Option<PathBuf> {
    if root.is_file() {
        return (root.file_name().is_some_and(|n| n == "SKILL.md")).then(|| {
            root.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| root.to_path_buf())
        });
    }
    if !root.is_dir() {
        return None;
    }
    if root.join("SKILL.md").is_file() {
        return Some(root.to_path_buf());
    }
    let mut dirs = sorted_children(root);
    dirs.sort();
    dirs.into_iter()
        .find(|child| child.is_dir() && child.join("SKILL.md").is_file())
}

fn skill_fingerprint(file: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let bytes = fs::read(file).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn unique_install_destination(base: &Path, name: &str) -> (String, PathBuf) {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("skill");
    }
    for index in 1..=9999usize {
        let candidate = if index == 1 {
            slug.clone()
        } else {
            format!("{slug}-{index}")
        };
        let path = base.join(&candidate);
        if !path.exists() {
            return (candidate, path);
        }
    }
    (slug.clone(), base.join(slug))
}

/// Replace the folder `dest` with a copy of `src`. The new copy is complete before the old folder
/// moves, so a failure leaves the installed skill as it was. The old folder is copied to `backup`
/// when one is given.
fn replace_skill_dir(src: &Path, dest: &Path, backup: Option<&Path>) -> Result<(), String> {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let next = dest.with_file_name(format!(".{name}.update"));
    let old = dest.with_file_name(format!(".{name}.previous"));
    let _ = fs::remove_dir_all(&next);
    let _ = fs::remove_dir_all(&old);
    let result = (|| {
        fs::create_dir_all(&next).map_err(|err| err.to_string())?;
        copy_skill_dir(src, &next)?;
        if dest.exists() {
            if let Some(backup) = backup {
                fs::create_dir_all(backup).map_err(|err| err.to_string())?;
                copy_skill_dir(dest, backup)?;
            }
            fs::rename(dest, &old).map_err(|err| err.to_string())?;
        }
        fs::rename(&next, dest).map_err(|err| {
            let _ = fs::rename(&old, dest);
            err.to_string()
        })
    })();
    let _ = fs::remove_dir_all(&next);
    if dest.exists() {
        let _ = fs::remove_dir_all(&old);
    }
    result
}

fn copy_skill_dir(src: &Path, dst: &Path) -> Result<(), String> {
    fn walk(src: &Path, dst: &Path, copied: &mut usize, depth: usize) -> Result<(), String> {
        if *copied >= 200 || depth > 12 {
            return Ok(());
        }
        let entries = fs::read_dir(src).map_err(|err| {
            crate::i18n::tr_with("korean.msg.could_not_read_source", &[("err", &err)])
        })?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == ".git" {
                continue;
            }
            let from = entry.path();
            let to = dst.join(&name);
            let meta = fs::symlink_metadata(&from).map_err(|err| {
                crate::i18n::tr_with(
                    "korean.msg.could_not_stat",
                    &[("from", &from.display()), ("err", &err)],
                )
            })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                fs::create_dir_all(&to).map_err(|err| {
                    crate::i18n::tr_with(
                        "korean.msg.could_not_create_2",
                        &[("to", &to.display()), ("err", &err)],
                    )
                })?;
                walk(&from, &to, copied, depth + 1)?;
            } else if meta.is_file() {
                fs::copy(&from, &to).map_err(|err| {
                    crate::i18n::tr_with(
                        "korean.msg.could_not_copy",
                        &[("from", &from.display()), ("err", &err)],
                    )
                })?;
                *copied += 1;
            }
        }
        Ok(())
    }
    let mut copied = 0usize;
    walk(src, dst, &mut copied, 0)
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

    #[test]
    fn skills_install_from_path_checks_freshness_updates_and_shares() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-skills", "skills-install");
        let ws = dir.join("ws");
        let _ = fs::create_dir_all(&ws);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let source = dir.join("upstream/my-skill");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Installed skill\n---\nBody\n",
        );
        let target = state
            .skills_install_from(&source.to_string_lossy())
            .expect("install local skill");
        assert!(target.is_file(), "{}", target.display());
        let key = target.to_string_lossy().into_owned();
        state.skills_refresh();
        let entry = state
            .skills_visible()
            .into_iter()
            .find(|entry| entry.name == "my-skill")
            .expect("installed entry");
        assert_eq!(entry.freshness, SkillFreshness::UpToDate);
        assert!(state.skills_is_installed(&key));
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Installed skill\n---\nChanged body\n",
        );
        assert_eq!(state.skills_check_updates(), 1);
        state.skills_refresh();
        assert_eq!(
            state.skills_freshness_for(&key),
            SkillFreshness::UpdateAvailable
        );
        assert!(state.skills_update_path(&key));
        let updated = fs::read_to_string(&target).unwrap_or_default();
        assert!(updated.contains("Changed body"), "{updated}");
        assert_eq!(state.skills_freshness_for(&key), SkillFreshness::UpToDate);
        let share = state.skills_share_path(&key).expect("share file");
        assert!(Path::new(&share).is_file(), "{share}");
        assert_eq!(state.skills_share_path_open(), Some(share.as_str()));
        state.skills_close_share();
        assert!(state.skills_share_path_open().is_none());
    }

    #[test]
    fn skills_update_checks_run_on_a_worker_and_land_on_a_poll() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-skills", "skills-task");
        let ws = dir.join("ws");
        let _ = fs::create_dir_all(&ws);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let source = dir.join("upstream/task-skill");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: task-skill\ndescription: Installed skill\n---\nBody\n",
        );
        let target = state
            .skills_install_from(&source.to_string_lossy())
            .expect("install local skill");
        let key = target.to_string_lossy().into_owned();
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: task-skill\ndescription: Installed skill\n---\nChanged\n",
        );
        state.skills_check_updates_task();
        assert!(
            state.has_running_tasks(),
            "the check runs off the UI thread"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while state.has_running_tasks() && std::time::Instant::now() < deadline {
            state.poll_tasks();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            state.skills_freshness_for(&key),
            SkillFreshness::UpdateAvailable
        );
    }

    #[test]
    fn a_failed_skill_copy_keeps_the_installed_folder() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-skills", "replace");
        let dest = dir.join("skill");
        let _ = fs::create_dir_all(&dest);
        let _ = fs::write(dest.join("SKILL.md"), "installed");
        assert!(replace_skill_dir(&dir.join("gone"), &dest, None).is_err());
        let kept = fs::read_to_string(dest.join("SKILL.md")).unwrap_or_default();
        assert_eq!(kept, "installed");

        let source = dir.join("new");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(source.join("SKILL.md"), "updated");
        let backup = dir.join("backup");
        assert!(replace_skill_dir(&source, &dest, Some(&backup)).is_ok());
        let now = fs::read_to_string(dest.join("SKILL.md")).unwrap_or_default();
        assert_eq!(now, "updated");
        let saved = fs::read_to_string(backup.join("SKILL.md")).unwrap_or_default();
        assert_eq!(saved, "installed");
    }
}
