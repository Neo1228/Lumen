//! Finding agent CLIs: PATH lookup with aliases and required commands, the usual install folders
//! a GUI-launched app misses, the login shell's PATH, and `--version`.
//!
//! Lookup is explicit about its inputs (`path_var`, extra folders, platform) so tests run against a
//! temporary directory of fake scripts. Version probes run on at most three workers, each bounded
//! by a timeout and an output cap.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use lumen_core::proc::{CaptureLimits, WaitOutcome, capture};

use crate::spec::{AgentSpec, Platform};

/// How long one `--version` probe may run.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Version output kept from one probe.
const PROBE_BYTES: usize = 4_096;
/// Probes running at the same time.
const PROBE_WORKERS: usize = 3;
/// How long asking the login shell for its PATH may take.
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(4);

/// What detection found for one agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Detected {
    /// Not probed yet.
    #[default]
    Checking,
    /// Not found.
    Missing,
    /// The launch mode is not offered on this platform.
    Unsupported,
    /// Found. `command` is the name that matched (the primary one or an alias).
    Installed {
        path: PathBuf,
        command: &'static str,
        /// `--version` output parsed to a dotted version; `None` when it failed or printed none.
        version: Option<String>,
    },
}

impl Detected {
    #[must_use]
    pub const fn installed(&self) -> bool {
        matches!(self, Self::Installed { .. })
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Installed { path, .. } => Some(path),
            _ => None,
        }
    }

    #[must_use]
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Installed { version, .. } => version.as_deref(),
            _ => None,
        }
    }
}

/// Where to look.
#[derive(Clone, Debug)]
pub struct Search {
    /// A `PATH`-style list.
    pub path_var: String,
    /// Folders tried after `path_var`.
    pub extra: Vec<PathBuf>,
    pub platform: Platform,
}

impl Search {
    /// The process PATH, the login shell's PATH and the usual install folders.
    #[must_use]
    pub fn from_environment(home: Option<&Path>) -> Self {
        let mut path_var = std::env::var(lumen_core::env::PATH).unwrap_or_default();
        let mut extra = common_install_dirs(home);
        if let Some(login) = login_shell_path() {
            extra.extend(std::env::split_paths(&login));
        }
        if path_var.is_empty() && cfg!(unix) {
            path_var = "/usr/bin:/bin".to_owned();
        }
        Self {
            path_var,
            extra,
            platform: Platform::current(),
        }
    }
}

/// Folders agent CLIs commonly install into when PATH misses them (an app started from the dock).
#[must_use]
pub fn common_install_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = home {
        for sub in [
            ".local/bin",
            ".cargo/bin",
            ".bun/bin",
            ".npm-global/bin",
            ".claude/local",
            ".volta/bin",
            ".local/share/mise/shims",
            ".opencode/bin",
            ".cursor/bin",
            ".kiro/bin",
            ".factory/bin",
        ] {
            dirs.push(home.join(sub));
        }
    }
    dirs
}

/// The `PATH` a login shell exports, asked once and cached. `None` on Windows, without `$SHELL`
/// or when the shell does not answer in time.
#[must_use]
pub fn login_shell_path() -> Option<String> {
    static CACHE: LazyLock<Option<String>> = LazyLock::new(ask_login_shell);
    CACHE.clone()
}

fn ask_login_shell() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var_os("SHELL")?;
    // A fixed script: nothing from the caller reaches the shell.
    let mut child = Command::new(shell)
        .args(["-lc", "printf %s \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout: LOGIN_SHELL_TIMEOUT,
            max_bytes: 16_384,
            grace: Duration::from_millis(150),
            timeout_grace: Duration::from_millis(150),
        },
    );
    if !matches!(captured.outcome, WaitOutcome::Exited(status) if status.success()) {
        return None;
    }
    let text = String::from_utf8_lossy(&captured.stdout).trim().to_owned();
    // Rc files may print a banner: keep only the last line that looks like a PATH.
    let line = text.lines().rev().find(|line| line.contains('/'))?;
    Some(line.to_owned())
}

