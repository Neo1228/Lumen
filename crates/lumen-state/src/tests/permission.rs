//! The permission control is a view of the mode and the approval policy: it shows every stored
//! pair as it is, stores exactly the pair that is chosen, and what it says of a pair is what every
//! kind of agent then does.

use lumen_provider::HarnessMode;

use super::support::*;
use crate::{ApprovalMode, PermissionRow, PickerKind, State};

/// The twelve pairs the two settings can be, with the word and the name of the control for each.
const PAIRS: [(HarnessMode, ApprovalMode, Option<&str>, &str); 12] = [
    (
        HarnessMode::Plan,
        ApprovalMode::Auto,
        None,
        "Custom: Plan, approving what it would ask",
    ),
    (
        HarnessMode::Plan,
        ApprovalMode::Ask,
        Some("plan"),
        "Plan only",
    ),
    (
        HarnessMode::Plan,
        ApprovalMode::Deny,
        None,
        "Custom: Plan, refusing what it would ask",
    ),
    (
        HarnessMode::Build,
        ApprovalMode::Auto,
        Some("auto"),
        "Run without asking",
    ),
    (
        HarnessMode::Build,
        ApprovalMode::Ask,
        Some("ask"),
        "Ask first",
    ),
    (
        HarnessMode::Build,
        ApprovalMode::Deny,
        None,
        "Custom: Build, refusing what it would ask",
    ),
    (
        HarnessMode::AcceptEdits,
        ApprovalMode::Auto,
        None,
        "Custom: Accept edits, approving what it would ask",
    ),
    (
        HarnessMode::AcceptEdits,
        ApprovalMode::Ask,
        Some("edit"),
        "Edit freely",
    ),
    (
        HarnessMode::AcceptEdits,
        ApprovalMode::Deny,
        None,
        "Custom: Accept edits, refusing what it would ask",
    ),
    (
        HarnessMode::Full,
        ApprovalMode::Auto,
        None,
        "Custom: Full access, approving what it would ask",
    ),
    (
        HarnessMode::Full,
        ApprovalMode::Ask,
        Some("full"),
        "Full access",
    ),
    (
        HarnessMode::Full,
        ApprovalMode::Deny,
        None,
        "Custom: Full access, refusing what it would ask",
    ),
];

