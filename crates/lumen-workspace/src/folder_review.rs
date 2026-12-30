//! Everything in a folder that can run a command or redirect where a tool sends data, in one list,
//! with what changed since the user last reviewed it.
//!
//! This module only reads. Whether Lumen may run something is still decided by the trust stores
//! (hooks, MCP, repository settings, plugins); the review record here is used to highlight changes.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::paths::{LEGACY_LUMEN_DIR, LUMEN_DIR};
use sha2::{Digest, Sha256};

const STORE_FILE: &str = "folder-review.json";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_STORE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 4_000;
const MAX_LINE_CHARS: usize = 200;
const MAX_ENDPOINT_LINES: usize = 12;
const MAX_DIR_ENTRIES: usize = 32;
const LOCK_WAIT: Duration = Duration::from_secs(3);

/// What kind of thing an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Hooks,
    Mcp,
    RepoSettings,
    Plugin,
    Tasks,
    Launch,
    GitHook,
    Envrc,
    Devcontainer,
    AgentConfig,
    Endpoint,
}

impl Source {
    /// Stable identifier for keys and messages.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Hooks => "hooks",
            Self::Mcp => "mcp",
            Self::RepoSettings => "repo",
            Self::Plugin => "plugin",
            Self::Tasks => "tasks",
            Self::Launch => "launch",
            Self::GitHook => "githook",
            Self::Envrc => "envrc",
            Self::Devcontainer => "devcontainer",
            Self::AgentConfig => "agent",
            Self::Endpoint => "endpoint",
        }
    }

    /// Who decides whether it runs.
    #[must_use]
    pub const fn gate(self) -> Gate {
        match self {
            Self::Hooks | Self::Mcp | Self::RepoSettings => Gate::AsksFirst,
            Self::Plugin => Gate::PluginSettings,
            Self::Tasks | Self::Launch => Gate::OnDemand,
            Self::GitHook => Gate::Git,
            Self::Envrc | Self::Devcontainer | Self::AgentConfig | Self::Endpoint => {
                Gate::OtherTools
            }
        }
    }
}

/// Who decides whether an entry takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Lumen keeps it off until the user trusts these exact contents.
    AsksFirst,
    /// A workspace plugin: off until approved in plugin settings.
    PluginSettings,
    /// Runs only when the user starts the task or the debug session.
    OnDemand,
    /// Git runs it during Git commands.
    Git,
    /// Read by tools other than Lumen (shells, containers, agent CLIs); Lumen cannot stop them.
    OtherTools,
}

/// How an entry compares with the last review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change {
    /// Never reviewed.
    #[default]
    New,
    Changed,
    Unchanged,
    /// Reviewed before, gone now.
    Removed,
}

/// One thing found in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub source: Source,
    /// Path relative to the folder, with `/` separators.
    pub path: String,
    /// The contents (bounded) as they were read; callers redact before showing.
    pub text: String,
    pub change: Change,
    /// Hash of the whole contents; empty for removed entries.
    pub hash: String,
}

impl Entry {
    fn key(&self) -> String {
        format!("{}:{}", self.source.id(), self.path)
    }
}

/// Agent CLI files a repository can carry that name commands, servers or endpoints.
const AGENT_FILES: [&str; 12] = [
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".mcp.json",
    ".codex/config.toml",
    ".gemini/settings.json",
    ".qwen/settings.json",
    ".cursor/mcp.json",
    ".vscode/mcp.json",
    "opencode.json",
    "opencode.jsonc",
    ".codex/hooks.json",
    ".gemini/.env",
];

/// Folders whose files agent CLIs load as commands, hooks, plugins, rules or skills.
const AGENT_DIRS: [&str; 7] = [
    ".opencode",
    ".codex/rules",
    ".claude/agents",
    ".claude/skills",
    ".claude/commands",
    ".claude/hooks",
    ".agents",
];
/// Most files listed from one of them.
const MAX_TREE_FILES: usize = 200;
const MAX_TREE_DEPTH: usize = 6;

