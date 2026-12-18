//! Default-deny policy evaluation for one tool call.
//!
//! The engine is deliberately pure: it never touches the filesystem, network,
//! credentials, or a provider. The runtime must enforce its decision and must
//! fail closed if it cannot evaluate the call.

use hearth_core::{AgentSpec, PolicyDecision, ToolCall};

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
                Some(host) => {
                    if agent
                        .sandbox
                        .net_allow
                        .iter()
                        .any(|pattern| domain_matches(&host, pattern))
                    {
                        allow("net.allow", "destination is allowlisted")
                    } else {
                        deny("net.deny", "destination is outside the egress allowlist")
                    }
                }
            },
        }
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
    if agent
        .sandbox
        .blocked_paths
        .iter()
        .any(|pattern| path_matches(&relative, pattern))
    {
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
    if let Some(prefix) = pattern.strip_suffix('/') {
        path.starts_with(&format!("{prefix}/"))
    } else {
        path == pattern || path.starts_with(&format!("{pattern}/"))
    }
}

fn host_of(url: &str) -> Option<String> {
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
        host.len() > suffix.len() + 1 && host.ends_with(&format!(".{suffix}"))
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
    use hearth_core::{AgentFramework, AgentId, Capability, SandboxProfile, Usd, WorkspaceId};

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
}
