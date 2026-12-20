//! Invariants of the 47-entry catalog.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use lumen_agents::{AGENTS, Platform, PromptInjection, TrustKind, canonical_id, index_of, spec};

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
fn earlier_lumen_agents_keep_their_positions() {
    let first: Vec<&str> = AGENTS.iter().take(10).map(|a| a.id).collect();
    assert_eq!(
        first,
        [
            "claude", "codex", "gemini", "opencode", "cursor", "copilot", "droid", "aider",
            "goose", "amp"
        ]
    );
    assert_eq!(canonical_id("cursor-agent"), "cursor");
    assert_eq!(spec("cursor-agent").map(|a| a.id), Some("cursor"));
    assert_eq!(index_of("cursor-agent"), Some(4));
    assert_eq!(canonical_id("nonsense"), "nonsense");
    assert!(spec("nonsense").is_none());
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
fn prompt_injection_modes_match_the_reference() {
    let mode = |id: &str| spec(id).map(|a| a.injection);
    assert_eq!(mode("claude"), Some(PromptInjection::Argv));
    assert_eq!(mode("codex"), Some(PromptInjection::Argv));
    assert_eq!(mode("opencode"), Some(PromptInjection::FlagPrompt));
    assert_eq!(mode("gemini"), Some(PromptInjection::FlagPromptInteractive));
    assert_eq!(mode("copilot"), Some(PromptInjection::FlagInteractive));
    assert_eq!(mode("hermes"), Some(PromptInjection::HermesQuery));
    assert_eq!(mode("aider"), Some(PromptInjection::StdinAfterStart));
    let count = |m: PromptInjection| AGENTS.iter().filter(|a| a.injection == m).count();
    assert_eq!(count(PromptInjection::HermesQuery), 1);
    assert_eq!(count(PromptInjection::FlagPrompt), 3);
    assert_eq!(count(PromptInjection::FlagPromptInteractive), 4);
    assert_eq!(count(PromptInjection::FlagInteractive), 1);
    assert_eq!(count(PromptInjection::Argv), 14);
    assert_eq!(count(PromptInjection::StdinAfterStart), 24);
    for agent in &AGENTS {
        if agent.separator {
            assert_eq!(agent.injection, PromptInjection::Argv, "{}", agent.id);
        }
        if agent.injection == PromptInjection::StdinAfterStart {
            assert!(agent.draft_flag.is_none(), "{}", agent.id);
        }
    }
}

#[test]
fn permission_presets_cover_the_reference_agents() {
    let yolo = AGENTS
        .iter()
        .filter(|a| !a.yolo_args.is_empty() || !a.yolo_env.is_empty())
        .count();
    assert_eq!(yolo, 33);
    let auto: Vec<&str> = AGENTS
        .iter()
        .filter(|a| !a.auto_args.is_empty())
        .map(|a| a.id)
        .collect();
    // The reference has claude, claude-agent-teams, codex, cursor and antigravity; Lumen adds
    // the approve-edits presets it already had for gemini, droid and aider.
    assert_eq!(
        auto,
        [
            "claude",
            "codex",
            "gemini",
            "cursor",
            "droid",
            "aider",
            "claude-agent-teams",
            "antigravity"
        ]
    );
    assert_eq!(spec("kimi").map(|a| a.yolo_args), Some(&["--auto"][..]));
    assert_eq!(
        spec("devin").map(|a| a.yolo_args),
        Some(
            &[
                "--permission-mode",
                "bypass",
                "--respect-workspace-trust",
                "false"
            ][..]
        )
    );
}

#[test]
fn trust_preflight_agents() {
    let trusted: Vec<(&str, TrustKind)> = AGENTS
        .iter()
        .filter_map(|a| a.trust.map(|t| (a.id, t)))
        .collect();
    assert_eq!(
        trusted,
        [
            ("claude", TrustKind::Claude),
            ("codex", TrustKind::Codex),
            ("cursor", TrustKind::Cursor),
            ("copilot", TrustKind::Copilot),
            ("claude-agent-teams", TrustKind::Claude),
            ("qoder", TrustKind::Qoder),
            ("qoder-cn", TrustKind::QoderCn),
            ("antigravity", TrustKind::Antigravity),
            ("kimi", TrustKind::Kimi),
            ("qwen-code", TrustKind::QwenCode),
        ]
    );
}

#[test]
fn aliases_and_required_commands() {
    assert_eq!(
        spec("codebuddy").map(|a| a.detect),
        Some(&["codebuddy", "cbc"][..])
    );
    assert_eq!(spec("dsh").map(|a| a.required), Some(&["dsh"][..]));
    assert_eq!(
        spec("kiro").map(|a| a.launch),
        Some(&["kiro-cli", "chat", "--tui"][..])
    );
    assert_eq!(
        spec("rovo").map(|a| a.launch),
        Some(&["acli", "rovodev", "run"][..])
    );
    assert_eq!(
        spec("minimax-code").map(|a| a.expected_process),
        Some("minimax-code")
    );
    assert_eq!(spec("zcode").map(|a| a.expected_process), Some("zcode-cli"));
}
