//! The environment a terminal would give Lumen.
//!
//! An app started from the Dock, Finder or a desktop launcher gets the system's stub `PATH` and
//! none of the variables the user's shell exports, so agent CLIs, `gh`, `node` and provider keys
//! look missing. The login shell is asked once, and the answer is merged with what the process
//! already has. Values are never logged.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use super::{CaptureLimits, WaitOutcome, capture, spawn_group};

/// Variables imported from the login shell when the process does not have them: what provider
/// discovery, agent CLIs and the forge tools read.
pub const IMPORTED_VARS: &[&str] = &[
    "ALL_PROXY",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_API_KEYS",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GEMINI_API_KEY",
    "GEMINI_API_KEYS",
    "GH_CONFIG_DIR",
    "GH_HOST",
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GITLAB_HOST",
    "GITLAB_TOKEN",
    "GOOGLE_API_KEY",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
    "OLLAMA_HOST",
    "OPENAI_API_KEY",
    "OPENAI_API_KEYS",
    "OPENAI_BASE_URL",
    "OPENGATEWAY_API_KEY",
    "OPENGATEWAY_API_KEYS",
    "OPENROUTER_API_KEY",
    "SSH_AUTH_SOCK",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "XDG_CONFIG_HOME",
    "all_proxy",
    "https_proxy",
    "http_proxy",
    "no_proxy",
];

/// How long one login-shell question may take.
pub(super) const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
/// Environment dump kept from the shell.
const SHELL_BYTES: usize = 256 * 1024;
/// Delimits the dump from whatever the shell's startup files print.
const MARK: &str = "__lumen_environment__";

/// Folders command-line tools commonly install into when `PATH` misses them.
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

/// One `PATH` from the login shell's, the process's and the extra folders, in that order and
/// without repeats. The shell's comes first so a tool resolves as it does in a terminal.
#[must_use]
pub fn merge_path(shell: Option<&OsStr>, process: Option<&OsStr>, extra: &[PathBuf]) -> OsString {
    let mut seen = HashSet::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in shell
        .into_iter()
        .chain(process)
        .flat_map(std::env::split_paths)
        .chain(extra.iter().cloned())
    {
        if !dir.as_os_str().is_empty() && seen.insert(dir.clone()) {
            dirs.push(dir);
        }
    }
    // A folder whose name holds the separator cannot be written into `PATH`.
    let separator = if cfg!(windows) { ';' } else { ':' };
    dirs.retain(|dir| !dir.to_string_lossy().contains(separator));
    std::env::join_paths(dirs).unwrap_or_default()
}

/// The `NAME=value` entries between the first and last marker of a `env -0` dump.
#[must_use]
pub fn parse_env_dump(output: &[u8]) -> BTreeMap<String, String> {
    let text = String::from_utf8_lossy(output);
    let Some((_, rest)) = text.split_once(MARK) else {
        return BTreeMap::new();
    };
    let Some((dump, _)) = rest.rsplit_once(MARK) else {
        return BTreeMap::new();
    };
    dump.split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// Ask `shell` for its environment: as an interactive login shell (so `.zshrc` / `.bashrc`
/// count), then as a plain login shell when that fails or hangs.
#[must_use]
pub fn probe_shell_env(shell: &Path, timeout: Duration) -> Option<BTreeMap<String, String>> {
    // A fixed script: nothing from the caller reaches the shell.
    let script = format!("printf %s {MARK}; /usr/bin/env -0; printf %s {MARK}");
    ["-ilc", "-lc"].into_iter().find_map(|flags| {
        // Not `login_env::command`: the overlay waits for this very answer.
        #[expect(
            clippy::disallowed_methods,
            reason = "the login-shell probe feeds the overlay"
        )]
        let mut command = Command::new(shell);
        command
            .arg(flags)
            .arg(&script)
            // Startup files can tell this apart from a terminal and skip slow extras.
            .env("LUMEN_RESOLVING_ENVIRONMENT", "1")
            .env("DISABLE_AUTO_UPDATE", "true")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = spawn_group(&mut command).ok()?;
        let captured = capture(
            &mut child,
            CaptureLimits {
                timeout,
                max_bytes: SHELL_BYTES,
                grace: Duration::from_millis(150),
                timeout_grace: Duration::from_millis(150),
            },
        );
        if matches!(captured.outcome, WaitOutcome::TimedOut) {
            return None;
        }
        let vars = parse_env_dump(&captured.stdout);
        (!vars.is_empty()).then_some(vars)
    })
}

