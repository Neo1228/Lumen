//! Per-repository settings in `.lumen/repo.json`: default base branch, setup script with its
//! timeout, include globs copied into new worktrees, and sparse-checkout presets.
//!
//! The file lives in the repository, so a clone can carry it. Its setup script only runs after
//! the user trusts that exact file: the grant is kept in the data directory, keyed by the
//! canonical repository root and bound to the SHA-256 of the bytes the user reviewed.

use crate::hooks;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::worktree::validate_branch_name;

/// File name under `.lumen` that holds the repository settings.
pub const REPO_FILE: &str = "repo.json";
/// Trust grants for repository settings, beside the other stores in the data directory.
const TRUST_FILE: &str = "repo-trust.json";
const MAX_BYTES: u64 = 64 * 1024;
const MAX_TRUST_BYTES: u64 = 256 * 1024;
const MAX_BASE_CHARS: usize = 200;
const MAX_SCRIPT_CHARS: usize = 4_000;
const MAX_GLOBS: usize = 64;
const MAX_GLOB_CHARS: usize = 200;
const MAX_PRESETS: usize = 16;
const MAX_PRESET_NAME_CHARS: usize = 48;
pub(crate) const MAX_PRESET_PATHS: usize = 32;
const DEFAULT_SETUP_TIMEOUT_SECS: u32 = 300;
const MAX_SETUP_TIMEOUT_SECS: u32 = 3_600;

/// One named sparse-checkout selection: a label and the repository paths it checks out.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SparsePreset {
    pub name: String,
    pub paths: Vec<String>,
}

fn default_timeout_seconds() -> u32 {
    DEFAULT_SETUP_TIMEOUT_SECS
}

/// The repository settings as stored in `.lumen/repo.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoSettings {
    /// Branch or ref new worktrees of this repository start from; empty means ask git.
    pub default_base: String,
    /// Prefix of the branches a task across projects creates here (for example `feat/`);
    /// empty uses the Git settings prefix.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub branch_prefix: String,
    /// Shell command run inside each new worktree after checkout; empty runs nothing.
    pub setup_script: String,
    #[serde(default = "default_timeout_seconds")]
    pub setup_timeout_seconds: u32,
    /// Shell command run inside a worktree before it is removed; a failure keeps
    /// the worktree. Shares the setup timeout.
    pub archive_script: String,
    /// Globs of repository files copied into each new worktree.
    pub include_globs: Vec<String>,
    /// Named sparse-checkout path selections offered when creating a worktree.
    pub sparse_presets: Vec<SparsePreset>,
    /// Variables for terminals, agents and scripts of this repository. The file is committed, so
    /// these are not for secrets.
    pub env: BTreeMap<String, String>,
    /// Command the Run button of a worktree starts, for example a dev server on `$LUMEN_PORT`.
    pub run_script: String,
}

impl Default for RepoSettings {
    fn default() -> Self {
        Self {
            default_base: String::new(),
            branch_prefix: String::new(),
            setup_script: String::new(),
            setup_timeout_seconds: DEFAULT_SETUP_TIMEOUT_SECS,
            archive_script: String::new(),
            include_globs: Vec::new(),
            sparse_presets: Vec::new(),
            env: BTreeMap::new(),
            run_script: String::new(),
        }
    }
}

impl RepoSettings {
    /// The setup script timeout, clamped to the accepted range.
    #[must_use]
    pub fn setup_timeout(&self) -> Duration {
        let seconds = if self.setup_timeout_seconds == 0 {
            DEFAULT_SETUP_TIMEOUT_SECS
        } else {
            self.setup_timeout_seconds.min(MAX_SETUP_TIMEOUT_SECS)
        };
        Duration::from_secs(u64::from(seconds))
    }

