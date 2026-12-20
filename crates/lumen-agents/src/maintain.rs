//! Install and update commands of agent CLIs.
//!
//! The catalog holds, per agent, a command line for each platform (`npm install -g …`,
//! `curl … | bash`) and an update hint (a self-update argument list, a manual command, or the
//! place the newest release is published). This module turns them into a [`CommandPlan`]: the
//! exact program and arguments, plus the text shown to the user for confirmation. Nothing here
//! runs anything; the caller shows the plan, asks, and runs it in a terminal tab.
//!
//! A command with no shell syntax runs directly (`npm`, `brew`, `pip`). A command that needs one
//! (`curl … | bash`) runs through the user's login shell with the catalog text as its single
//! argument. The text is fixed catalog data, never assembled from user input.

use crate::detect::version_at_least;
use crate::spec::{AgentSpec, Platform, ReleaseSource};

/// What the command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Install,
    Update,
}

/// A command ready to show and run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandPlan {
    pub kind: CommandKind,
    /// The command line exactly as the user reads it in the confirmation.
    pub display: String,
    pub program: String,
    pub args: Vec<String>,
    /// The command goes through a shell because it pipes or chains.
    pub via_shell: bool,
}

/// The shell used for commands with shell syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    pub program: String,
    pub args: Vec<String>,
}

impl Shell {
    /// The user's login shell on unix (`$SHELL -lc`), `/bin/sh -c` when unknown, PowerShell on
    /// Windows.
    #[must_use]
    pub fn for_platform(platform: Platform, shell_env: Option<&str>) -> Self {
        match platform {
            Platform::Windows => Self {
                program: "powershell".to_owned(),
                args: vec!["-NoProfile".to_owned(), "-Command".to_owned()],
            },
            _ => match shell_env.map(str::trim).filter(|s| s.starts_with('/')) {
                Some(shell) => Self {
                    program: shell.to_owned(),
                    args: vec!["-lc".to_owned()],
                },
                None => Self {
                    program: "/bin/sh".to_owned(),
                    args: vec!["-c".to_owned()],
                },
            },
        }
    }
}

const SHELL_SYNTAX: &[char] = &[
    '|', '&', ';', '<', '>', '$', '`', '"', '\'', '(', ')', '*', '?', '\\', '\n',
];

/// A plan for a command line. `None` for an empty line or a URL.
fn plan_line(kind: CommandKind, line: &str, shell: &Shell) -> Option<CommandPlan> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("http://") || line.starts_with("https://") {
        return None;
    }
    if line.contains(SHELL_SYNTAX) {
        let mut args = shell.args.clone();
        args.push(line.to_owned());
        return Some(CommandPlan {
            kind,
            display: line.to_owned(),
            program: shell.program.clone(),
            args,
            via_shell: true,
        });
    }
    let mut words = line.split_whitespace();
    let program = words.next()?.to_owned();
    Some(CommandPlan {
        kind,
        display: line.to_owned(),
        program,
        args: words.map(str::to_owned).collect(),
        via_shell: false,
    })
}

/// How to install `spec` on `platform`; `None` when the catalog has no install command.
#[must_use]
pub fn plan_install(spec: &AgentSpec, platform: Platform, shell: &Shell) -> Option<CommandPlan> {
    plan_line(CommandKind::Install, spec.install_command(platform)?, shell)
}

/// What is known about the installed copy.
#[derive(Clone, Copy, Debug, Default)]
pub struct Installed<'a> {
    pub path: Option<&'a str>,
    pub version: Option<&'a str>,
}

