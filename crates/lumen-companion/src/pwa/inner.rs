//! State shared by the accept loop, connection threads and every [`super::CompanionServer`] handle.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Instant, SystemTime};

use lumen_common::secrets::SecretStore;

use super::auth::PairFailures;
use super::store::{ActionLog, Devices};
use super::tls::{TlsContext, TlsMode};
use super::types::CompanionConfig;

#[derive(Debug)]
pub(crate) struct Inner {
    pub config: CompanionConfig,
    /// Tailnet logins allowed through `tailscale serve`; empty checks nothing.
    pub tailnet_logins: Vec<String>,
    pub tls: TlsContext,
    pub stop: AtomicBool,
    /// Live [`super::CompanionServer`] handles; the last drop stops the server.
    pub handles: AtomicUsize,
    pub connections: AtomicUsize,
    /// The single-use pairing code; `None` once a device consumed it.
    pub pairing: Mutex<Option<String>>,
    /// What the pairing QR code carries instead of the typed code; used up together with it.
    pub pairing_secret: String,
    /// When the pairing code was issued; it expires [`super::auth::pairing::PAIRING_TTL`] later.
    pub pairing_issued: Mutex<Instant>,
    /// The same moment on the wall clock, which also counts the time the computer sleeps.
    pub pairing_issued_wall: Mutex<SystemTime>,
    pub pair_failures: Mutex<PairFailures>,
    pub devices: Devices,
    /// Holds the "a server is running" marker of the data directory until `stop`.
    pub running: Mutex<Option<std::fs::File>>,
    pub actions: ActionLog,
    /// Holds the certificate renewal thread; dropping the sender ends it.
    pub renewal: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    /// Per-link request counters for unlisted shares `(/s/<id>/<token>)`.
    pub share_hits: Mutex<HashMap<String, (Instant, u32)>>,
    pub join: Mutex<Option<JoinHandle<()>>>,
    /// The app's credential store, opened on first use: opening probes the OS tool.
    secrets: OnceLock<SecretStore>,
}

impl Inner {
    pub(crate) fn new(config: CompanionConfig, pairing_code: String) -> Result<Self, String> {
        let tls = TlsContext::resolve(&config)?;
        let devices = Devices::load(&config.data_dir);
        let actions = ActionLog::load(&config.data_dir);
        Ok(Self {
            config,
            tailnet_logins: Vec::new(),
            tls,
            stop: AtomicBool::new(false),
            handles: AtomicUsize::new(1),
            connections: AtomicUsize::new(0),
            pairing: Mutex::new(Some(pairing_code)),
            pairing_secret: super::auth::token::pairing_secret(),
            pairing_issued: Mutex::new(Instant::now()),
            pairing_issued_wall: Mutex::new(SystemTime::now()),
            pair_failures: Mutex::new(PairFailures::new(Instant::now())),
            devices,
            running: Mutex::new(None),
            actions,
            renewal: Mutex::new(None),
            share_hits: Mutex::new(HashMap::new()),
            join: Mutex::new(None),
            secrets: OnceLock::new(),
        })
    }

    pub(crate) fn secrets(&self) -> &SecretStore {
        self.secrets
            .get_or_init(|| SecretStore::open(&self.config.data_dir))
    }

    /// Should the device cookie answering this request be `Secure`? Yes behind a declared
    /// TLS-terminating proxy, and whenever the proxy says the client spoke HTTPS. A forged
    /// `X-Forwarded-Proto` only makes the cookie stricter, never weaker.
    pub(crate) fn cookies_secure(&self, headers: &super::http::Headers) -> bool {
        self.config.tls_proxy
            || self.tls.mode == TlsMode::Https
            || headers
                .first(super::http::Header::ForwardedProto)
                .and_then(|value| value.split(',').next())
                .is_some_and(|scheme| scheme.trim().eq_ignore_ascii_case("https"))
    }

    /// Whether what a phone sends is unreadable on the way: TLS here or at a declared proxy, or
    /// a listener only this computer reaches.
    pub(crate) fn private_channel(&self) -> bool {
        self.config.tls_proxy
            || self.tls.mode == TlsMode::Https
            || crate::companion::is_loopback(&self.config.bind)
    }

    /// HTTP Basic is offered only on loopback, or after the explicit `--insecure-http` opt-in.
    /// Everywhere else a network observer could replay the password, so browsers get no Basic challenge.
    pub(crate) fn basic_auth_allowed(&self) -> bool {
        self.config.insecure_http || crate::companion::is_loopback(&self.config.bind)
    }
}
