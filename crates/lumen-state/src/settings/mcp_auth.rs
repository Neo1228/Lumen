//! Sign-in for HTTP MCP servers: which ones ask for it, the browser round trip, and the token
//! every agent then sends. The flow is OAuth 2.1 with discovery and dynamic registration
//! ([`lumen_bots::tool_oauth`]); tokens stay in an owner-only file in the data directory.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use lumen_bots::tool_oauth;
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::timeutil::now_secs;
use lumen_integrations::oauth::{Loopback, Pkce};

use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::Arg;

/// How long the browser sign-in may take.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Where one server stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum McpAuth {
    /// Nothing to sign in to, or not asked yet.
    #[default]
    NotNeeded,
    /// The server refused the handshake and offers a browser sign-in.
    NeedsSignIn,
    /// The server refused the handshake and only takes a key in a header.
    NeedsKey,
    /// Waiting for the browser.
    SigningIn,
    SignedIn,
    /// The last sign-in failed, with the reason.
    Failed(String),
}

enum Event {
    Open(String),
    Done(Result<(), String>),
}

/// Whether a sign-in was cancelled or keeps its token: whichever comes first holds, so a
/// cancelled one never leaves a token behind.
#[derive(Debug, Default)]
pub(crate) struct Outcome(AtomicU8);

impl Outcome {
    const OPEN: u8 = 0;
    const CANCELLED: u8 = 1;
    const KEPT: u8 = 2;

    fn settle(&self, end: u8) -> bool {
        self.0
            .compare_exchange(Self::OPEN, end, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == Self::CANCELLED
    }
}

/// What opens the sign-in page; `false` when nothing was started. Tests open none.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Browser(pub(crate) fn(&str) -> bool);

impl Default for Browser {
    fn default() -> Self {
        if cfg!(any(test, feature = "test-support")) {
            Self(|_| true)
        } else {
            Self(crate::os::open_in_browser)
        }
    }
}

#[derive(Debug)]
struct McpSignIn {
    name: String,
    outcome: Arc<Outcome>,
    events: Receiver<Event>,
}

impl std::fmt::Debug for Event {
    /// The authorization URL carries the state token.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Open(_) => "Open",
            Self::Done(_) => "Done",
        })
    }
}

#[derive(Debug, Default)]
pub(crate) struct McpAuthState {
    status: BTreeMap<String, McpAuth>,
    probe: Option<Job<Vec<(String, McpAuth)>>>,
    sign_in: Option<McpSignIn>,
    /// Authorization pages opened this run (tests read them).
    opened: Vec<String>,
    pub(crate) browser: Browser,
}

/// Make every MCP connection send the stored token of its server, refreshed when due. Called on
/// provider worker threads only.
pub(crate) fn install_token_source(data_dir: PathBuf) {
    lumen_provider::set_mcp_bearer_source(Arc::new(move |url: &str| {
        let now = now_secs();
        tool_oauth::usable_token(&data_dir, url, now)
            .or_else(|| {
                tool_oauth::load_records(&data_dir)
                    .contains_key(url)
                    .then(|| tool_oauth::refresh_record(&data_dir, url, now, false).ok())
                    .flatten()
            })
            .map(|record| record.access_token)
            .filter(|token| !token.is_empty())
    }));
}

fn probe(url: &str) -> McpAuth {
    match tool_oauth::requires_sign_in(url) {
        Ok(false) | Err(_) => McpAuth::NotNeeded,
        Ok(true) => match tool_oauth::discover(url) {
            Ok(_) => McpAuth::NeedsSignIn,
            Err(reason) if tool_oauth::is_refusal(&reason) => McpAuth::Failed(reason),
            Err(_) => McpAuth::NeedsKey,
        },
    }
}

impl State {
    /// The sign-in state of server `name`.
    #[must_use]
    pub fn mcp_auth(&self, name: &str) -> McpAuth {
        self.app
            .settings_ui
            .mcp
            .auth
            .status
            .get(name)
            .cloned()
            .unwrap_or_default()
    }

