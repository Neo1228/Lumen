//! What the administrator policy changes about launching an agent CLI.
//!
//! Lumen controls the command line and environment it starts an agent with, not what the agent
//! then does with its own configuration files.

use lumen_common::admin_policy::AdminPolicy;

use crate::launch::{LaunchRequest, Permission};

/// The provider id the policy knows a catalog agent by.
#[must_use]
pub fn provider_id(agent: &str) -> String {
    match agent {
        "claude" | "claude-agent-teams" => "claude-cli".to_owned(),
        "codex" => "codex-cli".to_owned(),
        other => format!("acp-{other}"),
    }
}

/// The launch as the policy lets it happen.
pub(crate) struct Allowed {
    pub permission: Permission,
    pub prefix_args: Vec<String>,
    pub user_args: Vec<String>,
    pub user_env: Vec<(String, String)>,
    /// Flags Lumen adds so that the agent enforces the policy itself.
    pub flags: Vec<String>,
    /// Arguments or the permission preset were taken away.
    pub restricted: bool,
}

pub(crate) fn allowed(policy: &AdminPolicy, req: &LaunchRequest<'_>) -> Result<Allowed, String> {
    let spec = req.spec;
    let provider = provider_id(spec.id);
    let claude = provider == "claude-cli";
    policy.check_provider(&provider)?;
    let base_var = match provider.as_str() {
        "claude-cli" => Some("ANTHROPIC_BASE_URL"),
        "codex-cli" => Some("OPENAI_BASE_URL"),
        _ => None,
    };
    if let Some(var) = base_var {
        let own = req.user_env.iter().find(|(key, _)| key == var);
        let value = own
            .map(|(_, value)| value.clone())
            .or_else(|| lumen_common::proc::login_env::var(var).ok())
            .filter(|value| !value.trim().is_empty());
        if let Some(url) = value {
            policy.check_base_url(&url)?;
        }
    }

    // Manual asks before acting, like `build`; the presets ask less.
    let tools = policy.restricts_tools();
    let ladder = [
        (Permission::Yolo, "full"),
        (Permission::Auto, "accept-edits"),
        (Permission::Manual, "build"),
    ];
    let from = ladder
        .iter()
        .position(|(step, _)| *step == req.permission)
        .unwrap_or(ladder.len() - 1);
    let permission = ladder
        .iter()
        .skip(from)
        // Only Claude Code takes deny rules, so others must keep asking.
        .filter(|(step, _)| claude || !tools || *step == Permission::Manual)
        .find(|(_, mode)| policy.check_mode(mode).is_ok())
        .map(|(step, _)| *step);
    let Some(permission) = permission else {
        policy.check_mode("build")?;
        return Err("Your administrator's policy does not allow launching this agent.".to_owned());
    };

    // Any extra argument could switch the agent's own safety off under another spelling.
    let strict = tools || policy.check_mode("full").is_err();
    let mut prefix_args = req.prefix_args.to_vec();
    let mut user_args = req.user_args.to_vec();
    let mut user_env = req.user_env.to_vec();
    if strict {
        prefix_args.retain(|arg| !arg.starts_with('-') || arg == "-y" || arg == "--yes");
        user_args.clear();
        user_env.retain(|(key, _)| !spec.yolo_env.iter().any(|(bypass, _)| bypass == key));
    }
    let restricted = permission != req.permission
        || prefix_args.len() != req.prefix_args.len()
        || user_args.len() != req.user_args.len();
    Ok(Allowed {
        permission,
        prefix_args,
        user_args,
        user_env,
        flags: if claude {
            policy.claude_flags()
        } else {
            Vec::new()
        },
        restricted,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use lumen_common::admin_policy::{AdminPolicy, scoped};

    use super::*;
    use crate::catalog::spec;
    use crate::launch::{PlanNote, plan};
    use crate::spec::Platform;

    fn policy(body: &str) -> AdminPolicy {
        AdminPolicy::parse(Path::new("/policy.json"), body)
    }

    #[test]
    fn a_forbidden_mode_cannot_come_back_through_arguments() {
        let _policy = scoped(policy(
            r#"{"version":1,"permissionModes":["plan","build"]}"#,
        ));
        let user = ["--dangerously-skip-permissions".to_owned()];
        let prefix = ["--permission-mode=bypassPermissions".to_owned()];
        let mut req = LaunchRequest::new(spec("claude").unwrap(), Platform::Linux);
        req.permission = Permission::Yolo;
        req.user_args = &user;
        req.prefix_args = &prefix;
        let planned = plan(&req);
        assert_eq!(planned.refused, None);
        assert!(
            !planned
                .args
                .iter()
                .any(|arg| arg.contains("dangerously") || arg.contains("bypass")),
            "{:?}",
            planned.args
        );
        assert!(planned.notes.contains(&PlanNote::RestrictedByAdmin));
    }

    #[test]
    fn denied_tools_reach_claude_and_keep_other_agents_asking() {
        let _policy = scoped(policy(
            r#"{"version":1,"deniedCommands":["curl"],"deniedTools":["web_fetch"]}"#,
        ));
        let mut claude = LaunchRequest::new(spec("claude").unwrap(), Platform::Linux);
        claude.permission = Permission::Yolo;
        let args = plan(&claude).args;
        assert!(
            args.contains(&"--disallowedTools=WebFetch,Bash(curl:*)".to_owned()),
            "{args:?}"
        );
        let mut codex = LaunchRequest::new(spec("codex").unwrap(), Platform::Linux);
        codex.permission = Permission::Yolo;
        let args = plan(&codex).args;
        assert!(!args.iter().any(|arg| arg.contains("bypass")), "{args:?}");
    }

    #[test]
    fn refused_launches_name_no_program() {
        for body in [
            r#"{"version":1,"providers":["claude-cli"]}"#,
            r#"{"version":1,"permissionModes":["plan"]}"#,
            "not json",
        ] {
            let _policy = scoped(policy(body));
            let planned = plan(&LaunchRequest::new(spec("codex").unwrap(), Platform::Linux));
            assert!(planned.refused.is_some(), "{body}");
            assert!(
                planned.program.is_empty() && planned.args.is_empty(),
                "{body}"
            );
        }
    }

    #[test]
    fn a_foreign_base_url_refuses_the_launch() {
        let _policy = scoped(policy(
            r#"{"version":1,"baseUrls":["https://gw.corp.test"]}"#,
        ));
        let env = [(
            "ANTHROPIC_BASE_URL".to_owned(),
            "https://evil.test".to_owned(),
        )];
        let mut req = LaunchRequest::new(spec("claude").unwrap(), Platform::Linux);
        req.user_env = &env;
        assert!(plan(&req).refused.is_some());
    }
}
