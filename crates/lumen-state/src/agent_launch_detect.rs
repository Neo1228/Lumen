//! The catalog of agent CLIs Lumen can launch in a terminal tab, and their detection on PATH.
//!
//! Detection runs on a worker (see [`crate::agent_launch`]): each program is looked up in `PATH`
//! and the usual install folders, then `--version` is captured with a short timeout. Probing is
//! bounded to three threads so a slow CLI runtime cannot spike memory or CPU.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use lumen_core::proc::{CaptureLimits, WaitOutcome, capture};

/// How long one `--version` probe may run.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Version output kept from one probe.
const PROBE_BYTES: usize = 4_096;
/// Probes running at the same time.
const PROBE_WORKERS: usize = 3;

/// One CLI agent that can be launched as a terminal tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentCliSpec {
    /// Stable id used in settings and commands.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Executable name on PATH.
    pub program: &'static str,
    /// Command that installs the CLI.
    pub install_hint: &'static str,
    /// Project page, opened from the install card.
    pub homepage: &'static str,
    /// Suggested `--model` values; empty means the CLI picks its own default.
    pub models: &'static [&'static str],
    /// Argument that selects a model, when the CLI supports one.
    pub model_flag: Option<&'static str>,
    /// Put `--` between user arguments and a positional prompt.
    pub prompt_separator: bool,
}

/// Every agent the launcher knows, in the order the catalog lists them.
pub const AGENT_CLIS: [AgentCliSpec; 10] = [
    AgentCliSpec {
        id: "claude",
        name: "Claude",
        program: "claude",
        install_hint: "npm install -g @anthropic-ai/claude-code",
        homepage: "https://claude.ai/code",
        models: &["sonnet", "opus", "haiku"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "codex",
        name: "Codex",
        program: "codex",
        install_hint: "npm install -g @openai/codex",
        homepage: "https://github.com/openai/codex",
        models: &["gpt-5-codex", "gpt-5", "o3"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "gemini",
        name: "Gemini",
        program: "gemini",
        install_hint: "npm install -g @google/gemini-cli",
        homepage: "https://github.com/google-gemini/gemini-cli",
        models: &["gemini-2.5-pro", "gemini-2.5-flash"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "opencode",
        name: "OpenCode",
        program: "opencode",
        install_hint: "npm install -g opencode-ai",
        homepage: "https://opencode.ai",
        models: &[],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "cursor-agent",
        name: "Cursor Agent",
        program: "cursor-agent",
        install_hint: "curl https://cursor.com/install -fsS | bash",
        homepage: "https://cursor.com/cli",
        models: &["auto", "sonnet-4", "gpt-5"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "copilot",
        name: "GitHub Copilot",
        program: "copilot",
        install_hint: "npm install -g @github/copilot",
        homepage: "https://github.com/github/copilot-cli",
        models: &["gpt-5", "claude-sonnet-4"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "droid",
        name: "Droid",
        program: "droid",
        install_hint: "curl -fsSL https://app.factory.ai/cli | sh",
        homepage: "https://factory.ai",
        models: &["claude-sonnet-4", "gpt-5"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "aider",
        name: "Aider",
        program: "aider",
        install_hint: "pip install aider-chat",
        homepage: "https://aider.chat",
        models: &[],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "goose",
        name: "Goose",
        program: "goose",
        install_hint: "curl -fsSL https://github.com/block/goose/releases/download/stable/download_cli.sh | bash",
        homepage: "https://block.github.io/goose",
        models: &[],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
    AgentCliSpec {
        id: "amp",
        name: "Amp",
        program: "amp",
        install_hint: "npm install -g @sourcegraph/amp",
        homepage: "https://ampcode.com",
        models: &["smart", "rush", "deep"],
        model_flag: Some("--model"),
        prompt_separator: true,
    },
];

/// The spec for `id`, if the catalog knows it.
pub fn agent_spec(id: &str) -> Option<&'static AgentCliSpec> {
    AGENT_CLIS.iter().find(|spec| spec.id == id)
}

/// What detection found for one agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentCliStatus {
    /// Not probed yet (the first check is still running).
    #[default]
    Checking,
    /// Not on PATH.
    Missing,
    /// Found on PATH; `version` is `None` when `--version` failed or printed nothing readable.
    Installed {
        path: String,
        version: Option<String>,
    },
}

impl AgentCliStatus {
    pub const fn installed(&self) -> bool {
        matches!(self, Self::Installed { .. })
    }

    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Installed { path, .. } => Some(path),
            Self::Checking | Self::Missing => None,
        }
    }

    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Installed { version, .. } => version.as_deref(),
            Self::Checking | Self::Missing => None,
        }
    }
}

/// Folders CLI agents commonly install into when PATH misses them (launched from a GUI).
pub(crate) fn common_install_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = home {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".bun/bin"));
        dirs.push(home.join(".npm-global/bin"));
        dirs.push(home.join(".claude/local"));
    }
    dirs
}