    /// Drop values outside the bounds and trim surrounding whitespace.
    pub fn normalize(&mut self) {
        self.default_base = self
            .default_base
            .trim()
            .chars()
            .take(MAX_BASE_CHARS)
            .collect();
        self.branch_prefix = self
            .branch_prefix
            .trim()
            .chars()
            .take(MAX_BASE_CHARS)
            .collect();
        self.setup_script = self
            .setup_script
            .trim()
            .chars()
            .take(MAX_SCRIPT_CHARS)
            .collect();
        self.archive_script = self
            .archive_script
            .trim()
            .chars()
            .take(MAX_SCRIPT_CHARS)
            .collect();
        if self.setup_timeout_seconds == 0 {
            self.setup_timeout_seconds = DEFAULT_SETUP_TIMEOUT_SECS;
        }
        self.setup_timeout_seconds = self.setup_timeout_seconds.min(MAX_SETUP_TIMEOUT_SECS);
        let globs: Vec<String> = self
            .include_globs
            .drain(..)
            .map(|glob| glob.trim().chars().take(MAX_GLOB_CHARS).collect::<String>())
            .filter(|glob| !glob.is_empty())
            .take(MAX_GLOBS)
            .collect();
        self.include_globs = globs;
        let mut seen = std::collections::BTreeSet::new();
        let presets: Vec<SparsePreset> = self
            .sparse_presets
            .drain(..)
            .filter_map(|preset| {
                let name = preset
                    .name
                    .trim()
                    .chars()
                    .take(MAX_PRESET_NAME_CHARS)
                    .collect::<String>();
                if name.is_empty() || !seen.insert(name.to_ascii_lowercase()) {
                    return None;
                }
                let paths: Vec<String> = preset
                    .paths
                    .into_iter()
                    .map(|path| path.trim().to_owned())
                    .filter(|path| validates_sparse_path(path).is_ok())
                    .take(MAX_PRESET_PATHS)
                    .collect();
                (!paths.is_empty()).then_some(SparsePreset { name, paths })
            })
            .take(MAX_PRESETS)
            .collect();
        self.sparse_presets = presets;
        self.run_script = self
            .run_script
            .trim()
            .chars()
            .take(MAX_SCRIPT_CHARS)
            .collect();
        self.env = std::mem::take(&mut self.env)
            .into_iter()
            .filter(|(name, value)| {
                crate::worktree_env::valid_name(name)
                    && value.chars().count() <= crate::worktree_env::MAX_VALUE_CHARS
            })
            .take(crate::worktree_env::MAX_VARS)
            .collect();
    }
}

