//! Default-deny policy evaluation for one agent tool call.
//!
//! The engine is pure: it never touches the filesystem, network, credentials or a provider. The runtime enforces its decision and fails closed when evaluation fails.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

use lumen_agent_core::{AgentSpec, PolicyDecision, ToolCall};

#[derive(Clone, Copy, Debug, Default)]
pub struct PolicyEngine;

impl PolicyEngine {
    pub fn evaluate(&self, agent: &AgentSpec, call: &ToolCall) -> PolicyDecision {
        match call {
            ToolCall::SecretRead { .. } => deny(
                "secret.deny",
                "agents never receive credential values; the broker injects scoped tokens",
            ),
            ToolCall::Unknown { .. } => deny("tool.unknown", "unknown tools are denied"),
            ToolCall::Shell { command } => {
                if command.trim().is_empty() {
                    deny("shell.empty", "empty shell command is denied")
                } else {
                    ask(
                        "shell.approval",
                        "shell execution requires per-call approval",
                    )
                }
            }
            ToolCall::ReadFile { path } => match check_path(agent, path, true) {
                PathCheck::Allowed => allow("fs.read.allow", "path is inside read scope"),
                PathCheck::Blocked => deny("fs.blocked", "path is explicitly blocked"),
                PathCheck::Outside => deny("fs.read.deny", "path is outside read scope"),
                PathCheck::Malformed => {
                    deny("fs.path.invalid", "path is malformed or traverses upward")
                }
            },
            ToolCall::WriteFile { path, .. } => match check_path(agent, path, false) {
                PathCheck::Allowed => {
                    ask("fs.write.approval", "file write requires per-call approval")
                }
                PathCheck::Blocked => deny("fs.blocked", "path is explicitly blocked"),
                PathCheck::Outside => deny("fs.write.deny", "path is outside write scope"),
                PathCheck::Malformed => {
                    deny("fs.path.invalid", "path is malformed or traverses upward")
                }
            },
            ToolCall::HttpGet { url } => match host_of(url) {
                None => deny("net.invalid_url", "url is malformed"),
                Some(host) if host_allowed(agent, &host) => {
                    allow("net.allow", "destination is allowlisted")
                }
                Some(_) => deny("net.deny", "destination is outside the egress allowlist"),
            },
        }
    }

    /// Evaluate a diff/patch touching several paths at once. Any blocked, outside or
    /// malformed path denies the whole patch; an empty path list is malformed; an in-scope
    /// patch asks for one per-call approval, matching single-file writes.
    pub fn evaluate_patch(&self, agent: &AgentSpec, paths: &[String]) -> PolicyDecision {
        if paths.is_empty() {
            return deny("fs.path.invalid", "patch touches no paths");
        }
        for path in paths {
            match check_path(agent, path, false) {
                PathCheck::Allowed => {}
                PathCheck::Blocked => return deny("fs.blocked", "path is explicitly blocked"),
                PathCheck::Outside => {
                    return deny("fs.write.deny", "path is outside write scope");
                }
                PathCheck::Malformed => {
                    return deny("fs.path.invalid", "path is malformed or traverses upward");
                }
            }
        }
        ask(
            "fs.write.approval",
            "multi-file patch requires per-call approval",
        )
    }

    /// Broker-side redaction for any accidental credential-shaped value.
    pub fn redact_secret(&self, value: &str) -> String {
        if value.is_empty() {
            return String::new();
        }
        if looks_secret(value) {
            "[REDACTED]".to_owned()
        } else {
            value.to_owned()
        }
    }
}

/// Whether `raw` is a well-formed, unblocked path inside the agent's read or write scope.
///
/// The runtime sandbox calls this too, so policy and enforcement can never disagree.
pub fn path_in_scope(agent: &AgentSpec, raw: &str, read: bool) -> bool {
    check_path(agent, raw, read) == PathCheck::Allowed
}

/// Whether `url` is well-formed and its host is on the agent's egress allowlist.
pub fn url_in_scope(agent: &AgentSpec, url: &str) -> bool {
    host_of(url).is_some_and(|host| host_allowed(agent, &host))
}

fn host_allowed(agent: &AgentSpec, host: &str) -> bool {
    agent
        .sandbox
        .net_allow
        .iter()
        .any(|pattern| domain_matches(host, pattern))
}

fn allow(rule: &'static str, reason: &'static str) -> PolicyDecision {
    PolicyDecision::Allow { rule, reason }
}

fn deny(rule: &'static str, reason: &'static str) -> PolicyDecision {
    PolicyDecision::Deny { rule, reason }
}