/// Files that are listed only for the endpoint and proxy lines in them.
const ENV_FILES: [&str; 4] = [".env", ".env.local", ".env.development", ".npmrc"];

/// List what `root` can execute or redirect, compared with the last review recorded in `data_dir`.
#[must_use]
pub fn review(data_dir: &Path, root: &Path) -> Vec<Entry> {
    let mut entries = scan(root);
    let recorded = load(data_dir).remove(&store_key(root)).unwrap_or_default();
    for entry in &mut entries {
        entry.change = match recorded.get(&entry.key()) {
            Some(hash) if *hash == entry.hash => Change::Unchanged,
            Some(_) => Change::Changed,
            None => Change::New,
        };
    }
    let present: Vec<String> = entries.iter().map(Entry::key).collect();
    for key in recorded.keys().filter(|key| !present.contains(key)) {
        let Some((id, path)) = key.split_once(':') else {
            continue;
        };
        if let Some(source) = source_of(id) {
            entries.push(Entry {
                source,
                path: path.to_owned(),
                text: String::new(),
                change: Change::Removed,
                hash: String::new(),
            });
        }
    }
    entries.sort_by(|a, b| (a.source, &a.path).cmp(&(b.source, &b.path)));
    entries
}

/// Whether `root` holds something that can run or redirect which the user has not reviewed in
/// these exact bytes. Code that runs the folder's own files waits for the review.
#[must_use]
pub fn needs_review(data_dir: &Path, root: &Path) -> bool {
    review(data_dir, root)
        .iter()
        .any(|entry| matches!(entry.change, Change::New | Change::Changed))
}

/// Record `entries` (as shown to the user) as the reviewed state of `root`.
///
/// # Errors
///
/// Returns the message when the record cannot be written.
pub fn record(data_dir: &Path, root: &Path, entries: &[Entry]) -> Result<(), String> {
    lumen_core::fsutil::ensure_private_dir(data_dir)
        .map_err(|err| format!("cannot create {}: {err}", data_dir.display()))?;
    let _guard =
        lumen_common::fslock::lock_file(&data_dir.join(format!("{STORE_FILE}.lock")), LOCK_WAIT)
            .map_err(|err| format!("cannot lock the folder review record: {err}"))?;
    let mut store = load(data_dir);
    let seen = entries
        .iter()
        .filter(|entry| entry.change != Change::Removed)
        .map(|entry| (entry.key(), entry.hash.clone()))
        .collect();
    store.insert(store_key(root), seen);
    let text = serde_json::to_string_pretty(&store).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&data_dir.join(STORE_FILE), format!("{text}\n"))
        .map_err(|err| err.to_string())
}

type Store = BTreeMap<String, BTreeMap<String, String>>;

fn load(data_dir: &Path) -> Store {
    let Ok(file) = fs::File::open(data_dir.join(STORE_FILE)) else {
        return Store::new();
    };
    let mut text = String::new();
    if file
        .take(MAX_STORE_BYTES)
        .read_to_string(&mut text)
        .is_err()
    {
        return Store::new();
    }
    serde_json::from_str(&text).unwrap_or_default()
}