/// Why `settings` cannot be saved as written, when something is out of range.
///
/// # Errors
///
/// Returns a short sentence naming the first problem.
pub fn validate(settings: &RepoSettings) -> Result<(), String> {
    if settings.default_base.chars().count() > MAX_BASE_CHARS {
        return Err(format!(
            "default base branch is longer than {MAX_BASE_CHARS} characters"
        ));
    }
    if !settings.default_base.trim().is_empty() {
        validate_branch_name(settings.default_base.trim())
            .map_err(|reason| format!("default base branch: {reason}"))?;
    }
    if !settings.branch_prefix.is_empty() {
        validate_branch_name(&format!("{}task", settings.branch_prefix))
            .map_err(|reason| format!("task branch prefix: {reason}"))?;
    }
    if settings.setup_script.chars().count() > MAX_SCRIPT_CHARS {
        return Err(format!(
            "setup script is longer than {MAX_SCRIPT_CHARS} characters"
        ));
    }
    if settings.archive_script.chars().count() > MAX_SCRIPT_CHARS {
        return Err(format!(
            "archive script is longer than {MAX_SCRIPT_CHARS} characters"
        ));
    }
    if settings.run_script.chars().count() > MAX_SCRIPT_CHARS {
        return Err(format!(
            "run script is longer than {MAX_SCRIPT_CHARS} characters"
        ));
    }
    if settings.env.len() > crate::worktree_env::MAX_VARS
        || settings
            .env
            .keys()
            .any(|name| !crate::worktree_env::valid_name(name))
    {
        return Err("environment variables have an invalid name or are too many".to_owned());
    }
    if settings.setup_timeout_seconds == 0
        || settings.setup_timeout_seconds > MAX_SETUP_TIMEOUT_SECS
    {
        return Err(format!(
            "setup timeout must be 1..{MAX_SETUP_TIMEOUT_SECS} seconds"
        ));
    }
    if settings.include_globs.len() > MAX_GLOBS {
        return Err(format!("at most {MAX_GLOBS} include globs are accepted"));
    }
    if let Some(glob) = settings
        .include_globs
        .iter()
        .find(|glob| glob.trim().is_empty() || glob.chars().count() > MAX_GLOB_CHARS)
    {
        return Err(format!(
            "include glob `{glob}` must be 1..{MAX_GLOB_CHARS} characters"
        ));
    }
    if settings.sparse_presets.len() > MAX_PRESETS {
        return Err(format!("at most {MAX_PRESETS} sparse presets are accepted"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for preset in &settings.sparse_presets {
        let name = preset.name.trim();
        if name.is_empty() || name.chars().count() > MAX_PRESET_NAME_CHARS {
            return Err(format!(
                "sparse preset name must be 1..{MAX_PRESET_NAME_CHARS} characters"
            ));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("sparse preset `{name}` appears more than once"));
        }
        if preset.paths.is_empty() || preset.paths.len() > MAX_PRESET_PATHS {
            return Err(format!(
                "sparse preset `{name}` needs 1..{MAX_PRESET_PATHS} paths"
            ));
        }
        for path in &preset.paths {
            validates_sparse_path(path)
                .map_err(|reason| format!("sparse preset `{name}`: {reason}"))?;
        }
    }
    Ok(())
}

/// Why `path` cannot be a sparse-checkout path, when it cannot.
///
/// # Errors
///
/// Returns a short sentence.
pub fn validates_sparse_path(path: &str) -> Result<(), &'static str> {
    if path.trim().is_empty() || path.chars().count() > 200 {
        return Err("sparse path is empty or too long");
    }
    if path.starts_with('/')
        || path.starts_with('-')
        || path.starts_with('\\')
        || path.contains(':')
    {
        return Err("sparse path must be relative and must not start with '-'");
    }
    if path.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("sparse path must not contain whitespace or control characters");
    }
    if path
        .split(['/', '\\'])
        .any(|part| part == ".." || part == ".git")
    {
        return Err("sparse path must stay inside the repository");
    }
    Ok(())
}

/// The repository settings file path.
#[must_use]
pub fn repo_file(root: &Path) -> PathBuf {
    root.join(lumen_core::paths::LUMEN_DIR).join(REPO_FILE)
}

/// The main checkout of the repository `start` belongs to, found from `.git` without running
/// git: a `.git` directory names its own checkout, and a linked worktree's `.git` file points
/// into `<main>/.git/worktrees/<name>`. Falls back to `start` when no repository is found.
#[must_use]
pub fn main_root(start: &Path) -> PathBuf {
    let start = lumen_common::paths::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let mut current = start.clone();
    loop {
        let dot_git = current.join(".git");
        if dot_git.is_dir() {
            return current;
        }
        if dot_git.is_file() {
            if let Ok(text) = fs::read_to_string(&dot_git)
                && let Some(path) = text
                    .lines()
                    .next()
                    .and_then(|line| line.trim().strip_prefix("gitdir:"))
            {
                let raw = PathBuf::from(path.trim());
                let gitdir = if raw.is_absolute() {
                    raw
                } else {
                    current.join(raw)
                };
                let gitdir = lumen_common::paths::canonicalize(&gitdir).unwrap_or(gitdir);
                if gitdir
                    .parent()
                    .and_then(|parent| parent.file_name())
                    .is_some_and(|name| name == "worktrees")
                    && let Some(root) = gitdir
                        .parent()
                        .and_then(|parent| parent.parent())
                        .and_then(|parent| parent.parent())
                {
                    return root.to_path_buf();
                }
                if gitdir.file_name().is_some_and(|name| name == ".git")
                    && let Some(root) = gitdir.parent()
                {
                    return root.to_path_buf();
                }
            }
            return current;
        }
        if !current.pop() {
            return start;
        }
    }
}

