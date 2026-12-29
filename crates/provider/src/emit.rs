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

/// The refusal of a one-shot agent CLI turn that nobody can answer. The app translates it
/// (`err.provider.own_tools`).
pub(crate) fn unapprovable(who: &str) -> ProviderError {
    ProviderError::Other(format!(
        "{who} runs its own tools and cannot ask for approval per call. \
         Set approvals to auto, switch to Plan mode, or use Lumen Native"
    ))
}