/// File names that can start `program` on `platform` (PATHEXT on Windows).
#[must_use]
pub fn candidate_names(program: &str, platform: Platform) -> Vec<String> {
    if platform == Platform::Windows {
        vec![
            format!("{program}.exe"),
            format!("{program}.cmd"),
            format!("{program}.bat"),
            format!("{program}.com"),
            program.to_owned(),
        ]
    } else {
        vec![program.to_owned()]
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// First executable named `program` in `search.path_var`, then in `search.extra`.
#[must_use]
pub fn find_program(program: &str, search: &Search) -> Option<PathBuf> {
    let names = candidate_names(program, search.platform);
    let dirs = std::env::split_paths(&search.path_var).chain(search.extra.iter().cloned());
    for dir in dirs {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in &names {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Find `spec` without running it: the first detect command present, and every required command.
#[must_use]
pub fn locate(spec: &AgentSpec, search: &Search) -> Option<(PathBuf, &'static str)> {
    if !spec.supported_on(search.platform) {
        return None;
    }
    if spec
        .required
        .iter()
        .any(|command| find_program(command, search).is_none())
    {
        return None;
    }
    spec.detect
        .iter()
        .find_map(|command| find_program(command, search).map(|path| (path, *command)))
}

/// First dotted version in `--version` output (`claude 2.1.0 (Claude Code)` -> `2.1.0`).
#[must_use]
pub fn parse_version(output: &str) -> Option<String> {
    for line in output.lines() {
        for raw in line.split_whitespace() {
            let trimmed = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
            let token = trimmed.strip_prefix('v').unwrap_or(trimmed);
            let core = token.split('-').next().unwrap_or(token);
            let mut parts = core.split('.');
            let first = parts.next().unwrap_or_default();
            let second = parts.next().unwrap_or_default();
            if first.is_empty()
                || second.is_empty()
                || !first.bytes().all(|b| b.is_ascii_digit())
                || !second.bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            if parts.any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            return Some(token.trim_end_matches('.').to_owned());
        }
    }
    None
}

/// Compare dotted versions numerically; non-numeric parts (`-beta.1`) are ignored.
#[must_use]
pub fn version_at_least(installed: &str, minimum: &str) -> bool {
    let parse = |text: &str| -> Vec<u64> {
        text.split('-')
            .next()
            .unwrap_or(text)
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(installed), parse(minimum));
    for index in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(index).copied().unwrap_or(0),
            b.get(index).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    true
}

/// Spawn, retrying a few times on "text file busy": a binary that was written a moment ago (an
/// installer or self-update) can still be held open for writing by a forked child.
fn spawn_retrying(
    mut spawn: impl FnMut() -> std::io::Result<std::process::Child>,
) -> Option<std::process::Child> {
    for attempt in 0..40 {
        match spawn() {
            Ok(child) => return Some(child),
            Err(err) if err.raw_os_error() == Some(26) && attempt < 39 => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }
    None
}

/// Run `program --version` and parse the result.
#[must_use]
pub fn probe_version(program: &Path, timeout: Duration) -> Option<String> {
    let mut child = spawn_retrying(|| {
        Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    })?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: PROBE_BYTES,
            grace: Duration::from_millis(150),
            timeout_grace: Duration::from_millis(150),
        },
    );
    if !matches!(captured.outcome, WaitOutcome::Exited(status) if status.success()) {
        return None;
    }
    let output = format!(
        "{}\n{}",
        String::from_utf8_lossy(&captured.stdout),
        String::from_utf8_lossy(&captured.stderr)
    );
    parse_version(&output)
}

/// Detect every catalog agent. Missing ones cost one PATH walk; found ones run `--version` once
/// per distinct binary on at most three workers.
#[must_use]
pub fn detect_all(search: &Search, timeout: Duration) -> Vec<Detected> {
    detect_specs(&crate::plugin::all_specs(), search, timeout)
}

/// Detect exactly `specs` (the answer is in the same order).
#[must_use]
pub fn detect_specs(
    specs: &[&'static AgentSpec],
    search: &Search,
    timeout: Duration,
) -> Vec<Detected> {
    let located: Vec<Option<(PathBuf, &'static str)>> =
        specs.iter().map(|spec| locate(spec, search)).collect();
    let mut paths: Vec<PathBuf> = Vec::new();
    for (path, _) in located.iter().flatten() {
        if !paths.contains(path) {
            paths.push(path.clone());
        }
    }
    let queue: Mutex<VecDeque<PathBuf>> = Mutex::new(paths.into());
    let versions: Mutex<BTreeMap<PathBuf, Option<String>>> = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..PROBE_WORKERS {
            scope.spawn(|| {
                loop {
                    let next = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop_front();
                    let Some(path) = next else { break };
                    let version = probe_version(&path, timeout);
                    versions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(path, version);
                }
            });
        }
    });
    let versions = versions
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    specs
        .iter()
        .zip(located)
        .map(|(spec, found)| match found {
            Some((path, command)) => {
                let version = versions.get(&path).cloned().flatten();
                Detected::Installed {
                    path,
                    command,
                    version,
                }
            }
            None if !spec.supported_on(search.platform) => Detected::Unsupported,
            None => Detected::Missing,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing_reads_common_outputs() {
        assert_eq!(
            parse_version("2.1.0 (Claude Code)\n").as_deref(),
            Some("2.1.0")
        );
        assert_eq!(parse_version("codex-cli 0.50.0").as_deref(), Some("0.50.0"));
        assert_eq!(parse_version("v1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(
            parse_version("gemini 0.1.5-beta.1").as_deref(),
            Some("0.1.5-beta.1")
        );
        assert_eq!(parse_version("no version here"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn version_comparison_is_numeric() {
        assert!(version_at_least("0.126.0", "0.126.0"));
        assert!(version_at_least("0.130.1", "0.126.0"));
        assert!(version_at_least("1.0.0", "0.126.9"));
        assert!(!version_at_least("0.99.0", "0.126.0"));
        assert!(!version_at_least("2.0", "2.0.1"));
        assert!(version_at_least("2.0.0-beta.1", "2.0.0"));
    }

    #[test]
    fn windows_candidates_follow_pathext() {
        let names = candidate_names("claude", Platform::Windows);
        assert_eq!(names[0], "claude.exe");
        assert!(names.contains(&"claude.cmd".to_owned()));
        assert_eq!(candidate_names("claude", Platform::Linux), ["claude"]);
    }

    #[test]
    fn install_dirs_cover_the_user_bins() {
        let dirs = common_install_dirs(Some(Path::new("/home/u")));
        assert!(dirs.contains(&PathBuf::from("/home/u/.local/bin")));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert_eq!(common_install_dirs(None).len(), 2);
    }
}
