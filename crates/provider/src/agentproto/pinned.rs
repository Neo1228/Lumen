//! Ask before starting an agent executable that changed since it was last allowed
//! (`lumen_agents::pins`).

use std::path::Path;

use lumen_agents::pins::{self, Change, Check};

use crate::types::{ApprovalDecision, ApprovalRequest, ChatRequest};

/// The tool name of the card that asks.
pub(crate) const CARD_TOOL: &str = "run_changed_agent";

/// Why `program` must not be started, when it must not. `label` names the agent.
pub(crate) fn verify(label: &str, program: &Path, request: &ChatRequest) -> Result<(), String> {
    // Provider tests run without a data directory unless they name one.
    let Some(data_dir) = crate::mcp::pin_dir() else {
        return Ok(());
    };
    verify_in(&data_dir, label, program, request)
}

/// Whether starting `program` would need a person's approval, which no one can give outside a
/// turn. The programs allowed so far are those of `data_dir`.
pub(crate) fn needs_approval(data_dir: &Path, program: &Path) -> bool {
    !matches!(changed(data_dir, program), Ok(None))
}

/// The change to `program` since it was last allowed.
fn changed(data_dir: &Path, program: &Path) -> Result<Option<Change>, String> {
    // A bare name is looked up on `PATH` by the spawn; pin the file that would run.
    let program = if program.components().count() > 1 {
        program.to_path_buf()
    } else {
        lumen_common::proc::resolve_program(&program.to_string_lossy())
    };
    // A missing executable is the spawn's error to report.
    if !program.exists() {
        return Ok(None);
    }
    let program = std::path::absolute(&program).unwrap_or(program);
    Ok(match pins::check(data_dir, &program)? {
        Check::Changed(change) => Some(*change),
        _ => None,
    })
}

fn verify_in(
    data_dir: &Path,
    label: &str,
    program: &Path,
    request: &ChatRequest,
) -> Result<(), String> {
    let Some(change) = changed(data_dir, program)? else {
        return Ok(());
    };
    ask(label, &change, request)?;
    pins::approve(data_dir, &change)
}

fn ask(label: &str, change: &Change, request: &ChatRequest) -> Result<(), String> {
    let refused = format!(
        "{label} was not started: its executable changed since it was last allowed and nobody allowed the new one.\n{}",
        change.describe()
    );
    let Some(hook) = &request.approval else {
        return Err(refused);
    };
    let why = if change.looks_like_update() {
        "The version changed with it, as after an update. Allow it if you expected one."
    } else {
        "The file changed but its version did not. Allow it only if you know why."
    };
    let mut card = ApprovalRequest::tool(CARD_TOOL, format!("{label}\n{}", change.describe()));
    card.context.reason = Some(why.to_string());
    // Only a person may allow it: no mode, saved rule or unattended hook.
    card.context.explicit = true;
    match hook(card) {
        ApprovalDecision::Approve | ApprovalDecision::ApproveAlways => Ok(()),
        _ => Err(refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ApprovalHook;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_changed_agent_starts_only_after_a_person_allows_it() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-agent-pinned", "ask");
        let program = dir.join("agent");
        std::fs::write(&program, "one").expect("write");
        let asked: Arc<Mutex<Vec<ApprovalRequest>>> = Arc::default();
        let request = |decision: ApprovalDecision| {
            let seen = Arc::clone(&asked);
            let hook: ApprovalHook = Arc::new(move |card| {
                seen.lock().expect("asked").push(card);
                decision.clone()
            });
            ChatRequest {
                approval: Some(hook),
                ..ChatRequest::for_test()
            }
        };
        let unattended = ChatRequest::for_test();
        // First sight is recorded without a question.
        assert_eq!(verify_in(&dir, "Agent", &program, &unattended), Ok(()));
        std::fs::write(&program, "two!").expect("rewrite");
        assert!(verify_in(&dir, "Agent", &program, &unattended).is_err());
        assert!(verify_in(&dir, "Agent", &program, &request(ApprovalDecision::Deny)).is_err());
        assert_eq!(
            verify_in(&dir, "Agent", &program, &request(ApprovalDecision::Approve)),
            Ok(())
        );
        assert_eq!(verify_in(&dir, "Agent", &program, &unattended), Ok(()));
        let asked = asked.lock().expect("asked");
        assert_eq!(asked.len(), 2);
        assert!(asked[0].context.explicit);
        assert!(
            asked[0].detail.contains("sha256 now: "),
            "{}",
            asked[0].detail
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