/// A store that holds the pair, as the two older commands write it, and the state on it.
fn stored(tag: &str, mode: HarnessMode, approval: ApprovalMode) -> (State, TestDir) {
    let dir = fresh_dir(tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.new_session();
    state.select_mode(mode);
    state.set_approval_mode(approval);
    state.flush_saves();
    drop(state);
    (State::new_with_data_dir(dir.join("data")), dir)
}

/// The two settings as the file and its journal hold them.
fn on_disk(dir: &TestDir) -> (HarnessMode, ApprovalMode) {
    let next = State::new_with_data_dir(dir.join("data"));
    (next.models.mode, next.chat.approval_mode)
}

#[test]
fn every_pair_is_shown_as_it_is() {
    for (mode, approval, name, label) in PAIRS {
        let (state, dir) = stored("permission-shown", mode, approval);
        let now = state.permission();
        assert_eq!(now.pair(), (mode, approval));
        assert_eq!((now.name(), now.label().as_str()), (name, label));
        let rows = state.permission_rows();
        assert_eq!(rows[..5], PermissionRow::NAMED, "{label}");
        assert_eq!(rows.len(), if name.is_some() { 5 } else { 6 }, "{label}");
        let selected = rows.iter().filter(|row| **row == now).count();
        assert_eq!(selected, 1, "{label}");
        // Reading it converted nothing.
        assert_eq!(on_disk(&dir), (mode, approval), "{label}");
    }
}

#[test]
fn choosing_a_row_stores_exactly_its_pair() {
    for (mode, approval, _, label) in PAIRS {
        for row in PermissionRow::NAMED {
            let (mut state, dir) = stored("permission-chosen", mode, approval);
            state.choose_permission(row);
            assert_eq!(state.permission(), row, "{label} to {row:?}");
            state.flush_saves();
            assert_eq!(on_disk(&dir), row.pair(), "{label} to {row:?}");
        }
    }
}

#[test]
fn looking_at_the_control_changes_nothing() {
    for (mode, approval, _, label) in PAIRS {
        let (mut state, dir) = stored("permission-looked-at", mode, approval);
        state.set_picker(PickerKind::Modes);
        assert_eq!(state.picker_count(), state.permission_rows().len());
        state.set_picker(PickerKind::None);
        assert_eq!(state.permission().pair(), (mode, approval), "{label}");
        // The row in force, chosen again: with a name or without.
        state.set_picker(PickerKind::Modes);
        let now = state.permission();
        let at = state.permission_rows().iter().position(|row| *row == now);
        state.picker_pick(at.expect("its own row"));
        assert_eq!(state.palette.picker, PickerKind::None);
        state.handle_command("/permission");
        state.handle_command("/permission everything");
        state.flush_saves();
        assert_eq!(on_disk(&dir), (mode, approval), "{label}");
    }
}

#[test]
fn the_command_sets_the_pair_of_its_name() {
    let (mut state, _dir) = fresh_state("permission-command");
    for row in PermissionRow::NAMED {
        let name = row.name().expect("a named row");
        state.handle_command(&format!("/permission {name}"));
        assert_eq!(state.permission(), row, "{name}");
    }
    // The older commands still change one of the two and keep the other.
    state.handle_command("/approvals deny");
    assert_eq!(
        state.permission().pair(),
        (HarnessMode::Full, ApprovalMode::Deny)
    );
    state.handle_command("/mode plan");
    assert_eq!(
        state.permission().pair(),
        (HarnessMode::Plan, ApprovalMode::Deny)
    );
}

/// `lumen ask` and a remote turn whose client shows no cards: a question would wait for minutes
/// for nobody. Somebody at the window still gets it.
#[test]
fn a_question_nobody_can_answer_is_refused_at_once() {
    use lumen_provider::{ApprovalDecision, ApprovalKind, ApprovalRequest};
    let (mut state, _dir) = fresh_state("permission-unattended");
    state.set_approval_mode(ApprovalMode::Deny);
    for unattended in [true, false] {
        state.set_unattended(unattended);
        let hook = state
            .approval_hook(crate::approvals::MAIN_TURN_OWNER)
            .expect("a hook");
        let asked = std::thread::spawn(move || {
            hook(ApprovalRequest {
                kind: ApprovalKind::PlanReview {
                    markdown: "plan".to_owned(),
                },
                ..ApprovalRequest::tool("ExitPlanMode", "plan")
            })
        });
        assert!(wait_until(
            || asked.is_finished() || !state.pending_approvals().is_empty()
        ));
        let cards = state.pending_approvals().to_vec();
        assert_eq!(cards.is_empty(), unattended);
        for card in cards {
            state.decide_approval(card.id, ApprovalDecision::Approve);
        }
        let answer = asked.join().expect("an answer");
        assert_eq!(answer == ApprovalDecision::Deny, unattended);
    }
}

/// The agents are scripted programs, which need a Unix shell.
#[cfg(unix)]
mod agents {
    use std::time::{Duration, Instant};

    use lumen_provider::{
        ApprovalDecision, ApprovalHook, ApprovalMode, HarnessMode, ProbeAgent, ProbeCall, probe,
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

    /// What a mode does when what it would ask is asked: read, edit, routine command, destructive
    /// command, network call.
    const fn asking(mode: HarnessMode, agent: ProbeAgent) -> [Seen; 5] {
        use ProbeAgent::{AcpPlain, AcpSilent, Codex, Native};
        match (mode, agent) {
            // An agent that asks nothing does what it likes, as the sentences say.
            (_, AcpSilent) => [Ran; 5],
            // The built-in agent makes no change in Plan, asked or not.
            (HarnessMode::Plan, Native) => [Ran, Refused, Refused, Refused, Refused],
            // A command stays inside Codex's read-only sandbox.
            (HarnessMode::Plan, Codex) => [Ran, Asked, Ran, Asked, Asked],
            (HarnessMode::Plan, _) => [Ran, Asked, Asked, Asked, Asked],
            // Codex reads files with commands.
            (HarnessMode::Build, Codex) => [Asked; 5],
            (HarnessMode::Build, _) => [Ran, Asked, Asked, Asked, Asked],
            (HarnessMode::AcceptEdits, Codex) => [Asked, Ran, Asked, Asked, Asked],
            (HarnessMode::AcceptEdits, _) => [Ran, Ran, Asked, Asked, Asked],
            // Without a mode that asks nothing the agent's own questions still come up.
            (HarnessMode::Full, AcpPlain) => [Ran, Asked, Asked, Asked, Asked],
            (HarnessMode::Full, _) => [Ran; 5],
        }
    }

    #[test]
    fn every_pair_does_for_every_agent_what_its_sentence_says() {
        let (mut state, _dir) = fresh_state("permission-matrix");
        for (mode, approval, _, label) in super::PAIRS {
            (state.models.mode, state.chat.approval_mode) = (mode, approval);
            for agent in ProbeAgent::ALL {
                let expected = match approval {
                    ApprovalMode::Ask => asking(mode, agent),
                    // Edits are approved by the mode itself only under `ask`.
                    _ => {
                        let mode = if mode == HarnessMode::AcceptEdits {
                            HarnessMode::Build
                        } else {
                            mode
                        };
                        let instead = if approval == ApprovalMode::Auto {
                            Ran
                        } else {
                            Refused
                        };
                        asking(mode, agent).map(|seen| if seen == Asked { instead } else { seen })
                    }
                };
                let seen = ProbeCall::ALL.map(|call| {
                    let hook = state.approval_hook(MAIN_TURN_OWNER).expect("a hook");
                    try_call(&mut state, agent, call, mode, hook)
                });
                assert_eq!(seen, expected, "{label} {agent:?}");
            }
        }
    }
}
