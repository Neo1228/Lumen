//! Classifying a failed agent start: what ran, what came back, and what to offer the user.
//!
//! The input is the spawn error (when the process never started), the exit code or signal, and
//! the tail of the terminal output. The output is a kind plus the follow-up actions the card
//! shows (install, sign in, trust the folder, retry). Text matching is case-insensitive and
//! ignores terminal escape sequences.

use crate::spec::{AgentSpec, Platform};

/// How much of the output tail is examined.
const SCAN_BYTES: usize = 8 * 1024;

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The program is not installed or not on PATH.
    CommandNotFound,
    /// The file exists but cannot be run.
    PermissionDenied,
    /// The agent's runtime (Node.js, Python) is missing or too old.
    MissingRuntime,
    /// The agent stopped at its "trust this folder?" prompt.
    TrustPrompt,
    /// Not signed in, expired token or invalid key.
    Auth,
    /// A rate or usage limit.
    UsageLimit,
    /// The network or the provider could not be reached.
    Network,
    /// A signal, a panic or an uncaught exception.
    Crash,
    /// A non-zero exit that matches nothing above.
    Exited,
}

impl FailureKind {
    /// Stable id for catalog keys and logs.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::CommandNotFound => "command_not_found",
            Self::PermissionDenied => "permission_denied",
            Self::MissingRuntime => "missing_runtime",
            Self::TrustPrompt => "trust_prompt",
            Self::Auth => "auth",
            Self::UsageLimit => "usage_limit",
            Self::Network => "network",
            Self::Crash => "crash",
            Self::Exited => "exited",
        }
    }
}

/// What the card offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureAction {
    /// Run this install command in a terminal tab (the user sees and confirms it).
    Install(&'static str),
    /// Open the agent's project page.
    OpenHomepage(&'static str),
    /// Run the sign-in command in a terminal tab.
    SignIn(Vec<String>),
    /// Sign in with a slash command inside the TUI.
    SignInSlash(&'static str),
    /// Turn on automatic folder trust in Settings > Agents.
    EnableFolderTrust,
    /// Start the same launch again.
    Retry,
    /// Copy the captured output.
    CopyOutput,
}

/// What was observed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Observation<'a> {
    /// `io::Error` text when the process could not be started.
    pub spawn_error: Option<&'a str>,
    /// `io::ErrorKind::NotFound` / `PermissionDenied` of the spawn, when known.
    pub spawn_not_found: bool,
    pub spawn_permission_denied: bool,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    /// Terminal output; only the last 8 KiB is read.
    pub output: &'a str,
}

/// The classified failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub kind: FailureKind,
    pub actions: Vec<FailureAction>,
}

