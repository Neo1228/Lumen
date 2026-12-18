//! In-process fake provider responders for hermetic tests (no sockets, no network).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::types::{ChatEvent, ChatRequest, ProviderError};

/// A scripted provider: it receives the request and emits events through the sink.
pub type Responder = Arc<dyn Fn(&ChatRequest, &mut dyn FnMut(ChatEvent)) + Send + Sync>;

static RESPONDERS: LazyLock<Mutex<HashMap<String, Responder>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn registry() -> &'static Mutex<HashMap<String, Responder>> {
    &RESPONDERS
}

fn key(provider: &str, model: &str) -> String {
    format!("{provider}\u{0}{model}")
}

/// Register `responder` for `(provider, model)`. A later registration replaces it.
pub(crate) fn install(provider: &str, model: &str, responder: Responder) {
    if let Ok(mut map) = registry().lock() {
        map.insert(key(provider, model), responder);
    }
}

/// Run the fake responder for this request, if one was installed.
pub(crate) fn dispatch(
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Option<Result<(), ProviderError>> {
    let responder = registry()
        .lock()
        .ok()
        .and_then(|map| map.get(&key(&request.provider, &request.model)).cloned())?;
    if request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
        emit(ChatEvent::Error("cancelled".to_string()));
        return Some(Err(ProviderError::Cancelled));
    }
    let mut failed = None;
    let mut sink = |event: ChatEvent| {
        if let ChatEvent::Error(message) = &event
            && failed.is_none()
        {
            failed = Some(message.clone());
        }
        emit(event);
    };
    responder(request, &mut sink);
    match failed {
        Some(message) => Some(Err(ProviderError::Api(message))),
        None => Some(Ok(())),
    }
}