/// Read the settings file; defaults when there is none.
///
/// # Errors
///
/// The file is there but cannot be read, is too large or is not valid JSON (with the line and
/// column).
pub fn read(root: &Path) -> Result<RepoSettings, String> {
    let path = repo_file(root);
    let Some(text) = read_settings_text(root)? else {
        return Ok(RepoSettings::default());
    };
    let mut settings: RepoSettings =
        serde_json::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
    settings.normalize();
    Ok(settings)
}

/// [`read`] for what only uses the settings: an unusable file counts as none.
#[must_use]
pub fn load(root: &Path) -> RepoSettings {
    read(root).unwrap_or_default()
}

/// Validate and write the settings atomically.
///
/// # Errors
///
/// Returns the validation or filesystem message.
pub fn save(root: &Path, settings: &RepoSettings) -> Result<(), String> {
    validate(settings)?;
    // A file with a typo holds work by hand that a save would replace with what was not read.
    read(root)?;
    let path = repo_file(root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_atomic(&path, format!("{text}\n")).map_err(|err| err.to_string())
}

/// How the repository settings file stands with respect to trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustState {
    /// No `.lumen/repo.json` in the repository.
    NoFile,
    /// Present but not granted for its current bytes.
    Pending { changed: bool },
    /// Granted for exactly these bytes.
    Trusted,
}

/// A settings file waiting for the user's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRepoTrust {
    /// Canonical repository root.
    pub root: PathBuf,
    pub fingerprint: String,
    /// The bytes the user is asked to review.
    pub text: String,
    /// A grant existed for other contents.
    pub changed: bool,
}

fn trust_path(data_dir: &Path) -> PathBuf {
    data_dir.join(TRUST_FILE)
}

fn load_grants(data_dir: &Path) -> BTreeMap<String, String> {
    lumen_common::store_file::load_json_capped(&trust_path(data_dir), MAX_TRUST_BYTES)
}

fn save_grants(data_dir: &Path, grants: &BTreeMap<String, String>) -> Result<(), String> {
    lumen_core::fsutil::ensure_private_dir(data_dir)
        .map_err(|err| format!("cannot create {}: {err}", data_dir.display()))?;
    let text = serde_json::to_string_pretty(grants).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&trust_path(data_dir), format!("{text}\n"))
        .map_err(|err| err.to_string())
}

fn fingerprint(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    lumen_common::hash::hex_encode(&hasher.finalize())
}

fn canonical_root(root: &Path) -> Result<PathBuf, String> {
    lumen_common::paths::canonicalize(root)
        .map_err(|err| format!("cannot resolve repository {}: {err}", root.display()))
}

/// Read the settings file when it is small enough to review.
fn read_settings_text(root: &Path) -> Result<Option<String>, String> {
    let path = repo_file(root);
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot read {}: {err}", path.display())),
    };
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{} is larger than {MAX_BYTES} bytes",
            path.display()
        ));
    }
    fs::read_to_string(&path)
        .map(Some)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))
}

/// How `.lumen/repo.json` of `root` stands against the grants in `data_dir`.
///
/// # Errors
///
/// Returns a message when the file could not be read.
pub fn trust_state(data_dir: &Path, root: &Path) -> Result<TrustState, String> {
    let Some(text) = read_settings_text(root)? else {
        return Ok(TrustState::NoFile);
    };
    let canonical = canonical_root(root)?;
    let grants = load_grants(data_dir);
    let key = canonical.to_string_lossy().into_owned();
    match grants.get(&key) {
        Some(granted) if *granted == fingerprint(&text) => Ok(TrustState::Trusted),
        Some(_) => Ok(TrustState::Pending { changed: true }),
        None => Ok(TrustState::Pending { changed: false }),
    }
}

/// The settings file waiting for review, or `None` when absent or already trusted.
#[must_use]
pub fn pending_trust(data_dir: &Path, root: &Path) -> Option<PendingRepoTrust> {
    let text = read_settings_text(root).ok()??;
    let canonical = canonical_root(root).ok()?;
    let grants = load_grants(data_dir);
    let key = canonical.to_string_lossy().into_owned();
    let wanted = fingerprint(&text);
    let granted = grants.get(&key);
    if granted.is_some_and(|granted| *granted == wanted) {
        return None;
    }
    Some(PendingRepoTrust {
        root: canonical,
        fingerprint: wanted,
        text,
        changed: granted.is_some(),
    })
}