/// Remove CSI/OSC escape sequences and carriage returns.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => match chars.peek() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' {
                            break;
                        }
                        if c == '\x1b' {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn tail(text: &str) -> &str {
    if text.len() <= SCAN_BYTES {
        return text;
    }
    let mut start = text.len() - SCAN_BYTES;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

fn has_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

const NOT_FOUND: &[&str] = &[
    "command not found",
    "not found in path",
    "is not recognized as an internal or external command",
    "no such file or directory",
    "cannot find the path",
    "enoent",
];
const PERMISSION: &[&str] = &["permission denied", "eacces", "operation not permitted"];
const RUNTIME: &[&str] = &[
    "requires node",
    "node.js v",
    "unsupported node",
    "node: command not found",
    "env: node:",
    "env: python",
    "python: command not found",
    "no module named",
    "requires python",
    "engines.node",
];
const TRUST: &[&str] = &[
    "trust this folder",
    "do you trust the files",
    "trust the contents of this directory",
    "do you trust this workspace",
    "trust this workspace",
    "do you trust this project",
    "workspace trust",
    "is not trusted",
];
const AUTH: &[&str] = &[
    "not logged in",
    "not signed in",
    "not authenticated",
    "please log in",
    "please login",
    "please sign in",
    "please run /login",
    "login required",
    "authentication required",
    "authentication failed",
    "authentication_error",
    "invalid api key",
    "invalid x-api-key",
    "api key not found",
    "missing api key",
    "unauthorized",
    "401",
    "token expired",
    "expired token",
    "credentials",
    "auth login",
    "run `claude login`",
    "no api key",
];
const USAGE: &[&str] = &[
    "usage limit",
    "rate limit",
    "rate_limit",
    "quota exceeded",
    "exceeded your current quota",
    "out of credits",
    "429",
    "too many requests",
    "insufficient_quota",
];
const NETWORK: &[&str] = &[
    "enotfound",
    "econnrefused",
    "econnreset",
    "etimedout",
    "getaddrinfo",
    "network is unreachable",
    "could not resolve host",
    "connection refused",
    "tls handshake",
    "certificate",
    "fetch failed",
];
const CRASH: &[&str] = &[
    "panicked at",
    "segmentation fault",
    "stack overflow",
    "fatal error",
    "traceback (most recent call last)",
    "unhandledpromiserejection",
    "uncaught exception",
    "uncaughtexception",
    "internal error",
    "core dumped",
    "sigsegv",
    "sigabrt",
];

/// Classify what happened to a launch of `spec`.
#[must_use]
pub fn classify(
    spec: Option<&AgentSpec>,
    platform: Platform,
    observation: &Observation<'_>,
) -> Classification {
    let stripped = strip_ansi(tail(observation.output));
    let text = stripped.to_lowercase();
    let spawn = observation.spawn_error.unwrap_or_default().to_lowercase();
    let kind = if observation.spawn_not_found
        || (!spawn.is_empty() && has_any(&spawn, NOT_FOUND))
        || observation.exit_code == Some(127)
        || (observation.exit_code.is_some() && has_any(&text, &NOT_FOUND[..4]))
    {
        FailureKind::CommandNotFound
    } else if observation.spawn_permission_denied
        || (!spawn.is_empty() && has_any(&spawn, PERMISSION))
        || observation.exit_code == Some(126)
    {
        FailureKind::PermissionDenied
    } else if has_any(&text, TRUST) {
        FailureKind::TrustPrompt
    } else if has_any(&text, RUNTIME) {
        FailureKind::MissingRuntime
    } else if has_any(&text, AUTH) {
        FailureKind::Auth
    } else if has_any(&text, USAGE) {
        FailureKind::UsageLimit
    } else if has_any(&text, NETWORK) {
        FailureKind::Network
    } else if observation.signal.is_some() || has_any(&text, CRASH) {
        FailureKind::Crash
    } else {
        FailureKind::Exited
    };
    Classification {
        kind,
        actions: actions_for(kind, spec, platform),
    }
}

fn actions_for(
    kind: FailureKind,
    spec: Option<&AgentSpec>,
    platform: Platform,
) -> Vec<FailureAction> {
    let mut actions = Vec::new();
    match (kind, spec) {
        (FailureKind::CommandNotFound | FailureKind::MissingRuntime, Some(spec)) => {
            if let Some(command) = spec.install_command(platform) {
                actions.push(FailureAction::Install(command));
            }
            if !spec.homepage.is_empty() {
                actions.push(FailureAction::OpenHomepage(spec.homepage));
            }
        }
        (FailureKind::Auth, Some(spec)) => {
            if !spec.login.is_empty() {
                actions.push(FailureAction::SignIn(
                    spec.login.iter().map(|s| (*s).to_owned()).collect(),
                ));
            } else if let Some(slash) = spec.login_slash {
                actions.push(FailureAction::SignInSlash(slash));
            }
        }
        (FailureKind::TrustPrompt, Some(spec)) if spec.trust.is_some() => {
            actions.push(FailureAction::EnableFolderTrust);
        }
        _ => {}
    }
    if kind != FailureKind::CommandNotFound {
        actions.push(FailureAction::Retry);
    }
    actions.push(FailureAction::CopyOutput);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::spec;

    fn run(id: &str, o: Observation<'_>) -> Classification {
        classify(spec(id), Platform::Linux, &o)
    }

    #[test]
    fn spawn_failures_are_not_found_or_permission() {
        let c = run(
            "claude",
            Observation {
                spawn_error: Some("No such file or directory (os error 2)"),
                spawn_not_found: true,
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::CommandNotFound);
        assert!(matches!(c.actions[0], FailureAction::Install(cmd) if cmd.contains("claude.ai")));
        assert!(!c.actions.contains(&FailureAction::Retry));
        let c = run(
            "claude",
            Observation {
                spawn_error: Some("Permission denied (os error 13)"),
                spawn_permission_denied: true,
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::PermissionDenied);
    }

    #[test]
    fn shell_style_not_found_exits_are_recognised() {
        for (code, output) in [
            (Some(127), ""),
            (Some(1), "zsh: command not found: claude"),
            (
                Some(1),
                "'claude' is not recognized as an internal or external command",
            ),
        ] {
            let c = run(
                "claude",
                Observation {
                    exit_code: code,
                    output,
                    ..Observation::default()
                },
            );
            assert_eq!(c.kind, FailureKind::CommandNotFound, "{output}");
        }
    }

    #[test]
    fn auth_failures_offer_the_sign_in_command() {
        let c = run(
            "codex",
            Observation {
                exit_code: Some(1),
                output: "\x1b[31mError:\x1b[0m Not logged in. Run `codex login`.",
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::Auth);
        assert_eq!(
            c.actions[0],
            FailureAction::SignIn(vec!["codex".into(), "login".into()])
        );
        let c = run(
            "gemini",
            Observation {
                exit_code: Some(1),
                output: "Invalid API key",
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::Auth);
        // gemini signs in through its TUI command.
        assert!(matches!(
            c.actions[0],
            FailureAction::SignIn(_) | FailureAction::SignInSlash(_)
        ));
    }

    #[test]
    fn trust_prompts_point_at_folder_trust() {
        let c = run(
            "claude",
            Observation {
                exit_code: Some(1),
                output: "Do you trust the files in this folder?\n❯ 1. Yes",
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::TrustPrompt);
        assert!(c.actions.contains(&FailureAction::EnableFolderTrust));
        // An agent without a trust writer does not offer it.
        let c = run(
            "aider",
            Observation {
                exit_code: Some(1),
                output: "do you trust this workspace?",
                ..Observation::default()
            },
        );
        assert!(!c.actions.contains(&FailureAction::EnableFolderTrust));
    }

    #[test]
    fn runtime_limits_network_and_crashes() {
        let kind = |output: &'static str, signal: Option<i32>| {
            run(
                "opencode",
                Observation {
                    exit_code: signal.is_none().then_some(1),
                    signal,
                    output,
                    ..Observation::default()
                },
            )
            .kind
        };
        assert_eq!(
            kind("error: requires Node.js >= 20", None),
            FailureKind::MissingRuntime
        );
        assert_eq!(kind("429 Too Many Requests", None), FailureKind::UsageLimit);
        assert_eq!(
            kind("getaddrinfo ENOTFOUND api.x", None),
            FailureKind::Network
        );
        assert_eq!(
            kind("thread 'main' panicked at src/x.rs:1", None),
            FailureKind::Crash
        );
        assert_eq!(kind("", Some(11)), FailureKind::Crash);
        assert_eq!(kind("bye", None), FailureKind::Exited);
    }

    #[test]
    fn only_the_output_tail_is_read() {
        let mut output = "command not found\n".to_owned();
        output.push_str(&"x".repeat(SCAN_BYTES + 100));
        let c = run(
            "claude",
            Observation {
                exit_code: Some(1),
                output: &output,
                ..Observation::default()
            },
        );
        assert_eq!(c.kind, FailureKind::Exited);
    }

    #[test]
    fn ansi_is_stripped() {
        assert_eq!(strip_ansi("\x1b[1;31mred\x1b[0m\r\n"), "red\n");
        assert_eq!(strip_ansi("a\x1b]0;title\x07b"), "ab");
    }
}
