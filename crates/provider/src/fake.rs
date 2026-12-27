//! In-process fake provider responders for hermetic tests (no sockets, no network).

use std::collections::HashMap;
use std::sync::Arc;

use crate::types::{ChatEvent, ChatRequest, ProviderError};

/// A scripted provider: it receives the request and emits events through the sink.
pub type Responder = Arc<dyn Fn(&ChatRequest, &mut dyn FnMut(ChatEvent)) + Send + Sync>;

/// The responders of one registry. Kept per registry, so two hosts (or two tests) that script
/// the same model name never answer for each other.
#[derive(Default)]
pub(crate) struct Fakes(HashMap<(String, String), Responder>);

impl Fakes {
    /// Register `responder` for `(provider, model)`. A later registration replaces it.
    pub(crate) fn install(&mut self, provider: &str, model: &str, responder: Responder) {
        self.0
            .insert((provider.to_owned(), model.to_owned()), responder);
    }

    /// Run the fake responder for this request, if one was installed.
    pub(crate) fn dispatch(
        &self,
        request: &ChatRequest,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Option<Result<(), ProviderError>> {
        let key = (request.provider.clone(), request.model.clone());
        dispatch(self.0.get(&key)?, request, emit)
    }
}

fn dispatch(
    responder: &Responder,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Option<Result<(), ProviderError>> {
    if request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
        emit(ChatEvent::Error("cancelled".into()));
        return Some(Err(ProviderError::Cancelled));
    }
    let mut failed = None;
    let mut sink = |event: ChatEvent| {
        if let ChatEvent::Error(message) = &event
            && failed.is_none()
        {
            failed = Some(message.message.clone());
        }
        emit(event);
    };
    responder(request, &mut sink);
    match failed {
        Some(message) => Some(Err(ProviderError::Api(message))),
        None => Some(Ok(())),
    }
}
