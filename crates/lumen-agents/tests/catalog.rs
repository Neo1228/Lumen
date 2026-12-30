//! Invariants of the 47-entry catalog.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use lumen_agents::{AGENTS, AgentSpec, InstallCommand, Platform};

const ICONS: &[&str] = &[
    "burst", "atom", "spark", "prompt", "hex", "orbit", "diamond", "bolt", "wave", "cube", "ring",
    "cross",
];

#[test]
fn forty_seven_launch_modes_with_unique_ids() {
    assert_eq!(AGENTS.len(), 47);
    let ids: BTreeSet<&str> = AGENTS.iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 47);
    for agent in &AGENTS {
        assert!(
            agent
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{}",
            agent.id
        );
    }
}

#[test]
fn every_entry_is_complete() {
    for agent in &AGENTS {
        let id = agent.id;
        assert!(!agent.label.is_empty(), "{id} label");
        assert!(agent.detect.iter().all(|d| !d.is_empty()), "{id} detect");
        assert!(!agent.launch[0].is_empty(), "{id} launch");
        assert!(!agent.expected_process.is_empty(), "{id} process");
        assert!(agent.homepage.starts_with("https://"), "{id} homepage");
        assert!(ICONS.contains(&agent.icon), "{id} icon {}", agent.icon);
        for flag in agent.yolo_args.iter().chain(agent.auto_args) {
            assert!(!flag.is_empty(), "{id} preset");
        }
        for (key, _) in agent.env.iter().chain(agent.yolo_env).chain(agent.auto_env) {
            assert!(
                key.bytes()
                    .all(|b| b.is_ascii_uppercase() || b == b'_' || b.is_ascii_digit()),
                "{id} env {key}"
            );
        }
        if agent.install.iter().any(|i| i.platform.is_none()) {
            assert!(agent.install_command(Platform::Linux).is_some());
        }
        for install in agent.install {
            assert!(!install.command.is_empty(), "{id} install");
        }
        if let Some(resume) = agent.resume {
            assert!(!resume.args.is_empty(), "{id} resume");
        }
    }
}

#[test]
fn detect_commands_are_unique_per_agent() {
    // Claude Agent Teams runs the same binary as Claude; no other command is shared.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for agent in &AGENTS {
        for command in agent.detect {
            if agent.id == "claude-agent-teams" {
                assert_eq!(*command, "claude");
                continue;
            }
            assert!(seen.insert(command), "{command} listed twice");
        }
    }
}

#[test]
fn windows_install_commands_run_in_powershell() {
    for agent in &AGENTS {
        let Some(command) = agent.install_command(Platform::Windows) else {
            continue;
        };
        for posix in ["curl ", "| bash", "| sh", "sudo ", "brew "] {
            assert!(
                !command.contains(posix),
                "{} offers a POSIX command on Windows: {command}",
                agent.id
            );
        }
    }
}

#[test]
fn a_piped_installer_without_a_windows_entry_is_not_offered_there() {
    let piped = AgentSpec {
        install: &[InstallCommand {
            platform: None,
            command: "curl -fsSL https://host.invalid/install.sh | bash",
        }],
        ..AGENTS[0]
    };
    assert_eq!(piped.install_command(Platform::Windows), None);
    assert!(piped.install_command(Platform::Macos).is_some());
    let gemini = AGENTS.iter().find(|a| a.id == "gemini").expect("gemini");
    assert_eq!(
        gemini.install_command(Platform::Windows),
        gemini.install_command(Platform::Linux),
        "a package manager line works in both shells"
    );
}

/// The values from when callers matched the ids themselves: a changed row has to change here.
#[test]
fn every_row_sets_what_callers_used_to_decide_by_id() {
    for spec in &AGENTS {
        let claude = matches!(spec.id, "claude" | "claude-agent-teams");
        assert_eq!(spec.refuses_root_bypass, claude, "{}", spec.id);
        let policy = match spec.id {
            "claude" | "claude-agent-teams" => Some("claude-cli"),
            "codex" => Some("codex-cli"),
            _ => None,
        };
        assert_eq!(spec.policy_cli.map(|cli| cli.id), policy, "{}", spec.id);
        let home_env = match spec.id {
            "claude" => Some("CLAUDE_CONFIG_DIR"),
            "codex" => Some("CODEX_HOME"),
            _ => None,
        };
        assert_eq!(spec.home_env, home_env, "{}", spec.id);
        let skills = match spec.id {
            "claude" => Some(".claude"),
            "codex" | "opencode" => Some(".agents"),
            _ => None,
        };
        assert_eq!(spec.skills_dir, skills, "{}", spec.id);
        assert_eq!(
            spec.fork.is_some(),
            matches!(spec.id, "claude" | "codex"),
            "{}",
            spec.id
        );
        // The accounts, transcripts and policy rows of a CLI go together.
        assert!(
            spec.home_env.is_none() || spec.policy_cli.is_some(),
            "{}",
            spec.id
        );
    }
}
