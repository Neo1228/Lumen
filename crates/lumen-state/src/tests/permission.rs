//! What each permission lets every kind of agent do, through the hook the state hands out and the
//! provider's own decision path, and that nothing stored by an older release does more.

use lumen_provider::Permission;

use super::support::*;

/// Every pair of the two old settings and the value it is read as.
#[test]
fn each_old_pair_is_read_as_the_stricter_value() {
    let (mut state, _dir) = fresh_state("permission-pairs");
    for (mode, auto, ask, deny) in [
        ("plan", Permission::Plan, Permission::Plan, Permission::Plan),
        (
            "build",
            Permission::Auto,
            Permission::Ask,
            Permission::Refuse,
        ),
        (
            "accept-edits",
            Permission::Auto,
            Permission::Edit,
            Permission::Refuse,
        ),
        (
            "full",
            Permission::Full,
            Permission::Full,
            Permission::Refuse,
        ),
    ] {
        for (approval, expected) in [("auto", auto), ("ask", ask), ("deny", deny)] {
            state.restore_permission("", mode, approval);
            assert_eq!(state.permission(), expected, "{mode} + {approval}");
        }
    }
}

#[test]
fn an_older_release_that_wrote_last_is_believed_and_a_future_word_asks() {
    let dir = fresh_dir("permission-both");
    let (mut state, _data) = fresh_state("permission-both");
    state.restore_permission("full", "plan", "ask");
    assert_eq!(state.permission(), Permission::Plan);
    state.restore_permission("full", "", "deny");
    assert_eq!(state.permission(), Permission::Refuse);
    state.restore_permission("everything", "", "");
    assert_eq!(state.permission(), Permission::Ask);
    state.restore_permission("", "", "");
    assert_eq!(state.permission(), Permission::Ask);
    drop(dir);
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
        ("/approvals deny", Permission::Refuse),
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
        use ProbeAgent::{Acp, AcpPlain, Claude, Codex, Native};
        match (permission, agent) {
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
            (Permission::Refuse, Codex) => [Refused; 5],
            (Permission::Refuse, _) => [Ran, Refused, Refused, Refused, Refused],
        }
    }

    #[test]
    fn every_permission_does_for_every_agent_what_it_says() {
        let (mut state, _dir) = fresh_state("permission-matrix");
        for permission in Permission::OFFERED.into_iter().chain([Permission::Refuse]) {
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
                        // Blocking must not turn into asking.
                        assert!(
                            before != Refused || after == Refused || mode == HarnessMode::Plan,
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
        for permission in [Permission::Plan, Permission::Edit, Permission::Ask] {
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