    /// Re-read stored sign-ins and ask the other HTTP servers whether they want one.
    pub(crate) fn mcp_auth_refresh(&mut self) {
        // Test builds must not call whatever address a test typed.
        // Scenes are fixed pictures: they ask no server.
        if cfg!(not(any(test, feature = "test-support"))) && !self.host.scene_fixed {
            self.mcp_auth_probe();
        }
    }

    pub(crate) fn mcp_auth_probe(&mut self) {
        let records = tool_oauth::load_records(&self.host.data_dir);
        let mut ask = Vec::new();
        let auth = &mut self.app.settings_ui.mcp.auth;
        let signing = auth.sign_in.as_ref().map(|sign_in| sign_in.name.clone());
        for (name, url, has_key) in self.mcp_http_servers() {
            let status = &mut self.app.settings_ui.mcp.auth.status;
            if signing.as_deref() == Some(name.as_str()) {
                continue;
            }
            if records.contains_key(&url) {
                status.insert(name, McpAuth::SignedIn);
            } else if has_key {
                status.insert(name, McpAuth::NotNeeded);
            } else {
                ask.push((name, url));
            }
        }
        if !ask.is_empty() && self.app.settings_ui.mcp.auth.probe.is_none() {
            self.app.settings_ui.mcp.auth.probe = Some(Job::spawn(move || {
                ask.into_iter()
                    .map(|(name, url)| {
                        let status = probe(&url);
                        (name, status)
                    })
                    .collect()
            }));
        }
    }

    /// Open the browser sign-in of server `name`; the answer arrives on a later tick.
    pub fn mcp_sign_in(&mut self, name: &str) {
        let Some((_, url, _)) = self
            .mcp_http_servers()
            .into_iter()
            .find(|(server, ..)| server == name)
        else {
            return;
        };
        self.mcp_sign_in_cancel();
        let listener = match Loopback::bind() {
            Ok(listener) => listener,
            Err(err) => return self.mcp_auth_failed(name, &err.to_string()),
        };
        let outcome = Arc::new(Outcome::default());
        let settled = Arc::clone(&outcome);
        // Unbounded: two events, the sign-in page and the outcome.
        let (send, events) = std::sync::mpsc::channel();
        let data_dir = self.host.data_dir.clone();
        std::thread::spawn(move || {
            let redirect = listener.redirect_uri();
            let token = Pkce::generate().challenge;
            let result = tool_oauth::begin(&url, &redirect, &token).and_then(|session| {
                let _ = send.send(Event::Open(session.authorize_url.clone()));
                let issuer = session.expected_issuer();
                let callback = listener
                    .wait_from(&token, Some(&issuer), SIGN_IN_TIMEOUT, &|| {
                        settled.is_cancelled()
                    })
                    .map_err(|err| err.to_string())?;
                let record = tool_oauth::finish(&session, &url, &callback.code, now_secs())?;
                if !settled.settle(Outcome::KEPT) {
                    return Err("sign-in cancelled".to_owned());
                }
                tool_oauth::save_record(&data_dir, &record).map(|_| ())
            });
            let _ = send.send(Event::Done(result));
        });
        let auth = &mut self.app.settings_ui.mcp.auth;
        auth.status.insert(name.to_owned(), McpAuth::SigningIn);
        auth.sign_in = Some(McpSignIn {
            name: name.to_owned(),
            outcome,
            events,
        });
    }

    /// Give up the sign-in. One whose token is already being kept ends as signed in instead.
    pub fn mcp_sign_in_cancel(&mut self) {
        let auth = &mut self.app.settings_ui.mcp.auth;
        if let Some(sign_in) = auth
            .sign_in
            .take_if(|sign_in| sign_in.outcome.settle(Outcome::CANCELLED))
        {
            auth.status.insert(sign_in.name, McpAuth::NeedsSignIn);
        }
    }