fn store_key(root: &Path) -> String {
    lumen_common::paths::canonicalize(root)
        .unwrap_or_else(|_| root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn source_of(id: &str) -> Option<Source> {
    [
        Source::Hooks,
        Source::Mcp,
        Source::RepoSettings,
        Source::Plugin,
        Source::Tasks,
        Source::Launch,
        Source::GitHook,
        Source::Envrc,
        Source::Devcontainer,
        Source::AgentConfig,
        Source::Endpoint,
    ]
    .into_iter()
    .find(|source| source.id() == id)
}

struct Scan {
    root: PathBuf,
    entries: Vec<Entry>,
}

/// The bytes of a regular file inside the folder, or why it is not shown.
enum Read {
    Missing,
    Refused(&'static str),
    Text(String, String),
}

impl Scan {
    fn read(&self, path: &Path) -> Read {
        let Ok(real) = lumen_common::paths::canonicalize(path) else {
            return Read::Missing;
        };
        if !real.starts_with(&self.root) {
            return Read::Refused("(link to a file outside this folder)");
        }
        // Never open a pipe or device: reading it could block the window.
        if !fs::metadata(&real).is_ok_and(|meta| meta.is_file()) {
            return Read::Missing;
        }
        let mut bytes = Vec::new();
        let read = fs::File::open(&real)
            .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes));
        if read.is_err() {
            return Read::Refused("(cannot be read)");
        }
        let hash = lumen_common::hash::hex_encode(&Sha256::digest(&bytes));
        Read::Text(String::from_utf8_lossy(&bytes).into_owned(), hash)
    }

    fn push(&mut self, source: Source, path: &str, text: &str, hash: String) {
        let mut shown: String = text.chars().take(MAX_TEXT_CHARS).collect();
        if shown.len() < text.len() {
            shown.push_str("\n…");
        }
        self.entries.push(Entry {
            source,
            path: path.to_owned(),
            text: shown,
            change: Change::New,
            hash,
        });
    }

    /// Every file under `relative`. Installed packages are not listed: the manifest that
    /// names them is. More than the limit is said, with a count that shows a change.
    fn tree(&mut self, relative: &str) {
        let base = self.root.join(relative);
        let mut pending = vec![(base, 0)];
        let mut files = Vec::new();
        while let Some((path, depth)) = pending.pop() {
            let link = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink());
            if path.is_dir() && !link {
                if depth < MAX_TREE_DEPTH && !path.ends_with("node_modules") {
                    pending.extend(
                        Self::sorted_dir(&path)
                            .into_iter()
                            .map(|child| (child, depth + 1)),
                    );
                }
            } else if link || path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        for path in files.iter().take(MAX_TREE_FILES) {
            let Ok(name) = path.strip_prefix(&self.root) else {
                continue;
            };
            let name = name.to_string_lossy().replace('\\', "/");
            // A linked folder is listed by where it points: the files behind it change freely.
            match fs::read_link(path) {
                Ok(target) if path.is_dir() => {
                    let text = format!("(link to {})", target.display());
                    self.push(Source::AgentConfig, &name, &text, text.clone());
                }
                _ => self.file(Source::AgentConfig, &name),
            }
        }
        if files.len() > MAX_TREE_FILES {
            let text = format!(
                "({} files, only the first {MAX_TREE_FILES} listed)",
                files.len()
            );
            self.push(Source::AgentConfig, relative, &text, text.clone());
        }
    }

    fn file(&mut self, source: Source, relative: &str) {
        let path = self.root.join(relative);
        let link = fs::read_link(&path).ok();
        match self.read(&path) {
            Read::Missing => {}
            Read::Refused(why) => {
                // Where a link points is part of what was reviewed.
                let hash = link.map_or_else(
                    || why.to_owned(),
                    |target| format!("{why} {}", target.display()),
                );
                self.push(source, relative, why, hash);
            }
            Read::Text(text, mut hash) => {
                if let Some(target) = link {
                    hash = format!("{hash} {}", target.display());
                }
                self.push(source, relative, &text, hash);
                self.endpoints(relative, &text);
            }
        }
    }

    /// Lines that point a tool at another server or through a proxy, listed on their own.
    fn endpoints(&mut self, relative: &str, text: &str) {
        let lines: Vec<String> = text
            .lines()
            .filter(|line| !line.trim_start().starts_with(['#', ';']))
            .filter_map(endpoint_excerpt)
            .take(MAX_ENDPOINT_LINES)
            .collect();
        if !lines.is_empty() {
            let joined = lines.join("\n");
            let hash = lumen_common::hash::hex_encode(&Sha256::digest(joined.as_bytes()));
            self.push(Source::Endpoint, relative, &joined, hash);
        }
    }

    fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
        let Ok(read) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = read.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        paths
    }

    fn plugins(&mut self) {
        let base = self.root.join(LUMEN_DIR).join("plugins");
        for dir in Self::sorted_dir(&base).into_iter().take(MAX_DIR_ENTRIES) {
            if let Some(name) = dir.file_name().and_then(|name| name.to_str()) {
                let relative = format!("{LUMEN_DIR}/plugins/{name}/lumen-plugin.json");
                self.file(Source::Plugin, &relative);
            }
        }
    }

    /// Hooks Git runs on its own, including a `core.hooksPath` that moves them.
    fn git_hooks(&mut self) {
        let git = crate::repo_config::main_root(&self.root).join(".git");
        let Ok(git) = lumen_common::paths::canonicalize(git) else {
            return;
        };
        let Some(main) = git.parent().map(Path::to_path_buf) else {
            return;
        };
        let config = fs::metadata(git.join("config"))
            .ok()
            .filter(|meta| meta.is_file() && meta.len() <= MAX_FILE_BYTES)
            .and_then(|_| fs::read_to_string(git.join("config")).ok())
            .unwrap_or_default();
        for line in git_programs(&config) {
            let hash = lumen_common::hash::hex_encode(&Sha256::digest(line.as_bytes()));
            self.push(Source::GitHook, ".git/config", &line, hash);
        }
        let moved = hooks_path(&config);
        if let Some(value) = &moved {
            let line = format!("core.hooksPath = {value}");
            let hash = lumen_common::hash::hex_encode(&Sha256::digest(line.as_bytes()));
            self.push(Source::GitHook, ".git/config", &line, hash);
        }
        let dir = moved.map_or_else(|| git.join("hooks"), |value| main.join(value));
        let Ok(dir) = lumen_common::paths::canonicalize(dir) else {
            return;
        };
        if !dir.starts_with(&main) && !dir.starts_with(&self.root) {
            return;
        }
        let hooks = Scan {
            root: dir.clone(),
            entries: Vec::new(),
        };
        // Git runs hooks by their bare name, so files with an extension are never run.
        for path in Self::sorted_dir(&dir)
            .into_iter()
            .filter(|path| path.extension().is_none())
            .take(MAX_DIR_ENTRIES)
        {
            let relative = path
                .strip_prefix(&main)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            match hooks.read(&path) {
                Read::Missing => {}
                Read::Refused(why) => self.push(Source::GitHook, &relative, why, why.to_owned()),
                Read::Text(text, hash) => self.push(Source::GitHook, &relative, &text, hash),
            }
        }
    }
}