fn candidate_names(program: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![
            format!("{program}.exe"),
            format!("{program}.cmd"),
            format!("{program}.bat"),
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
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Find `program` in `path_var`, then in `extra` directories.
pub(crate) fn find_program_in(program: &str, path_var: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    let dirs = std::env::split_paths(path_var).chain(extra.iter().cloned());
    for dir in dirs {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in candidate_names(program) {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// First dotted version in `--version` output (`claude 2.1.0 (Claude Code)` -> `2.1.0`).
pub(crate) fn parse_version(output: &str) -> Option<String> {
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

fn probe_version(program: &Path, timeout: Duration) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().ok()?;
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

/// Detect every catalog agent against `path_var` and `extra` folders. Missing agents are
/// `Missing`; found ones run `--version` on at most three workers.
pub(crate) fn detect_clis_in(path_var: &str, extra: &[PathBuf]) -> Vec<AgentCliStatus> {
    detect_clis_in_with_timeout(path_var, extra, PROBE_TIMEOUT)
}

fn detect_clis_in_with_timeout(
    path_var: &str,
    extra: &[PathBuf],
    timeout: Duration,
) -> Vec<AgentCliStatus> {
    let found: Vec<(usize, PathBuf)> = AGENT_CLIS
        .iter()
        .enumerate()
        .filter_map(|(index, spec)| {
            find_program_in(spec.program, path_var, extra).map(|path| (index, path))
        })
        .collect();
    let queue: Mutex<VecDeque<(usize, PathBuf)>> = Mutex::new(found.into());
    let results: Mutex<Vec<AgentCliStatus>> =
        Mutex::new(vec![AgentCliStatus::Missing; AGENT_CLIS.len()]);
    std::thread::scope(|scope| {
        for _ in 0..PROBE_WORKERS {
            scope.spawn(|| {
                loop {
                    let next = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop_front();
                    let Some((index, path)) = next else {
                        break;
                    };
                    let version = probe_version(&path, timeout);
                    let mut out = results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    out[index] = AgentCliStatus::Installed {
                        path: path.to_string_lossy().into_owned(),
                        version,
                    };
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Detect the catalog against the process PATH and the usual install folders.
pub(crate) fn detect_clis() -> Vec<AgentCliStatus> {
    let path_var = std::env::var(lumen_core::env::PATH).unwrap_or_default();
    let home = crate::util::home_dir();
    let extra = common_install_dirs(home.as_deref());
    detect_clis_in(&path_var, &extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_the_supported_agent_clis() {
        let ids: Vec<&str> = AGENT_CLIS.iter().map(|spec| spec.id).collect();
        assert_eq!(
            ids,
            [
                "claude",
                "codex",
                "gemini",
                "opencode",
                "cursor-agent",
                "copilot",
                "droid",
                "aider",
                "goose",
                "amp"
            ]
        );
        for spec in AGENT_CLIS {
            assert!(agent_spec(spec.id).is_some());
            assert!(!spec.install_hint.is_empty());
            assert!(spec.homepage.starts_with("https://"));
        }
        assert!(agent_spec("no-such-agent").is_none());
    }

    #[test]
    fn version_parsing_reads_common_outputs() {
        assert_eq!(
            parse_version("2.1.0 (Claude Code)\n").as_deref(),
            Some("2.1.0")
        );
        assert_eq!(
            parse_version("claude 2.1.0 (Claude Code)").as_deref(),
            Some("2.1.0")
        );
        assert_eq!(parse_version("codex-cli 0.50.0").as_deref(), Some("0.50.0"));
        assert_eq!(parse_version("v1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(
            parse_version("gemini 0.1.5-beta.1").as_deref(),
            Some("0.1.5-beta.1")
        );
        assert_eq!(parse_version("no version here").as_deref(), None);
        assert_eq!(parse_version("").as_deref(), None);
    }

    #[cfg(unix)]
    #[test]
    fn detection_finds_scripts_on_path_and_reads_their_version() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "lumen-agent-detect-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("temp bin");
        for (name, body) in [
            ("claude", "#!/bin/sh\necho '2.1.4 (Claude Code)'\n"),
            ("codex", "#!/bin/sh\necho 'codex-cli 0.50.2'\n"),
            ("aider", "#!/bin/sh\nexit 2\n"),
        ] {
            let path = bin.join(name);
            std::fs::write(&path, body).expect("write script");
            let mut perms = std::fs::metadata(&path).expect("meta").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).expect("chmod");
        }
        let found =
            detect_clis_in_with_timeout(&bin.to_string_lossy(), &[], Duration::from_secs(15));
        assert_eq!(
            found[0],
            AgentCliStatus::Installed {
                path: bin.join("claude").to_string_lossy().into_owned(),
                version: Some("2.1.4".into()),
            }
        );
        assert_eq!(found[1].version(), Some("0.50.2"));
        // Found on PATH but --version failed: installed, unknown version.
        assert!(found[7].installed());
        assert_eq!(found[7].version(), None);
        // Not on PATH at all.
        assert_eq!(found[2], AgentCliStatus::Missing);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
