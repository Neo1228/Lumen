mod error;
mod event;
mod model;
mod request;
mod session;
pub use error::{Failure, FailureCause, ProviderError};
pub use event::{
    ApprovalPreview, ChangeKind, ChangeKindLine, ChatEvent, ChatMessage, FileChange, FileContent,
    FullDiff, ImageAttachment, PreviewFile, PreviewHunk, PreviewLine, ResponseHeaders,
    ToolActivity, ToolKind, Unseen, UnseenSide, UnseenWhy,
};
pub use model::{Effort, HarnessMode, ModelSpec, Role};
pub use request::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest,
    ChatRequest, DiagnosticsHook, PostEditError, QuestionAnswer, QuestionOption, Reach, SecretAsk,
    SecretSlot, SubagentRef, TokenBudget, Withdrawal, auto_approve_hook, deny_all_hook,
};
pub use session::AgentSession;

use std::path::PathBuf;

use std::sync::Arc;

use std::sync::atomic::{AtomicBool, Ordering};

use std::time::Duration;

use lumen_common::ToolStatus;

use serde::{Deserialize, Serialize};

use thiserror::Error;

use crate::agentproto::hosted::HostLink;

impl Eq for FullDiff {}

#[cfg(test)]
mod failure_tests {
    use super::*;

    fn cause(text: &str) -> FailureCause {
        Failure::from_text(text).cause
    }

    #[test]
    fn digits_and_crash_reports_are_not_rate_limits() {
        assert_eq!(
            cause("API error: HTTP 500: boom, request id req_8429f"),
            FailureCause::Server
        );
        assert_eq!(cause("job 4290 failed"), FailureCause::Other);
        let crash = ProviderError::Other("Codex exited unexpectedly: rate limit table".to_string());
        assert_eq!(Failure::from(&crash).cause, FailureCause::Other);
    }

    #[test]
    fn each_cause_is_read_from_its_status_or_the_adapters_own_text() {
        assert_eq!(cause("API error: HTTP 429: slow"), FailureCause::RateLimit);
        assert_eq!(cause("rate limit reached"), FailureCause::RateLimit);
        assert_eq!(cause("usage_limit_reached"), FailureCause::UsageLimit);
        assert_eq!(cause("API error: HTTP 402: x"), FailureCause::UsageLimit);
        assert_eq!(cause("HTTP 401: no"), FailureCause::Auth);
        assert_eq!(cause("Request cancelled"), FailureCause::Cancelled);
        let spent = ProviderError::Status {
            status: 429,
            message: "insufficient_quota".to_string(),
            retry_after: None,
        };
        let spent = Failure::from(&spent);
        assert_eq!(
            (spent.cause, spent.status),
            (FailureCause::UsageLimit, Some(429))
        );
    }

    #[test]
    fn every_harness_names_its_edit_tools() {
        for name in [
            "write_file",
            "edit",
            "Edit",
            "Write",
            "MultiEdit",
            "file_change",
        ] {
            assert_eq!(ToolKind::of(name), ToolKind::Edit, "{name}");
        }
        assert_eq!(ToolKind::of("Read"), ToolKind::Other);
    }
}
