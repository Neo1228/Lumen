//! `lumen serve`: the headless daemon.
//!
//! One process that owns what the desktop app owns while nobody sits at it: a [`State`] ticking
//! with external polling on (the CLI queue, companion approvals, scheduled automations) and the
//! companion HTTP server in front of it. A paired phone or browser reads `companion-state.json`,
//! sends replies and approvals through the same queue files the desktop consumes, and the agent
//! runs here.
//!
//! Secure by default: loopback only, device pairing with a one-time code, approvals set to `ask`
//! (a paired device answers them). A non-loopback bind serves HTTPS with a local CA; plain HTTP
//! needs the explicit `--insecure-http` opt-in. A loopback TLS proxy (`--tls-proxy`,
//! docs/architecture/companion-tls.md) or an SSH tunnel also work.
//!
//! The daemon is a full writer of the data directory, like the desktop app: it publishes
//! `companion-state.json` and saves settings, so `--approvals` is stored like `/approvals` is.
//! Run it instead of the desktop app on the same data directory, not next to it.
//!
//! Only one daemon per data directory: an advisory lock on `serve.lock` is held for the life of
//! the process. Stop it with Enter (when started from a terminal) or by terminating the process;
//! the session store is written continuously, so a kill loses at most the debounce window.

use crate::error::CliError;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, IsTerminal, Write};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use lumen_companion::companion::{Tailnet, TailnetServe, is_loopback};
use lumen_companion::pwa::{self, CompanionConfig, DEFAULT_BIND};
use lumen_state::{ApprovalMode, State};

use super::{invalid_argument, spec};

const TICK: Duration = Duration::from_millis(50);

/// What `lumen serve` was asked to do.
#[derive(Debug)]
pub(super) struct ServeOptions {
    pub(super) bind: String,
    pub(super) workspace: PathBuf,
    pub(super) insecure_http: bool,
    pub(super) tls_proxy: bool,
    pub(super) approvals: ApprovalMode,
    pub(super) json_out: bool,
    pub(super) no_pairing: bool,
    pub(super) tailscale: bool,
    /// Answer every tailnet account through Serve, not only this computer's owner.
    pub(super) any_tailnet_user: bool,
}

/// Parse the arguments after `serve` (usage errors have the `invalid_argument` code, exit 2).
pub(super) fn parse(args: &[String]) -> Result<ServeOptions, CliError> {
    let Some((command, _)) = spec::find(&["serve".to_owned()]) else {
        return Err("internal: the serve command is missing from the command table".into());
    };
    let parsed = spec::parse(command, args)?;
    if let Some(extra) = parsed.positionals.first() {
        return Err(invalid_argument(format!(
            "serve takes no arguments, got '{extra}'"
        )));
    }
    let mut bind = parsed.value("--bind").unwrap_or(DEFAULT_BIND).to_owned();
    if let Some(port) = parsed.value("--port") {
        port.parse::<u16>()
            .map_err(|_| invalid_argument("--port expects a number from 0 to 65535"))?;
        bind = format!("127.0.0.1:{port}");
    }
    if bind.to_socket_addrs().is_err() {
        return Err(invalid_argument(format!(
            "invalid --bind address '{bind}', expected host:port"
        )));
    }
    let insecure_http = parsed.has("--insecure-http");
    let tailscale = parsed.has("--tailscale");
    let any_tailnet_user = parsed.has("--any-tailnet-user");
    if any_tailnet_user && !tailscale {
        return Err(invalid_argument(
            "--any-tailnet-user only applies to --tailscale",
        ));
    }
    if tailscale && (!is_loopback(&bind) || insecure_http) {
        return Err(invalid_argument(
            "--tailscale publishes the loopback listener; drop --insecure-http and keep a 127.0.0.1 --bind",
        ));
    }
    // tailscaled terminates TLS in front of the loopback listener.
    let tls_proxy = parsed.has("--tls-proxy") || tailscale;
    if !is_loopback(&bind) && tls_proxy && !insecure_http {
        return Err(invalid_argument(format!(
            "refusing to serve plain HTTP on {bind} behind --tls-proxy without --insecure-http: a proxy \
             on another machine reaches this listener unencrypted. Keep {DEFAULT_BIND} with --tls-proxy, \
             or drop --tls-proxy to let the companion serve HTTPS itself"
        )));
    }
    let approvals = match parsed.value("--approvals").unwrap_or("ask") {
        "ask" => ApprovalMode::Ask,
        "auto" => ApprovalMode::Auto,
        "deny" => ApprovalMode::Deny,
        other => {
            return Err(invalid_argument(format!(
                "--approvals expects ask, auto or deny, got '{other}'"
            )));
        }
    };
    let workspace = match parsed.value("--workspace") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir().map_err(|err| format!("no working directory: {err}"))?,
    };
    if !workspace.is_dir() {
        return Err(format!("workspace is not a directory: {}", workspace.display()).into());
    }
    Ok(ServeOptions {
        bind,
        workspace: lumen_core::paths::canonicalize(&workspace).unwrap_or(workspace),
        insecure_http,
        tls_proxy,
        approvals,
        json_out: parsed.has("--json"),
        no_pairing: parsed.has("--no-pairing"),
        tailscale,
        any_tailnet_user,
    })
}

