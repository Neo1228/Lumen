//! What each permission lets every kind of agent do, through the hook the state hands out and the
//! provider's own decision path, and that nothing stored by an older release does more.

use lumen_provider::Permission;

use super::support::*;
use crate::State;

/// A store with the keys given, and nothing else an older or newer release would write.
fn store_with(data: &std::path::Path, keys: &[(&str, &str)]) {
    let text = include_str!("golden/store_v4_two_settings.json");
    let mut store: serde_json::Value = serde_json::from_str(text).expect("json");
    let store_keys = store.as_object_mut().expect("an object");
    store_keys.remove("mode");
    store_keys.remove("approval");
    for (key, value) in keys {
        store_keys.insert((*key).to_owned(), (*value).into());
    }
    std::fs::create_dir_all(data).expect("data folder");
    std::fs::write(data.join("sessions.json"), store.to_string()).expect("store");
}

/// Whatever a store holds, and however it gets there: the value of the next start is the same
/// whether the desktop app or a session-only writer (`lumen ask`, the SSH session, the stdio
/// server) saved last, and the two old keys are gone from the file and its journal.
#[test]
fn no_writer_drops_or_passes_on_the_old_settings() {
    // Every pair and every clash is read in the provider's own test; here it is who writes.
    let stores = [
        vec![("mode", "plan"), ("approval", "ask")],
        vec![("mode", "plan"), ("approval", "deny")],
        vec![("mode", "build"), ("approval", "deny")],
        vec![("mode", "full"), ("approval", "auto")],
        // An older release wrote after a newer one.
        vec![
            ("permission", "auto"),
            ("mode", "plan"),
            ("approval", "ask"),
        ],
        vec![
            ("permission", "auto"),
            ("mode", "build"),
            ("approval", "deny"),
        ],
        vec![("permission", "refuse")],
        vec![("permission", "everything")],
        vec![],
    ];
    for keys in stores {
        let word = |key: &str| {
            keys.iter()
                .find(|(one, _)| *one == key)
                .map_or("", |(_, value)| *value)
        };
        let expected = Permission::from_store(word("permission"), word("mode"), word("approval"));
        for session_only in [true, false] {
            for saves in [1, 2] {
                let what = format!("{keys:?}, session only: {session_only}, {saves} saves");
                let dir = fresh_dir("permission-writers");
                let data = dir.join("data");
                store_with(&data, &keys);
                for run in 0..saves {
                    let mut state =
                        State::headless_with_data_dir(data.clone(), crate::HeadlessRun::STORED);
                    assert_eq!(state.permission(), expected, "{what}: read {run}");
                    state.set_session_only_writer(session_only);
                    if session_only {
                        // What one run was started with is not the stored choice.
                        state.set_run_permission(Permission::Full, true);
                    }
                    state.new_session();
                    state.save();
                    state.flush_saves();
                }
                for file in ["sessions.json", "sessions.log.jsonl"] {
                    let text = std::fs::read_to_string(data.join(file)).unwrap_or_default();
                    for old in ["\"mode\":", "\"approval\":", "\"approval\" :"] {
                        assert!(!text.contains(old), "{what}: {file} keeps {old}");
                    }
                }
                let next = State::new_with_data_dir(data);
                assert_eq!(next.permission(), expected, "{what}: the next start");
            }
        }
    }
}

/// The first use of a data folder by the command line stores no permission of its own run.
#[test]
fn a_run_of_the_command_line_stores_no_permission_of_its_own() {
    let dir = fresh_dir("permission-first-run");
    let data = dir.join("data");
    let mut state = State::headless_with_data_dir(data.clone(), crate::HeadlessRun::STORED);
    state.set_session_only_writer(true);
    state.set_run_permission(Permission::Auto, false);
    // Nothing on disk to take the settings over from: the run writes the whole store.
    for file in ["sessions.json", "sessions.log.jsonl"] {
        let _ = std::fs::remove_file(data.join(file));
    }
    state.new_session();
    state.save();
    state.flush_saves();
    drop(state);
    assert_eq!(State::new_with_data_dir(data).permission(), Permission::Ask);
}

#[test]
fn the_old_commands_still_work_and_say_what_replaced_them() {
    let (mut state, _dir) = fresh_state("permission-commands");
    for (command, permission) in [
        ("/permission edit", Permission::Edit),
        ("/approvals auto", Permission::Auto),
        ("/mode plan", Permission::Plan),
        // The policy does not come back with the mode: Plan took its place.
        ("/mode build", Permission::Ask),
        ("/mode full", Permission::Full),
        ("/approvals deny", Permission::Block),
        ("/permission ask", Permission::Ask),
    ] {
        state.handle_command(command);
        assert_eq!(state.permission(), permission, "{command}");
    }
    let said = state.chats.sessions[state.active_index()]
        .messages
        .iter()
        .filter(|msg| msg.text.contains("/permission auto"))
        .count();
    assert_eq!(said, 1, "the note names the new command");
}

