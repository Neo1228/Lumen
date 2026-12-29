//! The built-in agent's saved "Always allow" rules in front of a chat's approval hook; the
//! rules themselves are `lumen_provider::approval_rules`.

use std::path::Path;
use std::sync::Arc;

use lumen_provider::ApprovalHook;
#[cfg(test)]
pub(crate) use lumen_provider::approval_rules::wrap;
pub(crate) use lumen_provider::approval_rules::{
    bound_to, forget, list, stale_reason, wrap_noting,
};

impl crate::State {
    /// `approval` with the saved rules of `cwd` in front, for a built-in agent that asks.
    /// Other agents keep their own rules.
    pub(crate) fn with_saved_rules(
        &self,
        approval: Option<ApprovalHook>,
        provider: &str,
        cwd: &Path,
    ) -> Option<ApprovalHook> {
        if self.chat.approval_mode != crate::approvals::ApprovalMode::Ask
            || lumen_provider::provider_traits(provider).external_agent
        {
            return approval;
        }
        let label = crate::i18n::tr("chat_agents.approval.always_command");
        let gate = Arc::clone(&self.chat.approval.gate);
        approval.map(|ask| {
            wrap_noting(
                ask,
                self.host.data_dir.clone(),
                cwd,
                label,
                move |request, folder| {
                    gate.note_auto(None, Some(folder.to_path_buf()), request, "saved_rule");
                },
            )
        })
    }
}