/// Entry point: parse, take the single-instance lock, serve until stopped.
pub(super) fn run_serve(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let options = parse(args)?;
    let data_dir = data_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(lumen_state::default_data_dir);
    lumen_platform::logging::init(&data_dir);
    lumen_platform::logging::startup_mark("serve_start");
    crate::log_trust_override();
    let _lock = lock_instance(&data_dir)?;
    // The desktop app and the daemon share one data directory: refuse to run both.
    let _desktop = match crate::open::acquire_desktop_lock(&data_dir) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            return Err(CliError::already_running(
                "the Lumen desktop app already runs for this data directory",
            ));
        }
        Err(err) => return Err(CliError::coded("io", err)),
    };
    let mut state = State::headless(data_dir.clone(), lumen_state::HeadlessRun::Agents);
    state.start_headless_control_endpoint();
    // SIGINT, SIGTERM and SIGHUP stop the loop like a line on stdin, so launchd and systemd
    // stops unwind normally: the state flushes and the endpoint files are removed.
    lumen_core::shutdown::install();
    lumen_core::scratch::sweep_in_background();
    let stop = lumen_core::shutdown::flag();
    let interactive = std::io::stdin().is_terminal();
    if interactive {
        let stop = Arc::clone(&stop);
        // Detached on purpose: it ends with the process, or with the first line.
        let _watcher = std::thread::Builder::new()
            .name("lumen-serve-stdin".to_owned())
            .spawn(move || {
                let mut line = String::new();
                let _ = std::io::stdin().lock().read_line(&mut line);
                stop.store(true, Ordering::Release);
            });
    }
    let (ready, _ignored) = mpsc::channel();
    let mut out = std::io::stdout();
    lumen_platform::logging::event("info", "serve_starting", &[("bind", &options.bind)]);
    let outcome = serve(
        &mut state,
        &options,
        &data_dir,
        &mut out,
        &stop,
        interactive,
        &ready,
    );
    match &outcome {
        Ok(()) => lumen_platform::logging::event("info", "serve_stopped", &[]),
        Err(err) => {
            lumen_platform::logging::event("error", "serve_failed", &[("reason", err.as_str())])
        }
    }
    outcome?;
    Ok(0)
}

/// Hold an exclusive advisory lock on `<data dir>/serve.lock`; the returned file keeps it.
pub(super) fn lock_instance(data_dir: &Path) -> Result<File, CliError> {
    lumen_core::fsutil::ensure_private_dir(data_dir)
        .map_err(|err| format!("cannot create {}: {err}", data_dir.display()))?;
    let path = data_dir.join("serve.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|err| format!("cannot open {}: {err}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(CliError::already_running(format!(
            "another `lumen serve` already runs on {} (lock held on serve.lock)",
            data_dir.display()
        ))),
        Err(fs::TryLockError::Error(err)) => {
            Err(format!("cannot lock {}: {err}", path.display()).into())
        }
    }
}