#[test]
fn the_keyboard_never_reaches_a_permission_that_runs_commands() {
    let (mut state, _dir) = fresh_state("permission-cycle");
    for start in Permission::OFFERED {
        state.select_permission(start);
        for _ in 0..4 {
            state.cycle_permission();
            assert!(
                matches!(
                    state.permission(),
                    Permission::Plan | Permission::Ask | Permission::Edit
                ),
                "{start:?}"
            );
        }
    }
}

/// The agents are scripted programs, which need a Unix shell.
#[cfg(unix)]
mod agents {
    use std::time::{Duration, Instant};

    use lumen_provider::{
        ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalMode, HarnessMode, Permission,
        ProbeAgent, ProbeCall, probe,
    };

    use crate::State;
    use crate::approvals::MAIN_TURN_OWNER;
    use crate::tests::support::*;

    /// What became of one call.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Seen {
        Refused,
        /// A card came up. It was denied, and nothing ran.
        Asked,
        Ran,
    }
    use Seen::{Asked, Ran, Refused};

    /// Make `call` with `hook`, whose cards come up in `state`.
    fn try_call(
        state: &mut State,
        agent: ProbeAgent,
        call: ProbeCall,
        mode: HarnessMode,
        hook: ApprovalHook,
    ) -> Seen {
        let root = fresh_dir("permission-probe");
        let folder = root.to_path_buf();
        let turn = std::thread::spawn(move || probe(agent, call, mode, hook, &folder));
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut asked = false;
        while !turn.is_finished() {
            assert!(
                Instant::now() < deadline,
                "{agent:?} {call:?} {mode:?} hangs"
            );
            if let Some(card) = state.pending_approvals().first() {
                asked = true;
                state.decide_approval(card.id, ApprovalDecision::Deny);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let ran = turn
            .join()
            .expect("turn")
            .expect("the turn reached its call");
        assert!(
            !(asked && ran),
            "a denied call ran: {agent:?} {call:?} {mode:?}"
        );
        match (ran, asked) {
            (true, _) => Ran,
            (false, true) => Asked,
            (false, false) => Refused,
        }
    }

    fn under(
        state: &mut State,
        permission: Permission,
        agent: ProbeAgent,
        call: ProbeCall,
    ) -> Seen {
        state.models.permission = permission;
        let hook = state.approval_hook(MAIN_TURN_OWNER).expect("a hook");
        try_call(state, agent, call, permission.mode(), hook)
    }

    /// Read, edit, routine command, destructive command, network call.
    const fn expected(permission: Permission, agent: ProbeAgent) -> [Seen; 5] {
        use ProbeAgent::{Acp, AcpPlain, AcpSilent, Claude, Codex, Native};
        match (permission, agent) {
            // An agent that asks nothing does what it likes, as the sentences say.
            (_, AcpSilent) => [Ran; 5],
            // The built-in agent makes no change in Plan, asked or not.
            (Permission::Plan, Native) => [Ran, Refused, Refused, Refused, Refused],
            // A command stays inside Codex's read-only sandbox.
            (Permission::Plan, Codex) => [Ran, Asked, Ran, Asked, Asked],
            (Permission::Plan | Permission::Ask, Native | Claude | Acp | AcpPlain) => {
                [Ran, Asked, Asked, Asked, Asked]
            }
            // Codex reads files with commands.
            (Permission::Ask, Codex) => [Asked; 5],
            (Permission::Edit, Codex) => [Asked, Ran, Asked, Asked, Asked],
            (Permission::Edit, _) => [Ran, Ran, Asked, Asked, Asked],
            (Permission::Auto, _) => [Ran; 5],
            // Without a mode that asks nothing the agent's own questions still come up.
            (Permission::Full, AcpPlain) => [Ran, Asked, Asked, Asked, Asked],
            (Permission::Full, _) => [Ran; 5],
            (Permission::Refuse, Codex) => [Ran, Refused, Ran, Refused, Refused],
            (Permission::Block, Codex) => [Refused; 5],
            (Permission::Refuse | Permission::Block, _) => {
                [Ran, Refused, Refused, Refused, Refused]
            }
        }
    }

    #[test]
    fn every_permission_does_for_every_agent_what_it_says() {
        let (mut state, _dir) = fresh_state("permission-matrix");
        for permission in Permission::ALL {
            for agent in ProbeAgent::ALL {
                let seen = ProbeCall::ALL.map(|call| under(&mut state, permission, agent, call));
                assert_eq!(
                    seen,
                    expected(permission, agent),
                    "{permission:?} {agent:?}"
                );
            }
        }
    }

    /// The hook release 0.1 gave a turn of `mode` under `approval`, kept to compare against.
    fn old_hook(state: &State, mode: HarnessMode, approval: ApprovalMode) -> ApprovalHook {
        use std::sync::Arc;
        let gate = Arc::clone(&state.chat.approval.gate);
        if mode == HarnessMode::AcceptEdits && approval == ApprovalMode::Ask {
            return Arc::new(move |request| {
                let whole = request
                    .preview
                    .as_ref()
                    .and_then(|preview| preview.complete());
                let ordinary = request.kind == ApprovalKind::Tool
                    && !request.context.explicit
                    && whole
                        .is_some_and(|whole| whole.files.iter().all(|file| file.unseen.is_none()))
                    && lumen_provider::approval_risk::classify_request(
                        &request.tool,
                        &request.detail,
                        whole,
                        &request.context,
                    )
                    .is_none();
                if ordinary {
                    ApprovalDecision::Approve
                } else {
                    gate.request_unless_contained(MAIN_TURN_OWNER, request)
                }
            });
        }
        Arc::new(move |request| match approval {
            ApprovalMode::Auto
                if request.kind == ApprovalKind::Tool && !request.context.explicit =>
            {
                ApprovalDecision::Approve
            }
            ApprovalMode::Auto => gate.request(MAIN_TURN_OWNER, request),
            ApprovalMode::Deny if request.kind == ApprovalKind::Tool => ApprovalDecision::Deny,
            ApprovalMode::Deny => gate.request(MAIN_TURN_OWNER, request),
            ApprovalMode::Ask => gate.request_unless_contained(MAIN_TURN_OWNER, request),
        })
    }

    /// A store an older release wrote with `mode` and `approval`.
    fn old_store(data: &std::path::Path, mode: HarnessMode, approval: &str) {
        let text = include_str!("golden/store_v4_two_settings.json")
            .replace(
                r#""mode": "build""#,
                &format!(r#""mode": "{}""#, mode.as_str()),
            )
            .replace(
                r#""approval": "deny""#,
                &format!(r#""approval": "{approval}""#),
            );
        std::fs::create_dir_all(data).expect("data folder");
        std::fs::write(data.join("sessions.json"), text).expect("store");
    }

    #[test]
    fn no_stored_pair_of_the_old_settings_does_more_unasked_than_before() {
        for mode in HarnessMode::ALL {
            for (approval, word) in [
                (ApprovalMode::Auto, "auto"),
                (ApprovalMode::Ask, "ask"),
                (ApprovalMode::Deny, "deny"),
            ] {
                let dir = fresh_dir("permission-old-store");
                let data = dir.join("data");
                old_store(&data, mode, word);
                let mut state = State::new_with_data_dir(data.clone());
                let permission = state.permission();
                for agent in ProbeAgent::ALL {
                    for call in ProbeCall::ALL {
                        let hook = old_hook(&state, mode, approval);
                        let before = try_call(&mut state, agent, call, mode, hook);
                        let after = under(&mut state, permission, agent, call);
                        let what = format!(
                            "{mode:?} + {approval:?} -> {permission:?}: {agent:?} {call:?}"
                        );
                        assert!(after != Ran || before == Ran, "{what} runs unasked now");
                        if permission.pair() == (mode, approval) {
                            assert_eq!(after, before, "{what}: the pair has a value of its own");
                        }
                        // Blocking must not turn into asking.
                        assert!(
                            before != Refused || after == Refused,
                            "{what} was refused and is {after:?} now"
                        );
                    }
                }
                // Read once: the next save writes the one setting and neither of the two.
                state.save();
                state.flush_saves();
                let text = std::fs::read_to_string(data.join("sessions.json")).expect("store");
                let store: serde_json::Value = serde_json::from_str(&text).expect("json");
                assert_eq!(store["permission"], permission.as_str());
                assert!(store.get("mode").is_none() && store.get("approval").is_none());
                drop(state);
                assert_eq!(State::new_with_data_dir(data).permission(), permission);
            }
        }
    }

    #[test]
    fn nothing_waits_for_a_person_in_a_process_nobody_watches() {
        let (mut state, _dir) = fresh_state("permission-unattended");
        for permission in Permission::ALL {
            state.set_run_permission(permission, true);
            for agent in ProbeAgent::ALL {
                for call in ProbeCall::ALL {
                    let seen = under(&mut state, permission, agent, call);
                    assert_ne!(seen, Asked, "{permission:?} {agent:?} {call:?}");
                    let attended = expected(permission, agent)[ProbeCall::ALL
                        .iter()
                        .position(|one| *one == call)
                        .expect("listed")];
                    assert_eq!(
                        seen == Ran,
                        attended == Ran,
                        "{permission:?} {agent:?} {call:?}"
                    );
                }
            }
        }
    }
}
