//! Event-sink helpers shared by every adapter: report a failure once, then return it.

use std::sync::atomic::Ordering;

use crate::types::{ChatEvent, ChatRequest, Failure, ProviderError};

const CANCELLED_MESSAGE: &str = "Request cancelled";

/// Emit `err` as an error event and hand it back as `Err`.
pub(crate) fn fail<T>(
    emit: &mut dyn FnMut(ChatEvent),
    err: ProviderError,
) -> Result<T, ProviderError> {
    emit(ChatEvent::Error(Failure::from(&err)));
    Err(err)
}

/// Emit the cancellation event and return [`ProviderError::Cancelled`].
pub(crate) fn cancelled<T>(emit: &mut dyn FnMut(ChatEvent)) -> Result<T, ProviderError> {
    emit(ChatEvent::Error(CANCELLED_MESSAGE.into()));
    Err(ProviderError::Cancelled)
}

pub(crate) fn is_cancelled(request: &ChatRequest) -> bool {
    request.cancel.load(Ordering::Relaxed)
}

pub(crate) fn check_cancel(
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if is_cancelled(request) {
        return cancelled(emit);
    }
    Ok(())
}

/// Message shown when a request ends by cancellation without a better buffered error.
pub(crate) fn cancelled_message() -> String {
    CANCELLED_MESSAGE.to_string()
}

/// External agent CLIs (Claude Code, Codex) run their own tools inside their own process: Lumen cannot
/// put an approval prompt in front of each call. A request that carries an approval hook (approvals set
/// to Ask or Deny) would silently run unprompted, so it is refused. No hook (approvals Auto) or Plan
/// mode (read-only) is fine.
pub(crate) fn refuse_unapprovable(request: &ChatRequest, who: &str) -> Result<(), ProviderError> {
    if request.approval.is_some() && request.mode != crate::types::HarnessMode::Plan {
        return Err(ProviderError::Other(format!(
            "{who} runs its own tools and cannot ask for approval per call. \
             Set approvals to auto, switch to Plan mode, or use Lumen Native"
        )));
    }
    Ok(())
}
