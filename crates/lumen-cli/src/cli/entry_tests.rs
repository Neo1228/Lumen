//! Every way into Lumen that reads the stored permission or starts an agent, by name, and what
//! each makes of a store an earlier release wrote.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lumen_common::testutil::TestDir;
use lumen_state::{ApprovalMode, Permission, State};

use super::run_permission::RunPermission;

/// What opens a state, reads the store or decides what an agent may do.
const SIGNS: [&str; 9] = [
    "State::headless",
    "State::desktop",
    "set_run_permission(",
    "HarnessMode::parse(",
    "Permission::from_old(",
    "Permission::from_store(",
    "ChatRequest {",
    "SESSIONS_FILE",
    "\"sessions.json\"",
];

/// A file with such a sign, who it is, and how often each sign stands there.
type EntryPoint = (&'static str, &'static str, &'static [(&'static str, usize)]);
const ENTRY_POINTS: &[EntryPoint] = &[
    (
        "apps/lumen/src/main.rs",
        "the desktop app",
        &[("State::desktop", 1)],
    ),
    (
        "crates/lumen-bots/src/runner.rs",
        "bots: a mode of their own in the bot's file",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-cli/src/cli/control.rs",
        "settings and terminal commands: start no agent",
        &[("State::headless", 2)],
    ),
    (
        "crates/lumen-cli/src/cli/groups.rs",
        "command groups: start no agent",
        &[("State::headless", 1)],
    ),
    (
        "crates/lumen-cli/src/cli/groups/agent.rs",
        "agent status: starts no agent",
        &[("State::headless", 1)],
    ),
    (
        "crates/lumen-cli/src/cli/groups/artifacts.rs",
        "artifacts: start no agent",
        &[("State::headless", 2)],
    ),
    (
        "crates/lumen-cli/src/cli/groups/skills.rs",
        "skills: start no agent",
        &[("State::headless", 3)],
    ),
    (
        "crates/lumen-cli/src/cli/groups/terminal.rs",
        "terminals: start no agent",
        &[("State::headless", 1)],
    ),
    (
        "crates/lumen-cli/src/cli/run_permission.rs",
        "lumen ask and worktree create --prompt",
        &[("set_run_permission(", 1)],
    ),
    (
        "crates/lumen-cli/src/cli/serve.rs",
        "lumen serve, and the phone behind it",
        &[("State::headless", 1), ("set_run_permission(", 1)],
    ),
    (
        "crates/lumen-cli/src/remote.rs",
        "the SSH session",
        &[("State::headless", 1)],
    ),
    (
        "crates/lumen-cli/src/remote/permission.rs",
        "what a remote session may choose",
        &[("HarnessMode::parse(", 1), ("Permission::from_old(", 1)],
    ),
    (
        "crates/lumen-cli/src/remote/stdio.rs",
        "the stdio server of a remote desktop",
        &[("State::headless", 1), ("set_run_permission(", 3)],
    ),
    (
        "crates/lumen-companion/src/pwa/store/snapshot.rs",
        "the phone: reads chats, no settings",
        &[("SESSIONS_FILE", 1)],
    ),
    (
        "crates/lumen-core/src/paths.rs",
        "the name of the file",
        &[("\"sessions.json\"", 1), ("SESSIONS_FILE", 1)],
    ),
    (
        "crates/lumen-state/src/admin.rs",
        "the administrator policy's stricter value",
        &[("Permission::from_old(", 1)],
    ),
    (
        "crates/lumen-state/src/agent_detach.rs",
        "a turn joined after a restart",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/agents.rs",
        "/spawn and other subagents",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/app_state.rs",
        "every state: reads the store",
        &[("SESSIONS_FILE", 1)],
    ),
    (
        "crates/lumen-state/src/attachments.rs",
        "attachments: names in chats, no settings",
        &[("\"sessions.json\"", 1)],
    ),
    (
        "crates/lumen-state/src/chat/state.rs",
        "chat turns, queued prompts and automations",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/chat_compact.rs",
        "compaction: no tools",
        &[("ChatRequest {", 2)],
    ),
    (
        "crates/lumen-state/src/data_removal.rs",
        "removing all data",
        &[("\"sessions.json\"", 1)],
    ),
    (
        "crates/lumen-state/src/evidence/services.rs",
        "orchestration workers: always ask through their run",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/git/scm/ai.rs",
        "commit messages: no tools",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/perf_notices.rs",
        "the size of the file",
        &[("\"sessions.json\"", 1)],
    ),
    (
        "crates/lumen-state/src/persist/store.rs",
        "every reader and writer of the store",
        &[("Permission::from_store(", 1)],
    ),
    (
        "crates/lumen-state/src/settings.rs",
        "the setting itself",
        &[("set_run_permission(", 1)],
    ),
    (
        "crates/lumen-state/src/skill_draft.rs",
        "skill drafts: no tools",
        &[("ChatRequest {", 1)],
    ),
    (
        "crates/lumen-state/src/slash/config.rs",
        "/mode of earlier releases",
        &[("HarnessMode::parse(", 1)],
    ),
];