fn ask(rule: &'static str, reason: &'static str) -> PolicyDecision {
    PolicyDecision::Ask { rule, reason }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathCheck {
    Allowed,
    Blocked,
    Outside,
    Malformed,
}

fn check_path(agent: &AgentSpec, raw: &str, read: bool) -> PathCheck {
    let Some(relative) = relative_path(&agent.sandbox.workspace_root, raw) else {
        return PathCheck::Malformed;
    };
    // Case-folded as well: `.ENV` is the same file on a case-insensitive filesystem.
    let lowered = relative.to_ascii_lowercase();
    if agent.sandbox.blocked_paths.iter().any(|pattern| {
        path_matches(&relative, pattern) || path_matches(&lowered, &pattern.to_ascii_lowercase())
    }) {
        return PathCheck::Blocked;
    }
    let scope = if read {
        &agent.sandbox.fs_read
    } else {
        &agent.sandbox.fs_write
    };
    if scope.iter().any(|pattern| path_matches(&relative, pattern)) {
        PathCheck::Allowed
    } else {
        PathCheck::Outside
    }
}

fn relative_path(root: &str, raw: &str) -> Option<String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return None;
    }
    let root = root.trim_matches('/');
    let path = raw.strip_prefix("./").unwrap_or(raw);
    if path.starts_with('/') {
        return None;
    }
    let relative = if root.is_empty() {
        path
    } else if path == root {
        return None;
    } else if let Some(rest) = path
        .strip_prefix(root)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        rest
    } else {
        path
    };
    let mut parts = Vec::new();
    for component in relative.split('/') {
        match component {
            "" | "." => {}
            ".." => return None,
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn path_matches(path: &str, pattern: &str) -> bool {
    let pattern = pattern.trim().trim_matches('/');
    if pattern.is_empty() || pattern == "." {
        return true;
    }
    // `pattern` has no trailing '/' here: it is either the path itself or a directory prefix.
    path.strip_prefix(pattern)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn host_of(url: &str) -> Option<String> {
    // A backslash is a path separator to WHATWG-style clients but not to this parser, so
    // `http://evil.test\@allowed.test/` would be judged by a different host than it connects to.
    if url
        .chars()
        .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    if host_port.is_empty() {
        return None;
    }
    let host = if let Some(stripped) = host_port.strip_prefix('[') {
        stripped.split_once(']')?.0
    } else {
        host_port.split(':').next()?
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

fn domain_matches(host: &str, pattern: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    if let Some(suffix) = pattern.strip_prefix("*.") {
        // At least one label must precede `.suffix`: `*.a.test` does not match `a.test`.
        host.strip_suffix(suffix)
            .and_then(|label| label.strip_suffix('.'))
            .is_some_and(|label| !label.is_empty())
    } else {
        host == pattern
    }
}

fn looks_secret(value: &str) -> bool {
    let v = value.trim();
    v.len() >= 12
        && (v.starts_with("sk-")
            || v.starts_with("ghp_")
            || v.starts_with("github_pat_")
            || v.starts_with("AKIA")
            || v.starts_with("xoxb-")
            || v.starts_with("Bearer "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_agent_core::{AgentFramework, AgentId, Capability, SandboxProfile, Usd, WorkspaceId};

    fn agent() -> AgentSpec {
        AgentSpec {
            id: AgentId(1),
            workspace_id: WorkspaceId(1),
            name: "copywriter".into(),
            framework: AgentFramework::ClaudeCode,
            capabilities: vec![Capability::from("ad-copy")],
            sandbox: SandboxProfile {
                workspace_root: "workspaces/ads/copywriter".into(),
                fs_read: vec!["README.md".into(), "src/".into()],
                fs_write: vec!["notes/".into(), "out/".into()],
                blocked_paths: vec![".env".into(), "secrets/".into()],
                net_allow: vec!["docs.internal".into(), "*.ads.internal".into()],
                timeout_ms: 30_000,
                max_cost_usd: Usd(500_000),
            },
        }
    }

    fn decision(call: ToolCall) -> PolicyDecision {
        PolicyEngine.evaluate(&agent(), &call)
    }

    #[test]
    fn secret_and_unknown_are_always_denied() {
        assert!(matches!(
            decision(ToolCall::SecretRead {
                name: "OPENAI_API_KEY".into()
            }),
            PolicyDecision::Deny {
                rule: "secret.deny",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::Unknown {
                name: "mystery".into()
            }),
            PolicyDecision::Deny {
                rule: "tool.unknown",
                ..
            }
        ));
    }

    #[test]
    fn path_scope_blocks_traversal_and_secrets() {
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: "README.md".into()
            }),
            PolicyDecision::Allow { .. }
        ));
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: "src/lib.rs".into()
            }),
            PolicyDecision::Allow { .. }
        ));
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: ".env".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.blocked",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: "../etc/passwd".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.path.invalid",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: "/etc/passwd".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.path.invalid",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: "notes/private.txt".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.read.deny",
                ..
            }
        ));
    }

    #[test]
    fn patches_require_every_path_inside_write_scope() {
        let engine = PolicyEngine;
        let agent = agent();
        assert!(matches!(
            engine.evaluate_patch(&agent, &["notes/a.txt".into(), "out/b.txt".into()]),
            PolicyDecision::Ask {
                rule: "fs.write.approval",
                ..
            }
        ));
        assert!(matches!(
            engine.evaluate_patch(&agent, &["notes/a.txt".into(), "secrets/b.txt".into()]),
            PolicyDecision::Deny {
                rule: "fs.blocked",
                ..
            }
        ));
        assert!(matches!(
            engine.evaluate_patch(&agent, &["notes/a.txt".into(), "src/lib.rs".into()]),
            PolicyDecision::Deny {
                rule: "fs.write.deny",
                ..
            }
        ));
        assert!(matches!(
            engine.evaluate_patch(&agent, &["notes/../secrets/key".into()]),
            PolicyDecision::Deny {
                rule: "fs.path.invalid",
                ..
            }
        ));
        assert!(matches!(
            engine.evaluate_patch(&agent, &[]),
            PolicyDecision::Deny {
                rule: "fs.path.invalid",
                ..
            }
        ));
    }

    #[test]
    fn writes_require_approval_only_inside_scope() {
        assert!(matches!(
            decision(ToolCall::WriteFile {
                path: "notes/result.txt".into(),
                content: "ok".into()
            }),
            PolicyDecision::Ask {
                rule: "fs.write.approval",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::WriteFile {
                path: "secrets/token.txt".into(),
                content: "ok".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.blocked",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::WriteFile {
                path: "src/main.rs".into(),
                content: "ok".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.write.deny",
                ..
            }
        ));
    }

    #[test]
    fn egress_is_allowlisted_and_secret_values_are_redacted() {
        assert!(matches!(
            decision(ToolCall::HttpGet {
                url: "https://docs.internal/runbook".into()
            }),
            PolicyDecision::Allow {
                rule: "net.allow",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::HttpGet {
                url: "https://api.ads.internal/metrics".into()
            }),
            PolicyDecision::Allow {
                rule: "net.allow",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::HttpGet {
                url: "https://evil.example/collect".into()
            }),
            PolicyDecision::Deny {
                rule: "net.deny",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::HttpGet {
                url: "not a url".into()
            }),
            PolicyDecision::Deny {
                rule: "net.invalid_url",
                ..
            }
        ));
        assert_eq!(
            PolicyEngine.redact_secret("sk-abcdefghijklmnop"),
            "[REDACTED]"
        );
        assert_eq!(PolicyEngine.redact_secret("hello"), "hello");
    }

    #[test]
    fn shell_requires_approval_and_empty_shell_is_denied() {
        assert!(matches!(
            decision(ToolCall::Shell {
                command: "ls".into()
            }),
            PolicyDecision::Ask {
                rule: "shell.approval",
                ..
            }
        ));
        assert!(matches!(
            decision(ToolCall::Shell {
                command: "   ".into()
            }),
            PolicyDecision::Deny {
                rule: "shell.empty",
                ..
            }
        ));
    }

    #[test]
    fn url_parser_disagreement_tricks_are_denied() {
        for url in [
            "http://evil.test\\@docs.internal/x",
            "https://docs.internal\\.evil.test/",
            "https://docs.internal/\tpath",
            "https://docs.internal /x",
            "https://docs.internal\n.evil.test/",
        ] {
            assert!(
                matches!(
                    decision(ToolCall::HttpGet { url: url.into() }),
                    PolicyDecision::Deny {
                        rule: "net.invalid_url",
                        ..
                    }
                ),
                "{url:?}"
            );
        }
        assert!(matches!(
            decision(ToolCall::HttpGet {
                url: "https://docs.internal/page?x=1".into()
            }),
            PolicyDecision::Allow { .. }
        ));
    }

    #[test]
    fn blocked_paths_ignore_case() {
        for path in [".ENV", "Secrets/key.pem", "src/../.env"] {
            let decided = decision(ToolCall::ReadFile { path: path.into() });
            assert!(
                matches!(decided, PolicyDecision::Deny { .. }),
                "{path}: {decided:?}"
            );
        }
        assert!(matches!(
            decision(ToolCall::ReadFile {
                path: ".ENV".into()
            }),
            PolicyDecision::Deny {
                rule: "fs.blocked",
                ..
            }
        ));
    }

    #[test]
    fn pattern_matching_respects_segment_and_label_boundaries() {
        assert!(path_matches("src", "src/"));
        assert!(path_matches("src/lib.rs", "src"));
        assert!(path_matches("src/lib.rs", "/src/"));
        assert!(path_matches("anything", "."));
        assert!(!path_matches("srcx/lib.rs", "src"));
        assert!(!path_matches("srcx", "src/"));
        assert!(domain_matches("api.ads.test", "*.ads.test"));
        assert!(domain_matches("a.b.ads.test", " *.ADS.test "));
        assert!(!domain_matches("ads.test", "*.ads.test"));
        assert!(!domain_matches(".ads.test", "*.ads.test"));
        assert!(!domain_matches("evilads.test", "*.ads.test"));
        assert!(domain_matches("docs.internal", "Docs.Internal"));
    }
}