    /// Forget the stored token of server `name`.
    pub fn mcp_sign_out(&mut self, name: &str) {
        let Some((_, url, _)) = self
            .mcp_http_servers()
            .into_iter()
            .find(|(server, ..)| server == name)
        else {
            return;
        };
        match tool_oauth::forget(&self.host.data_dir, &url) {
            Ok(()) => {
                self.app
                    .settings_ui
                    .mcp
                    .auth
                    .status
                    .insert(name.to_owned(), McpAuth::NeedsSignIn);
            }
            Err(err) => self.mcp_auth_failed(name, &err),
        }
    }

    fn mcp_auth_failed(&mut self, name: &str, reason: &str) {
        let reason = lumen_i18n::error_text::localize(reason);
        self.status = StatusMessage::error(lumen_i18n::tr_args(
            "chat_agents.mcp.sign_in_failed",
            &[("name", Arg::Str(name)), ("reason", Arg::Str(&reason))],
        ));
        self.app
            .settings_ui
            .mcp
            .auth
            .status
            .insert(name.to_owned(), McpAuth::Failed(reason));
    }

    pub(crate) fn mcp_auth_pending(&self) -> bool {
        let auth = &self.app.settings_ui.mcp.auth;
        auth.probe.is_some() || auth.sign_in.is_some()
    }

    /// Collect probe answers and the browser round trip. `true` when the screen changed.
    pub(crate) fn poll_mcp_auth(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = &self.app.settings_ui.mcp.auth.probe {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(answers) => {
                    let auth = &mut self.app.settings_ui.mcp.auth;
                    auth.probe = None;
                    for (name, status) in answers {
                        if auth.sign_in.as_ref().is_none_or(|s| s.name != name) {
                            auth.status.insert(name, status);
                        }
                    }
                    changed = true;
                }
                JobPoll::Lost => self.app.settings_ui.mcp.auth.probe = None,
            }
        }
        while let Some(sign_in) = &self.app.settings_ui.mcp.auth.sign_in {
            let name = sign_in.name.clone();
            match sign_in.events.try_recv() {
                Ok(Event::Open(url)) => {
                    let auth = &mut self.app.settings_ui.mcp.auth;
                    auth.opened.push(url.clone());
                    if !(auth.browser.0)(&url) {
                        self.mcp_sign_in_cancel();
                        self.mcp_auth_failed(&name, &lumen_i18n::tr("chat_agents.mcp.no_browser"));
                    }
                    changed = true;
                }
                Ok(Event::Done(Ok(()))) => {
                    let auth = &mut self.app.settings_ui.mcp.auth;
                    auth.sign_in = None;
                    auth.status.insert(name.clone(), McpAuth::SignedIn);
                    self.status = StatusMessage::success(lumen_i18n::tr_args(
                        "chat_agents.mcp.signed_in_to",
                        &[("name", Arg::Str(&name))],
                    ));
                    changed = true;
                }
                Ok(Event::Done(Err(reason))) => {
                    self.app.settings_ui.mcp.auth.sign_in = None;
                    self.mcp_auth_failed(&name, &reason);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.app.settings_ui.mcp.auth.sign_in = None;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Fixed sign-in states for the listed servers, one of each kind.
    pub(crate) fn mcp_auth_scene(&mut self) {
        let states = [
            McpAuth::NeedsSignIn,
            McpAuth::SignedIn,
            McpAuth::NeedsKey,
            McpAuth::SigningIn,
        ];
        let mcp = &mut self.app.settings_ui.mcp;
        let enabled = mcp.entries.iter().filter(|entry| entry.enabled);
        for (entry, state) in enabled.zip(states) {
            mcp.auth.status.insert(entry.name.clone(), state);
        }
    }

    /// Alive while the worker of the running sign-in is.
    #[cfg(test)]
    pub(crate) fn mcp_sign_in_worker(&self) -> Option<std::sync::Weak<Outcome>> {
        let sign_in = self.app.settings_ui.mcp.auth.sign_in.as_ref()?;
        Some(Arc::downgrade(&sign_in.outcome))
    }

    /// Authorization pages opened so far.
    #[cfg(any(test, feature = "test-support"))]
    pub fn mcp_opened_pages(&self) -> &[String] {
        &self.app.settings_ui.mcp.auth.opened
    }
}
