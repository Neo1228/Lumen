//! Applying the administrator policy to model turns.

use std::sync::Arc;

use lumen_common::admin_policy::AdminPolicy;

use crate::types::{ApprovalDecision, ApprovalHook, ApprovalKind, ChatRequest, HarnessMode};

/// Whether `provider` is an agent CLI that runs its own tools.
pub(crate) fn is_agent_cli(provider: &str) -> bool {
    matches!(provider, "claude-cli" | "codex-cli") || provider.starts_with("acp-")
}

/// A copy of `request` whose approval hook refuses what the policy denies. An agent CLI asks
/// this hook before it runs a tool; it cannot grant itself "always allow" past it.
pub(crate) fn screened(policy: &Arc<AdminPolicy>, request: &ChatRequest) -> ChatRequest {
    let inner = request.approval.clone();
    // What each CLI does with a request when nobody is there to ask.
    let allow_unasked = match request.mode {
        HarnessMode::Full => true,
        HarnessMode::Plan => false,
        HarnessMode::Build | HarnessMode::AcceptEdits => request.provider != "claude-cli",
    };
    let policy = Arc::clone(policy);
    let hook: ApprovalHook = Arc::new(move |asked| {
        let tool_call = matches!(asked.kind, ApprovalKind::Tool);
        if tool_call && let Err(reason) = policy.check_tool(&asked.tool, Some(&asked.detail)) {
            return ApprovalDecision::DenyWith(reason);
        }
        match &inner {
            Some(hook) => match hook(asked) {
                ApprovalDecision::ApproveAlways => ApprovalDecision::Approve,
                other => other,
            },
            None if tool_call && allow_unasked => ApprovalDecision::Approve,
            None => ApprovalDecision::Deny,
        }
    });
    ChatRequest {
        approval: Some(hook),
        ..request.clone()
    }
}
