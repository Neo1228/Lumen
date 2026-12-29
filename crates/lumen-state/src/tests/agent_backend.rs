//! State tests: question cards, plan review, resumable agent sessions.

use std::fs;
use std::time::{Duration, Instant};

use super::support::*;
use crate::approvals::*;
use crate::*;
use lumen_provider::{ApprovalDecision, ApprovalKind, ApprovalRequest};

fn wait_pending(state: &State) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(item) = state.pending_approvals().first() {
            return item.id;
        }
        assert!(Instant::now() < deadline, "no request became pending");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn request_of(kind: ApprovalKind) -> ApprovalRequest {
    ApprovalRequest {
        kind,
        ..ApprovalRequest::tool("ask_user", "agent asks")
    }
}

#[test]
fn external_agents_get_a_hook_in_every_mode_and_auto_only_approves_tools() {
    let dir = fresh_dir("agent-hook-modes");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.chat.approval_mode = ApprovalMode::Auto;
    // Built-in providers get an explicit approve-all hook: a missing hook denies mutating tools.
    let own = state
        .approval_hook_for(MAIN_TURN_OWNER, "opengateway")
        .expect("auto mode installs a hook");
    assert_eq!(
        own(ApprovalRequest::tool("Bash", "ls")),
        ApprovalDecision::Approve
    );
    let hook = state
        .approval_hook_for(MAIN_TURN_OWNER, "claude-cli")
        .expect("external agents always get a hook");
    assert_eq!(
        hook(ApprovalRequest::tool("Bash", "ls")),
        ApprovalDecision::Approve
    );
    assert!(state.pending_approvals().is_empty());
    let asked = std::thread::spawn(move || {
        hook(request_of(ApprovalKind::PlanReview {
            markdown: "plan".into(),
        }))
    });
    let id = wait_pending(&state);
    assert!(matches!(
        state.approval_extra(id).kind,
        ApprovalKind::PlanReview { .. }
    ));
    state.decide_approval(id, ApprovalDecision::Approve);
    assert_eq!(asked.join().unwrap(), ApprovalDecision::Approve);

    state.chat.approval_mode = ApprovalMode::Deny;
    let hook = state.approval_hook_for(MAIN_TURN_OWNER, "acp-omp").unwrap();
    assert_eq!(
        hook(ApprovalRequest::tool("Bash", "ls")),
        ApprovalDecision::Deny
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn agent_sessions_resume_only_while_the_transcript_matches() {
    let dir = fresh_dir("agent-sessions");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(
        state.agent_slot("s1", "opengateway", 0, 2).is_none(),
        "native providers have none"
    );
    let slot = state.agent_slot("s1", "claude-cli", 0, 2).unwrap();
    assert_eq!(slot.id(), None);
    slot.set_id(Some("agent-abc".into()));
    state.flush_agent_sessions();
    assert_eq!(
        state
            .chat
            .approval
            .agent_sessions
            .stored_id("s1", "claude-cli")
            .as_deref(),
        Some("agent-abc")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.join("agent_sessions.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Same history length as after the last turn: resume.
    let next = state.agent_slot("s1", "claude-cli", 2, 4).unwrap();
    assert_eq!(next.id().as_deref(), Some("agent-abc"));
    // A different provider or a rewound transcript starts fresh.
    assert_eq!(
        state.agent_slot("s1", "codex-cli", 2, 4).unwrap().id(),
        None
    );
    let rewound = state.agent_slot("s1", "claude-cli", 0, 2).unwrap();
    assert_eq!(rewound.id(), None);
    state.flush_agent_sessions();
    assert_eq!(
        state
            .chat
            .approval
            .agent_sessions
            .stored_id("s1", "claude-cli"),
        None
    );
    // The store survives a restart.
    let slot = state.agent_slot("s2", "codex-cli", 4, 6).unwrap();
    slot.set_id(Some("thread-9".into()));
    state.flush_agent_sessions();
    let mut restarted = State::new_with_data_dir(dir.to_path_buf());
    assert_eq!(
        restarted
            .agent_slot("s2", "codex-cli", 6, 8)
            .unwrap()
            .id()
            .as_deref(),
        Some("thread-9")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_cumulative_cost_of_an_agent_session_is_kept_between_turns_and_restarts() {
    let dir = fresh_dir("agent-session-cost");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let first = state.agent_slot("s1", "acp-grok", 0, 2).unwrap();
    assert_eq!(first.cost(), None);
    first.set_id(Some("g-1".into()));
    first.set_cost(Some(0.25));
    state.flush_agent_sessions();
    // The next turn starts from what the last one reported.
    let second = state.agent_slot("s1", "acp-grok", 2, 4).unwrap();
    assert_eq!(second.id().as_deref(), Some("g-1"));
    assert_eq!(second.cost(), Some(0.25));
    second.set_cost(Some(0.40));
    state.flush_agent_sessions();
    let mut restarted = State::new_with_data_dir(dir.to_path_buf());
    let third = restarted.agent_slot("s1", "acp-grok", 4, 6).unwrap();
    assert_eq!(third.cost(), Some(0.40));
    // A rewound transcript forgets the cost together with the session.
    let rewound = restarted.agent_slot("s1", "acp-grok", 0, 2).unwrap();
    assert_eq!(rewound.id(), None);
    assert_eq!(rewound.cost(), None);
    let _ = fs::remove_dir_all(&dir);
}