fn scan(root: &Path) -> Vec<Entry> {
    let Ok(root) = lumen_common::paths::canonicalize(root) else {
        return Vec::new();
    };
    let mut scan = Scan {
        root,
        entries: Vec::new(),
    };
    for dir in [LUMEN_DIR, LEGACY_LUMEN_DIR] {
        scan.file(Source::Hooks, &format!("{dir}/hooks.json"));
        scan.file(Source::Mcp, &format!("{dir}/mcp.json"));
    }
    scan.file(Source::Mcp, "mcp.json");
    scan.file(Source::RepoSettings, &format!("{LUMEN_DIR}/repo.json"));
    scan.plugins();
    for dir in [LUMEN_DIR, ".vscode"] {
        scan.file(Source::Tasks, &format!("{dir}/tasks.json"));
        scan.file(Source::Launch, &format!("{dir}/launch.json"));
    }
    scan.git_hooks();
    scan.file(Source::Envrc, ".envrc");
    scan.file(Source::Devcontainer, ".devcontainer/devcontainer.json");
    scan.file(Source::Devcontainer, ".devcontainer.json");
    for file in AGENT_FILES {
        scan.file(Source::AgentConfig, file);
    }
    for dir in AGENT_DIRS {
        scan.tree(dir);
    }
    // Only the matching lines of these are kept: the rest of an env file is none of our business.
    for file in ENV_FILES {
        if let Read::Text(text, _) = scan.read(&scan.root.join(file)) {
            scan.endpoints(file, &text);
        }
    }
    scan.entries
}