/// Grant trust to exactly the bytes `pending` showed. Refused if the file changed meanwhile.
///
/// # Errors
///
/// Returns the message when the file changed or the store cannot be written.
pub fn trust(data_dir: &Path, pending: &PendingRepoTrust) -> Result<(), String> {
    let text = read_settings_text(&pending.root)
        .ok()
        .flatten()
        .ok_or_else(|| "the settings file disappeared while you were deciding".to_owned())?;
    if fingerprint(&text) != pending.fingerprint {
        return Err("the file changed while you were deciding; review it again".to_owned());
    }
    let mut grants = load_grants(data_dir);
    grants.insert(
        pending.root.to_string_lossy().into_owned(),
        pending.fingerprint.clone(),
    );
    save_grants(data_dir, &grants)
}

/// Withdraw the settings trust of `root`.
///
/// # Errors
///
/// Returns the message when the store cannot be written.
pub fn untrust(data_dir: &Path, root: &Path) -> Result<(), String> {
    let canonical = canonical_root(root)?;
    let mut grants = load_grants(data_dir);
    if grants
        .remove(&canonical.to_string_lossy().into_owned())
        .is_some()
    {
        save_grants(data_dir, &grants)?;
    }
    Ok(())
}

/// The settings parsed from the trusted bytes of `.lumen/repo.json`, or `None` when absent,
/// unreadable or untrusted.
#[must_use]
pub fn load_trusted(data_dir: &Path, root: &Path) -> Option<RepoSettings> {
    let text = read_settings_text(root).ok()??;
    let canonical = canonical_root(root).ok()?;
    let grants = load_grants(data_dir);
    let granted = grants.get(&canonical.to_string_lossy().into_owned())?;
    if *granted != fingerprint(&text) {
        return None;
    }
    serde_json::from_str::<RepoSettings>(&text)
        .ok()
        .map(|mut settings| {
            settings.normalize();
            settings
        })
}

/// Run the trusted archive script of `root` inside `worktree` before it is removed.
/// Nothing runs when there is no trusted script or the worktree is already gone.
///
/// # Errors
///
/// Returns the failing command with its last output line.
pub fn run_archive(data_dir: &Path, root: &Path, worktree: &Path) -> Result<(), String> {
    let Some(settings) = load_trusted(data_dir, root) else {
        return Ok(());
    };
    if settings.archive_script.is_empty() || !worktree.is_dir() {
        return Ok(());
    }
    let payload = serde_json::json!({
        "event": hooks::ARCHIVE_EVENT,
        "workspace": worktree.to_string_lossy(),
        "repository": root.to_string_lossy(),
    })
    .to_string();
    let env = crate::worktree_env::env_for(data_dir, worktree);
    let outcome = hooks::run_shell_streaming(
        &hooks::Script {
            cwd: worktree,
            command: &settings.archive_script,
            env: &env,
        },
        hooks::ARCHIVE_EVENT,
        &payload,
        settings.setup_timeout(),
        &std::sync::atomic::AtomicBool::new(false),
        &mut |_, _| {},
    );
    if outcome.ok {
        return Ok(());
    }
    let said = outcome
        .stderr
        .lines()
        .chain(outcome.stdout.lines())
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    Err(format!("archive script failed: {} {said}", outcome.command)
        .trim_end()
        .to_owned())
}