/// Start the companion server, print the banner and tick `state` until `stop` is set.
/// `ready` receives the bound address and the pairing code once the server listens.
pub(super) fn serve(
    state: &mut State,
    options: &ServeOptions,
    data_dir: &Path,
    out: &mut impl Write,
    stop: &AtomicBool,
    press_enter: bool,
    ready: &Sender<(SocketAddr, String)>,
) -> Result<(), CliError> {
    state.set_external_polling(true);
    state.set_approval_mode(options.approvals);
    state.serve_workspace(options.workspace.clone());
    // Asked first: the server starts with the account check, and nothing starts when a step
    // of the tailnet setup is missing.
    let checked = options.tailscale.then(Tailnet::check).transpose()?;
    let logins = checked
        .as_ref()
        .map(|checked| checked.logins(options.any_tailnet_user))
        .unwrap_or_default();
    let server = pwa::start_for_tailnet(
        CompanionConfig {
            bind: options.bind.clone(),
            data_dir: data_dir.to_path_buf(),
            workspace: options.workspace.clone(),
            insecure_http: options.insecure_http,
            tls_proxy: options.tls_proxy,
        },
        logins,
    )?;
    let tailnet = match &checked {
        Some(checked) => match checked.serve(server.addr().port()) {
            Ok(tailnet) => Some(tailnet),
            Err(err) => {
                server.stop();
                return Err(err.into());
            }
        },
        None => None,
    };
    let tailnet_url = tailnet.as_ref().and_then(TailnetServe::pair_url);
    let pair_url = tailnet_url.clone().unwrap_or_else(|| server.pair_url());
    // A phone can only scan an address it can reach.
    let scannable =
        tailnet_url.or_else(|| (!server.addr().ip().is_loopback()).then(|| server.pair_qr_url()));
    let banner = (|| -> std::io::Result<()> {
        if options.json_out {
            let doc = serde_json::json!({
                "workspace": options.workspace.display().to_string(),
                "listen": server.addr().to_string(),
                "pair_url": if options.no_pairing { serde_json::Value::Null } else { serde_json::json!(pair_url) },
                "pairing_code": if options.no_pairing { serde_json::Value::Null } else { serde_json::json!(server.pairing_code()) },
                "approvals": options.approvals_label(),
                "tls_fingerprint": server.tls_fingerprint(),
            });
            writeln!(out, "{doc}")?;
            return out.flush();
        }
        writeln!(out, "Lumen serving {}", options.workspace.display())?;
        writeln!(out, "Companion listening on {}", server.addr())?;
        writeln!(out, "Pair URL: {pair_url}")?;
        if let Some(checked) = &checked {
            writeln!(out, "{}", checked.access_note(options.any_tailnet_user))?;
        }
        if let Some(fingerprint) = server.tls_fingerprint() {
            writeln!(out, "TLS: local CA, SHA-256 {fingerprint}")?;
            if let Some(ca_url) = server.ca_url() {
                writeln!(out, "Local CA certificate: {ca_url}")?;
            }
        }
        if !options.no_pairing {
            // The QR carries the one-time secret; the printed URL never does.
            match scannable
                .as_deref()
                .map(|url| server.with_pairing_secret(url))
                .and_then(|url| qr_block(&url))
            {
                Some(block) => write!(out, "Scan to pair a phone:\n{block}")?,
                None => writeln!(
                    out,
                    "No QR code: only this computer can reach that address. Use --tailscale or --bind 0.0.0.0:<port>."
                )?,
            }
        }
        writeln!(out, "Pairing code: {}", server.pairing_code())?;
        writeln!(
            out,
            "The code works for {} minutes and once. Approvals: {}.",
            pwa::PAIRING_TTL_MINUTES,
            options.approvals_label()
        )?;
        if options.insecure_http {
            writeln!(
                out,
                "WARNING: plain HTTP on {}: the device token and approvals are readable by anyone on the network path.",
                server.addr()
            )?;
        }
        if options.approvals == ApprovalMode::Auto {
            writeln!(
                out,
                "WARNING: --approvals auto lets every paired device run commands and edit files without asking."
            )?;
        }
        if press_enter {
            writeln!(out, "Press Enter to stop.")?;
        } else {
            writeln!(out, "Stop with Ctrl-C or by terminating the process.")?;
        }
        out.flush()
    })();
    if let Err(err) = banner {
        server.stop();
        return Err(format!("could not write output: {err}").into());
    }
    let _ = ready.send((server.addr(), server.pairing_code().to_owned()));
    while !stop.load(Ordering::Acquire) && !lumen_core::shutdown::requested() {
        state.tick();
        std::thread::sleep(TICK);
    }
    server.stop();
    Ok(())
}

/// A QR code as half-block characters: two module rows per line, dark modules left blank on a
/// filled quiet zone, so it scans from a dark terminal.
fn qr_block(text: &str) -> Option<String> {
    const QUIET: usize = 2;
    let code = lumen_core::qr::encode(text)?;
    let side = code.size + 2 * QUIET;
    let light = |row: usize, col: usize| {
        let inside = |v: usize| (QUIET..QUIET + code.size).contains(&v);
        !(inside(row) && inside(col) && code.module(row - QUIET, col - QUIET))
    };
    let mut out = String::new();
    for row in (0..side).step_by(2) {
        for col in 0..side {
            out.push(
                match (light(row, col), row + 1 >= side || light(row + 1, col)) {
                    (true, true) => '\u{2588}',
                    (true, false) => '\u{2580}',
                    (false, true) => '\u{2584}',
                    (false, false) => ' ',
                },
            );
        }
        out.push('\n');
    }
    Some(out)
}

impl ServeOptions {
    fn approvals_label(&self) -> &'static str {
        match self.approvals {
            ApprovalMode::Auto => "auto",
            ApprovalMode::Ask => "ask",
            ApprovalMode::Deny => "deny",
        }
    }
}
