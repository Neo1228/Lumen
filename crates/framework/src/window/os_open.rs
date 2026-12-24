//! Files and links the system hands a running app. macOS sends "Open With", Dock drops and
//! custom-scheme links as Apple events, never as arguments, and winit does not surface them.
//! `fmv-macos-events` receives them behind a safe main-thread API and leaves winit's
//! application delegate alone. Other platforms pass them on the command line.

use winit::event_loop::EventLoopProxy;

use super::UserEvent;
use crate::OpenRequest;

/// What the system asked for.
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "Apple events arrive only on macOS")
)]
pub(super) enum SystemRequest {
    Open(OpenRequest),
    /// The Dock or a logout asks the app to quit.
    Quit,
}

/// The registered handlers; hold it until the event loop returns.
pub(super) struct SystemRequests {
    #[cfg(target_os = "macos")]
    events: Option<(fmv_macos_events::Registration, fmv_macos_events::Inbox)>,
}

#[cfg(target_os = "macos")]
impl SystemRequests {
    /// Register the handlers. Call on the main thread before the loop runs, so the request
    /// that launched the app is caught too; `wanted` is false for an app that takes none.
    pub(super) fn install(wanted: bool, proxy: &EventLoopProxy<UserEvent>) -> Self {
        let events = wanted.then(|| {
            let (registration, inbox) = fmv_macos_events::Registration::install();
            let proxy = proxy.clone();
            inbox.set_wake(move || {
                let _ = proxy.send_event(UserEvent::SystemRequest);
            });
            (registration, inbox)
        });
        Self { events }
    }

    /// The requests received since the last call.
    pub(super) fn take(&self) -> Vec<SystemRequest> {
        use fmv_macos_events::Event;
        let Some((_, inbox)) = &self.events else {
            return Vec::new();
        };
        inbox
            .drain()
            .into_iter()
            .filter_map(|event| match event {
                Event::Open(paths) => Some(SystemRequest::Open(OpenRequest::Files(paths))),
                Event::Url(url) => Some(SystemRequest::Open(OpenRequest::Url(url))),
                Event::Quit => Some(SystemRequest::Quit),
                // Kinds a later version of the adapter adds.
                _ => None,
            })
            .collect()
    }
}

#[cfg(not(target_os = "macos"))]
impl SystemRequests {
    pub(super) fn install(_wanted: bool, _proxy: &EventLoopProxy<UserEvent>) -> Self {
        Self {}
    }

    #[allow(
        clippy::unused_self,
        reason = "the macOS implementation reads its inbox"
    )]
    pub(super) fn take(&self) -> Vec<SystemRequest> {
        Vec::new()
    }
}