/// Split a comma-separated include-glob list; commas inside `{a,b}` groups stay in one pattern.
#[must_use]
pub fn split_globs(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace = 0usize;
    let mut class = false;
    for ch in raw.chars() {
        match ch {
            '{' if !class => {
                brace += 1;
                current.push(ch);
            }
            '}' if !class => {
                brace = brace.saturating_sub(1);
                current.push(ch);
            }
            '[' if !class => {
                class = true;
                current.push(ch);
            }
            ']' if class => {
                class = false;
                current.push(ch);
            }
            ',' if !class && brace == 0 => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

#[cfg(test)]
mod broken_file_tests {
    use super::*;

    #[test]
    fn a_file_with_a_typo_is_not_saved_over() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-repo-config", "typo");
        let path = repo_file(&dir);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        let typed = "{\n  \"base\": \"main\",\n}\n";
        fs::write(&path, typed).expect("write");
        let refused = save(&dir, &RepoSettings::default()).expect_err("refused");
        assert!(refused.contains("line 3"), "{refused}");
        assert_eq!(fs::read_to_string(&path).expect("read"), typed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    fn root(dir: &TestDir) -> PathBuf {
        let root = dir.join("repo");
        assert!(fs::create_dir_all(&root).is_ok());
        lumen_common::paths::canonicalize(&root).unwrap_or(root)
    }

    #[test]
    fn settings_round_trip_and_ignore_broken_files() {
        let dir = TestDir::new("repo-config");
        let root = root(&dir);
        assert_eq!(load(&root), RepoSettings::default());
        let mut settings = RepoSettings {
            default_base: "  develop  ".into(),
            branch_prefix: " feat/ ".into(),
            setup_script: "npm ci".into(),
            setup_timeout_seconds: 600,
            include_globs: vec![" .env* ".into(), "".into()],
            sparse_presets: vec![SparsePreset {
                name: "docs".into(),
                paths: vec!["docs".into()],
            }],
            archive_script: " ./stop.sh ".into(),
            env: [
                ("GOOD".to_owned(), "1".to_owned()),
                ("bad name".to_owned(), "2".to_owned()),
            ]
            .into(),
            run_script: " npm run dev ".into(),
        };
        settings.normalize();
        assert_eq!(
            settings.default_base, "develop",
            "surrounding whitespace is trimmed"
        );
        assert_eq!(settings.include_globs, [".env*"]);
        assert_eq!(save(&root, &settings), Ok(()));
        let text = fs::read_to_string(repo_file(&root)).unwrap_or_default();
        assert!(text.contains("\"setupTimeoutSeconds\": 600"), "{text}");
        assert!(text.contains("\"sparsePresets\""), "{text}");
        assert_eq!(load(&root), settings);
        assert!(fs::write(repo_file(&root), "{not json").is_ok());
        assert_eq!(load(&root), RepoSettings::default());
        let zero_timeout = RepoSettings {
            setup_timeout_seconds: 0,
            ..RepoSettings::default()
        };
        assert!(validate(&zero_timeout).is_err());
        let too_long = RepoSettings {
            setup_timeout_seconds: 5000,
            ..RepoSettings::default()
        };
        assert!(validate(&too_long).is_err());
        let bad_base = RepoSettings {
            setup_timeout_seconds: 30,
            default_base: "-bad".into(),
            ..RepoSettings::default()
        };
        assert!(validate(&bad_base).is_err());
        let bad_preset = RepoSettings {
            setup_timeout_seconds: 30,
            default_base: "main".into(),
            sparse_presets: vec![SparsePreset {
                name: "x".into(),
                paths: vec!["../outside".into()],
            }],
            ..RepoSettings::default()
        };
        assert!(validate(&bad_preset).is_err());
        let good = RepoSettings {
            sparse_presets: vec![SparsePreset {
                name: "x".into(),
                paths: vec!["docs".into()],
            }],
            ..bad_preset
        };
        assert_eq!(validate(&good), Ok(()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_is_bound_to_the_exact_bytes_and_withdrawn_on_edit() {
        let dir = TestDir::new("repo-trust");
        let data = dir.join("data");
        let root = root(&dir);
        assert_eq!(trust_state(&data, &root), Ok(TrustState::NoFile));
        assert_eq!(pending_trust(&data, &root), None);
        let settings = RepoSettings {
            setup_script: "touch ran".into(),
            ..RepoSettings::default()
        };
        assert_eq!(save(&root, &settings), Ok(()));
        assert_eq!(
            trust_state(&data, &root),
            Ok(TrustState::Pending { changed: false })
        );
        assert_eq!(load_trusted(&data, &root), None);
        let pending = pending_trust(&data, &root).expect("settings offered for review");
        assert!(pending.text.contains("touch ran"));
        assert!(!pending.changed);
        assert_eq!(trust(&data, &pending), Ok(()));
        assert_eq!(trust_state(&data, &root), Ok(TrustState::Trusted));
        assert!(pending_trust(&data, &root).is_none());
        assert_eq!(
            load_trusted(&data, &root).map(|s| s.setup_script),
            Some("touch ran".to_owned())
        );
        // Editing the file revokes the grant until it is reviewed again.
        let changed = RepoSettings {
            setup_script: "touch changed".into(),
            ..settings
        };
        assert_eq!(save(&root, &changed), Ok(()));
        assert_eq!(load_trusted(&data, &root), None);
        assert!(pending_trust(&data, &root).is_some_and(|p| p.changed));
        assert_eq!(untrust(&data, &root), Ok(()));
        assert_eq!(
            trust_state(&data, &root),
            Ok(TrustState::Pending { changed: false })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sparse_paths_reject_windows_drive_and_stream_forms() {
        for bad in [
            "C:/repo/src",
            "C:\\repo\\src",
            "\\\\?\\C:\\repo\\src",
            "//server/share",
            "src/stream:name",
            "../outside",
            "src/../outside",
            "src/.git",
            " leading",
        ] {
            assert!(validates_sparse_path(bad).is_err(), "{bad:?}");
        }
        for good in ["docs", "src/lib.rs", "crates\\provider\\src"] {
            assert_eq!(validates_sparse_path(good), Ok(()), "{good:?}");
        }
    }

    #[test]
    fn main_root_reads_a_crlf_gitdir_pointer() {
        let dir = TestDir::new("repo-main-root");
        let main = dir.join("main");
        let linked = dir.join("linked");
        let gitdir = main.join(".git/worktrees/linked");
        assert!(fs::create_dir_all(&gitdir).is_ok());
        assert!(fs::create_dir_all(&linked).is_ok());
        let relative = "../main/.git/worktrees/linked";
        assert!(fs::write(linked.join(".git"), format!("gitdir: {relative}\r\n")).is_ok());
        assert_eq!(
            main_root(&linked),
            lumen_common::paths::canonicalize(&main).unwrap_or(main)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_refuses_when_the_file_changed_after_review() {
        let dir = TestDir::new("repo-trust-race");
        let data = dir.join("data");
        let root = root(&dir);
        assert_eq!(save(&root, &RepoSettings::default()), Ok(()));
        let pending = pending_trust(&data, &root).expect("pending");
        let other = RepoSettings {
            setup_script: "touch other".into(),
            ..RepoSettings::default()
        };
        assert_eq!(save(&root, &other), Ok(()));
        assert!(trust(&data, &pending).is_err());
        assert_eq!(load_trusted(&data, &root), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn archive_script_runs_only_when_trusted_and_reports_failure() {
        let dir = TestDir::new("repo-archive");
        let data = dir.join("data");
        let root = root(&dir);
        // The script runs in the platform shell: `sh`, or `cmd` on Windows.
        let script = if cfg!(windows) {
            "type nul > archived & echo nope >&2 & exit 3"
        } else {
            "touch archived; echo nope >&2; exit 3"
        };
        let settings = RepoSettings {
            archive_script: script.into(),
            ..RepoSettings::default()
        };
        assert_eq!(save(&root, &settings), Ok(()));
        assert_eq!(run_archive(&data, &root, &root), Ok(()));
        assert!(!root.join("archived").exists());
        let pending = pending_trust(&data, &root).expect("settings offered for review");
        assert_eq!(trust(&data, &pending), Ok(()));
        let failed = run_archive(&data, &root, &root).expect_err("the script fails");
        assert!(failed.ends_with("nope"), "{failed}");
        assert!(root.join("archived").exists());
    }

    #[test]
    fn include_glob_splitting_keeps_brace_groups() {
        assert_eq!(
            split_globs("*.env, config/{a,b}.toml ,[xy].md,"),
            ["*.env", "config/{a,b}.toml", "[xy].md"]
        );
        assert!(split_globs(" ").is_empty());
    }
}