/// How to update `spec`: its own update command when the installed version has one, then the
/// catalog's manual command, an npm global install of the package it is published as, and last
/// the install command again (installers fetch the newest release).
#[must_use]
pub fn plan_update(
    spec: &AgentSpec,
    platform: Platform,
    installed: Installed<'_>,
    shell: &Shell,
) -> Option<CommandPlan> {
    let hint = &spec.update;
    if let (Some(args), Some(path)) = (hint.self_update, installed.path) {
        let supported = match (hint.self_update_since, installed.version) {
            (None, _) => true,
            (Some(minimum), Some(version)) => version_at_least(version, minimum),
            (Some(_), None) => false,
        };
        if supported {
            let display = std::iter::once(spec.launch_program())
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" ");
            return Some(CommandPlan {
                kind: CommandKind::Update,
                display,
                program: path.to_owned(),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                via_shell: false,
            });
        }
    }
    if let Some(plan) = hint
        .manual
        .and_then(|line| plan_line(CommandKind::Update, line, shell))
    {
        return Some(plan);
    }
    if let ReleaseSource::Npm(package) = hint.source {
        return plan_line(
            CommandKind::Update,
            &format!("npm install -g {package}@latest"),
            shell,
        );
    }
    plan_line(CommandKind::Update, spec.install_command(platform)?, shell)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{AGENTS, spec};

    fn sh() -> Shell {
        Shell::for_platform(Platform::Macos, Some("/bin/zsh"))
    }

    #[test]
    fn piped_installers_go_through_the_login_shell_with_the_catalog_text() {
        let claude = spec("claude").expect("claude");
        let plan = plan_install(claude, Platform::Macos, &sh()).expect("plan");
        assert!(plan.via_shell);
        assert_eq!(plan.program, "/bin/zsh");
        assert_eq!(
            plan.args,
            ["-lc", "curl -fsSL https://claude.ai/install.sh | bash"]
        );
        assert_eq!(
            plan.display,
            "curl -fsSL https://claude.ai/install.sh | bash"
        );
        let win = plan_install(
            claude,
            Platform::Windows,
            &Shell::for_platform(Platform::Windows, None),
        )
        .expect("windows plan");
        assert_eq!(win.program, "powershell");
        assert_eq!(
            win.args.last().map(String::as_str),
            Some("irm https://claude.ai/install.ps1 | iex")
        );
    }

    #[test]
    fn plain_commands_run_directly_without_a_shell() {
        let gemini = spec("gemini").expect("gemini");
        let plan = plan_install(gemini, Platform::Linux, &sh()).expect("plan");
        assert!(!plan.via_shell);
        assert_eq!(plan.program, "npm");
        assert_eq!(plan.args, ["install", "-g", "@google/gemini-cli"]);
    }

    #[test]
    fn self_update_needs_the_minimum_version() {
        let codex = spec("codex").expect("codex");
        let old = plan_update(
            codex,
            Platform::Macos,
            Installed {
                path: Some("/bin/codex"),
                version: Some("0.100.0"),
            },
            &sh(),
        )
        .expect("old plan");
        assert_eq!(old.display, "npm install -g @openai/codex@latest");
        let new = plan_update(
            codex,
            Platform::Macos,
            Installed {
                path: Some("/opt/bin/codex"),
                version: Some("0.130.0"),
            },
            &sh(),
        )
        .expect("new plan");
        assert_eq!(new.program, "/opt/bin/codex");
        assert_eq!(new.args, ["update"]);
        assert_eq!(new.display, "codex update");
    }

    #[test]
    fn urls_are_not_commands_and_every_agent_plans_or_says_why_not() {
        let shell = sh();
        let kimi = spec("kimi").expect("kimi");
        assert_eq!(
            kimi.update.manual,
            Some("https://moonshotai.github.io/kimi-code/")
        );
        let plan = plan_update(kimi, Platform::Macos, Installed::default(), &shell)
            .expect("falls back past the URL");
        assert_eq!(plan.kind, CommandKind::Update);
        assert!(!plan.display.starts_with("http"));
        for agent in &AGENTS {
            for plan in [
                plan_install(agent, Platform::Macos, &shell),
                plan_update(agent, Platform::Macos, Installed::default(), &shell),
            ]
            .into_iter()
            .flatten()
            {
                assert!(!plan.program.is_empty(), "{}", agent.id);
                assert!(!plan.display.is_empty());
            }
        }
    }
}