/// The user's login-shell environment, asked once. `None` on Windows (desktop apps already get
/// the user's environment there), without `$SHELL`, or when the shell does not answer.
#[must_use]
pub fn shell_environment() -> Option<&'static BTreeMap<String, String>> {
    static CACHE: LazyLock<Option<BTreeMap<String, String>>> = LazyLock::new(|| {
        // A test build never runs the user's startup files.
        if cfg!(windows) || cfg!(any(test, feature = "test-support")) {
            return None;
        }
        let shell = super::login_env::var_os("SHELL").filter(|shell| !shell.is_empty())?;
        probe_shell_env(Path::new(&shell), SHELL_TIMEOUT)
    });
    CACHE.as_ref()
}

/// What to set on top of the process environment so it matches a terminal: the merged `PATH`
/// and every [`IMPORTED_VARS`] entry the process lacks.
#[must_use]
pub fn launch_environment(
    shell: Option<&BTreeMap<String, String>>,
    process: impl Fn(&str) -> Option<OsString>,
    extra: &[PathBuf],
) -> Vec<(String, OsString)> {
    let shell_path = shell.and_then(|vars| vars.get("PATH")).map(OsStr::new);
    let current = process("PATH");
    let merged = merge_path(shell_path, current.as_deref(), extra);
    let mut out = Vec::new();
    if !merged.is_empty() && current.as_ref() != Some(&merged) {
        out.push(("PATH".to_owned(), merged));
    }
    if let Some(shell) = shell {
        for name in IMPORTED_VARS {
            if process(name).is_none_or(|value| value.is_empty())
                && let Some(value) = shell.get(*name).filter(|value| !value.is_empty())
            {
                out.push(((*name).to_owned(), OsString::from(value)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_of(dirs: &[&str]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn merged_path_keeps_the_shell_order_and_adds_what_the_process_has() {
        let shell = path_of(&["/brew/bin", "/usr/bin"]);
        let process = path_of(&["/usr/bin", "/bin"]);
        let extra = [PathBuf::from("/home/u/.local/bin"), PathBuf::from("/bin")];
        let merged = merge_path(Some(&shell), Some(&process), &extra);
        assert_eq!(
            merged,
            path_of(&["/brew/bin", "/usr/bin", "/bin", "/home/u/.local/bin"])
        );
    }

    #[test]
    fn merged_path_survives_a_missing_shell_answer() {
        let process = path_of(&["/usr/bin"]);
        assert_eq!(
            merge_path(None, Some(&process), &[]),
            path_of(&["/usr/bin"])
        );
        assert_eq!(merge_path(None, None, &[]), OsString::new());
    }

    #[test]
    fn env_dump_ignores_startup_banners() {
        let dump = format!("welcome!\n{MARK}PATH=/a:/b\0MULTI=one\ntwo\0{MARK}bye");
        let vars = parse_env_dump(dump.as_bytes());
        assert_eq!(vars.get("PATH").map(String::as_str), Some("/a:/b"));
        assert_eq!(vars.get("MULTI").map(String::as_str), Some("one\ntwo"));
        assert!(parse_env_dump(b"no markers").is_empty());
    }

    #[test]
    fn launch_environment_imports_only_missing_known_variables() {
        let shell: BTreeMap<String, String> = [
            ("PATH", "/brew/bin"),
            ("OPENGATEWAY_API_KEY", "from-shell"),
            ("ANTHROPIC_API_KEY", "from-shell"),
            ("UNRELATED", "x"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let process = |name: &str| match name {
            "PATH" => Some(path_of(&["/usr/bin"])),
            "ANTHROPIC_API_KEY" => Some(OsString::from("already-set")),
            _ => None,
        };
        let changes = launch_environment(Some(&shell), process, &[]);
        let names: Vec<&str> = changes.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["PATH", "OPENGATEWAY_API_KEY"]);
        assert_eq!(changes[0].1, path_of(&["/brew/bin", "/usr/bin"]));
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_that_fails_interactively_is_asked_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lumen-shell-env-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shell = dir.join("shell");
        std::fs::write(
            &shell,
            "#!/bin/sh\n[ \"$1\" = -ilc ] && exit 1\nPATH=/from/login/shell\nexport PATH\nexec /bin/sh -c \"$2\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        let vars = probe_shell_env(&shell, Duration::from_secs(20)).unwrap();
        assert_eq!(
            vars.get("PATH").map(String::as_str),
            Some("/from/login/shell")
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