fn rust_files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a source folder") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if path.is_dir() {
            if name != "tests" && name != "scenes" {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") && !name.contains("test") && !name.contains("scenes") {
            out.push(path);
        }
    }
}

/// A new way in has to be added here by name, and with it the question what it does with the
/// stored permission: read it through the state, and start nothing that runs more unasked.
#[test]
fn every_entry_point_is_known_by_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = lumen_core::paths::canonicalize(&root).expect("the repository");
    let mut files = Vec::new();
    for group in ["crates", "apps"] {
        for member in std::fs::read_dir(root.join(group)).expect("members") {
            let member = member.expect("a member").path();
            // The provider runs what it is handed; the lists here are who hands it over.
            if member.join("src").is_dir() && !member.ends_with("crates/provider") {
                rust_files(&member.join("src"), &mut files);
            }
        }
    }
    let mut found = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("source");
        let text = text.replace("\r\n", "\n");
        let code = text
            .split("#[cfg(test)]\nmod ")
            .next()
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let counts: BTreeMap<String, usize> = SIGNS
            .iter()
            .map(|sign| ((*sign).to_owned(), code.matches(sign).count()))
            .filter(|(_, count)| *count > 0)
            .collect();
        if !counts.is_empty() {
            let name = file.strip_prefix(&root).expect("inside");
            found.insert(name.to_string_lossy().replace('\\', "/"), counts);
        }
    }
    let listed: BTreeMap<String, BTreeMap<String, usize>> = ENTRY_POINTS
        .iter()
        .map(|(file, _, signs)| {
            let signs = signs
                .iter()
                .map(|(sign, count)| ((*sign).to_owned(), *count))
                .collect();
            ((*file).to_owned(), signs)
        })
        .collect();
    assert_eq!(found, listed, "left: the sources, right: the list above");
}

/// A store of the earlier release, with the pair given and a newer value when one is.
fn store(data: &Path, mode: &str, approval: &str, newer: Option<&str>) {
    let text = include_str!("../../../lumen-state/src/tests/golden/store_v4_two_settings.json");
    let mut store: serde_json::Value = serde_json::from_str(text).expect("json");
    store["mode"] = mode.into();
    store["approval"] = approval.into();
    if let Some(newer) = newer {
        store["permission"] = newer.into();
    }
    std::fs::create_dir_all(data).expect("data folder");
    std::fs::write(data.join("sessions.json"), store.to_string()).expect("store");
}

#[test]
fn no_start_without_a_person_runs_more_than_the_stored_pair_or_asks() {
    for mode in ["plan", "build", "accept-edits", "full"] {
        for approval in ["auto", "ask", "deny"] {
            for newer in [None, Some("full"), Some("plan")] {
                let dir = TestDir::with_prefix("lumen-cli", "entry");
                let data = dir.join("data");
                store(&data, mode, approval, newer);
                let what = format!("{mode} + {approval} + {newer:?}");
                let stored = Permission::from_store(newer.unwrap_or_default(), mode, approval);
                let open = || State::headless_with_data_dir(data.clone());
                assert_eq!(open().permission(), stored, "{what}: the state");

                // `lumen ask` and `worktree create --prompt`.
                let mut ask = open();
                RunPermission::Stored.apply_unattended(&mut ask);
                assert!(ask.permission() <= stored, "{what}: ask");
                assert!(ask.permission() <= Permission::Ask, "{what}: ask");

                // `lumen serve`, with and without the older flag.
                for flag in [RunPermission::Stored, RunPermission::Old(ApprovalMode::Ask)] {
                    let serve = flag.apply(stored);
                    assert!(serve <= Permission::Ask, "{what}: serve {flag:?}");
                }
                assert!(
                    RunPermission::Stored.apply(stored) <= stored,
                    "{what}: serve"
                );
                assert_eq!(
                    RunPermission::Old(ApprovalMode::Deny).apply(stored),
                    Permission::Refuse,
                    "{what}: an explicit deny"
                );
            }
        }
    }
    for named in Permission::ALL {
        assert_eq!(RunPermission::Named(named).apply(Permission::Plan), named);
    }
}

/// What the help says is what the code does.
#[test]
fn the_help_names_the_true_default() {
    for command in ["ask", "serve"] {
        let (command, _) = super::spec::find(&[command.to_owned()]).expect("a command");
        let flag = command
            .flags
            .iter()
            .find(|flag| flag.long == "--permission")
            .expect("the flag");
        assert!(
            flag.help
                .contains("default: ask, or the stored permission when that is stricter"),
            "{}",
            flag.help
        );
    }
    for stored in Permission::ALL {
        assert_eq!(
            RunPermission::Stored.apply(stored),
            stored.min(Permission::Ask)
        );
    }
}