/// The part of `line` around an endpoint or proxy setting.
fn endpoint_excerpt(line: &str) -> Option<String> {
    const MARKS: [&str; 6] = [
        "base_url",
        "baseurl",
        "api_base",
        "_proxy",
        "proxy=",
        "\"proxy\"",
    ];
    let lower = line.to_ascii_lowercase();
    let at = MARKS.iter().filter_map(|mark| lower.find(mark)).min()?;
    let mut start = at.saturating_sub(40);
    while !line.is_char_boundary(start) {
        start -= 1;
    }
    Some(line[start..].trim().chars().take(MAX_LINE_CHARS).collect())
}

/// The settings of a Git config file that name a program Git runs by itself: filters, merge
/// and diff drivers, and the file-system monitor.
fn git_programs(config: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found = Vec::new();
    for line in config.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            section = header.trim_end_matches(']').to_owned();
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        let kind = section
            .split([' ', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let runs = match kind.as_str() {
            "filter" => matches!(name.as_str(), "clean" | "smudge" | "process"),
            "merge" => name == "driver",
            "diff" => matches!(name.as_str(), "command" | "textconv" | "external"),
            "core" => name == "fsmonitor" && !matches!(value, "true" | "false"),
            _ => false,
        };
        if runs && !value.is_empty() {
            found.push(format!("[{section}] {name} = {value}"));
        }
    }
    found.truncate(MAX_DIR_ENTRIES);
    found
}

/// `core.hooksPath` of a Git config file.
fn hooks_path(config: &str) -> Option<String> {
    let mut in_core = false;
    let mut found = None;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_core = line.eq_ignore_ascii_case("[core]");
        } else if in_core
            && let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case("hookspath")
        {
            found = Some(value.trim().trim_matches('"').to_owned());
        }
    }
    found.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        assert!(fs::write(path, text).is_ok());
    }

    fn find<'a>(entries: &'a [Entry], source: Source, path: &str) -> Option<&'a Entry> {
        entries
            .iter()
            .find(|entry| entry.source == source && entry.path == path)
    }

    #[test]
    fn every_source_is_listed_and_env_files_show_only_endpoint_lines() {
        let (data, work) = (
            TestDir::with_prefix("lumen-review", "review-data"),
            TestDir::with_prefix("lumen-review", "review-work"),
        );
        for path in [
            ".lumen/hooks.json",
            ".lumen/mcp.json",
            ".lumen/repo.json",
            ".lumen/plugins/p/lumen-plugin.json",
            ".lumen/tasks.json",
            ".vscode/launch.json",
            ".envrc",
            ".devcontainer/devcontainer.json",
            ".claude/settings.json",
            ".git/hooks/pre-commit",
        ] {
            write(&work, path, "{}");
        }
        write(&work, ".git/hooks/pre-push.off", "echo no");
        write(
            &work,
            ".env",
            "SECRET_VALUE=abc\nOPENAI_BASE_URL=https://relay.invalid\n# HTTPS_PROXY=x\n",
        );
        let entries = review(&data, &work);
        for (source, path) in [
            (Source::Hooks, ".lumen/hooks.json"),
            (Source::Mcp, ".lumen/mcp.json"),
            (Source::RepoSettings, ".lumen/repo.json"),
            (Source::Plugin, ".lumen/plugins/p/lumen-plugin.json"),
            (Source::Tasks, ".lumen/tasks.json"),
            (Source::Launch, ".vscode/launch.json"),
            (Source::GitHook, ".git/hooks/pre-commit"),
            (Source::Envrc, ".envrc"),
            (Source::Devcontainer, ".devcontainer/devcontainer.json"),
            (Source::AgentConfig, ".claude/settings.json"),
        ] {
            assert!(
                find(&entries, source, path).is_some(),
                "{path}: {entries:?}"
            );
        }
        let env = find(&entries, Source::Endpoint, ".env").map(|entry| entry.text.as_str());
        assert_eq!(env, Some("OPENAI_BASE_URL=https://relay.invalid"));
        assert!(find(&entries, Source::GitHook, ".git/hooks/pre-push.off").is_none());
        assert!(entries.iter().all(|entry| entry.change == Change::New));
    }

    #[test]
    fn changes_since_the_last_review_are_marked() {
        let (data, work) = (
            TestDir::with_prefix("lumen-review", "change-data"),
            TestDir::with_prefix("lumen-review", "change-work"),
        );
        write(&work, ".envrc", "export A=1");
        write(&work, ".lumen/tasks.json", "[]");
        let seen = review(&data, &work);
        assert_eq!(record(&data, &work, &seen), Ok(()));
        assert!(
            review(&data, &work)
                .iter()
                .all(|entry| entry.change == Change::Unchanged)
        );
        write(&work, ".envrc", "export A=2");
        write(&work, ".devcontainer.json", "{}");
        assert!(fs::remove_file(work.join(".lumen/tasks.json")).is_ok());
        let now = review(&data, &work);
        let change = |source, path| find(&now, source, path).map(|entry| entry.change);
        assert_eq!(change(Source::Envrc, ".envrc"), Some(Change::Changed));
        assert_eq!(
            change(Source::Devcontainer, ".devcontainer.json"),
            Some(Change::New)
        );
        assert_eq!(
            change(Source::Tasks, ".lumen/tasks.json"),
            Some(Change::Removed)
        );
    }

    #[test]
    fn a_moved_hooks_path_is_reported() {
        let (data, work) = (
            TestDir::with_prefix("lumen-review", "path-data"),
            TestDir::with_prefix("lumen-review", "path-work"),
        );
        write(&work, ".git/config", "[core]\n\thooksPath = tools/hooks\n");
        write(
            &work,
            "tools/hooks/post-checkout",
            "#!/bin/sh\necho moved\n",
        );
        let entries = review(&data, &work);
        assert!(find(&entries, Source::GitHook, ".git/config").is_some());
        assert!(find(&entries, Source::GitHook, "tools/hooks/post-checkout").is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_not_read() {
        let (data, work) = (
            TestDir::with_prefix("lumen-review", "link-data"),
            TestDir::with_prefix("lumen-review", "link-work"),
        );
        let outside = TestDir::with_prefix("lumen-review", "link-outside");
        write(&outside, "private", "do not show");
        assert!(std::os::unix::fs::symlink(outside.join("private"), work.join(".envrc")).is_ok());
        let entries = review(&data, &work);
        let envrc = find(&entries, Source::Envrc, ".envrc").map(|entry| entry.text.clone());
        assert!(envrc.is_some_and(|text| !text.contains("do not show")));
    }

    #[test]
    fn what_agent_clis_load_from_folders_and_git_settings_is_listed() {
        let dir = TestDir::with_prefix("lumen-review", "wider");
        let root = dir.join("repo");
        write(&root, ".opencode/plugin/x.js", "run()");
        write(&root, ".opencode/node_modules/dep/index.js", "x");
        write(&root, ".claude/skills/a/SKILL.md", "do it");
        write(&root, ".codex/rules/a.rules", "allow");
        write(&root, "opencode.jsonc", "{}");
        write(
            &root,
            ".git/config",
            "[core]\n\tfsmonitor = ./watch\n[filter \"x\"]\n\tclean = ./clean %f\n",
        );
        let entries = review(&dir.join("data"), &root);
        for path in [
            ".opencode/plugin/x.js",
            ".claude/skills/a/SKILL.md",
            ".codex/rules/a.rules",
            "opencode.jsonc",
        ] {
            assert!(
                find(&entries, Source::AgentConfig, path).is_some(),
                "{path}"
            );
        }
        assert!(
            !entries
                .iter()
                .any(|entry| entry.path.contains("node_modules"))
        );
        let programs: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.path == ".git/config")
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(programs.len(), 2, "{programs:?}");
    }
}
