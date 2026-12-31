//! `lumen companion` command line: argument parsing and the blocking serve loop.

use std::path::{Path, PathBuf};

use crate::mdns::{self, Advertiser};
use crate::pwa::{self, DEFAULT_BIND as DEFAULT_COMPANION_BIND, TlsMode};
use crate::tailnet::{Diagnosis, diagnose};
use crate::tailscale::{self, TailscaleStatus};

/// Parsed `lumen companion` command line.
#[derive(Debug, PartialEq, Eq)]
pub enum CompanionCommand {
    Help,
    Serve {
        bind: String,
        workspace: PathBuf,
        /// The user accepted plain HTTP on a network-reachable address (`--insecure-http`).
        insecure_http: bool,
        /// TLS ends at a reverse proxy in front of this listener (`--tls-proxy`).
        tls_proxy: bool,
        /// Publish the loopback listener on the tailnet with `tailscale serve`.
        tailscale: bool,
        /// Fetch a publicly trusted certificate with `tailscale cert` and serve it directly.
        tailscale_cert: bool,
        /// Let every tailnet account through `tailscale serve`, not only this computer's owner
        /// (`--any-tailnet-user`).
        any_tailnet_user: bool,
        /// Advertise `_lumen._tcp` over mDNS while serving (off with `--no-mdns`).
        mdns: bool,
    },
}

/// Parse `lumen companion [--bind ADDR] [--workspace DIR]`; an `Err` is a usage error (exit 2).
pub fn parse_args(args: &[String]) -> Result<CompanionCommand, String> {
    let mut bind = DEFAULT_COMPANION_BIND.to_owned();
    let mut bind_given = false;
    let mut workspace = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut insecure_http = false;
    let mut tls_proxy = false;
    let mut tailscale = false;
    let mut tailscale_cert = false;
    let mut any_tailnet_user = false;
    let mut mdns_on = true;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => return Ok(CompanionCommand::Help),
            "--insecure-http" => insecure_http = true,
            "--tls-proxy" => tls_proxy = true,
            "--tailscale" => tailscale = true,
            "--tailscale-cert" => tailscale_cert = true,
            "--any-tailnet-user" => any_tailnet_user = true,
            "--no-mdns" => mdns_on = false,
            "--bind" | "-b" => {
                index += 1;
                bind = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| "--bind requires an address".to_owned())?;
                if std::net::ToSocketAddrs::to_socket_addrs(&bind).is_err() {
                    return Err(format!(
                        "invalid --bind address '{bind}', expected host:port"
                    ));
                }
                bind_given = true;
            }
            "--workspace" | "-w" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err("--workspace requires a directory".into());
                };
                workspace = PathBuf::from(value);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        index += 1;
    }
    if !workspace.is_dir() {
        return Err(format!(
            "workspace is not a directory: {}",
            workspace.display()
        ));
    }
    if tailscale && tailscale_cert {
        return Err("--tailscale and --tailscale-cert cannot be combined".into());
    }
    if any_tailnet_user && !tailscale {
        return Err("--any-tailnet-user only applies to --tailscale".into());
    }
    if tailscale {
        if !is_loopback(&bind) {
            return Err(format!(
                "--tailscale serves the loopback listener through tailscaled; use the default {DEFAULT_COMPANION_BIND} bind"
            ));
        }
        // tailscaled terminates TLS in front of the loopback listener.
        tls_proxy = true;
    }
    if tailscale_cert {
        if insecure_http || tls_proxy {
            return Err(
                "--tailscale-cert serves HTTPS itself and cannot be combined with --insecure-http or --tls-proxy"
                    .into(),
            );
        }
        if !bind_given {
            bind = format!("0.0.0.0:{}", bind_port(&bind).unwrap_or(pwa::DEFAULT_PORT));
        }
        if is_loopback(&bind) {
            return Err(format!(
                "--tailscale-cert needs a tailnet-reachable listener: bind {bind} is loopback only; use --bind 0.0.0.0:<port> or drop --bind"
            ));
        }
    }
    if !is_loopback(&bind) && tls_proxy && !insecure_http && !tailscale {
        return Err(format!(
            "refusing to serve plain HTTP on {bind} behind --tls-proxy without --insecure-http: a proxy on \
             another machine reaches this listener unencrypted. Keep the default {DEFAULT_COMPANION_BIND} with \
             --tls-proxy, or drop --tls-proxy to let the companion serve HTTPS itself"
        ));
    }
    Ok(CompanionCommand::Serve {
        bind,
        workspace,
        insecure_http,
        tls_proxy,
        tailscale,
        tailscale_cert,
        any_tailnet_user,
        mdns: mdns_on,
    })
}

fn bind_port(bind: &str) -> Option<u16> {
    bind.rsplit_once(':')
        .and_then(|(_, port)| port.parse::<u16>().ok())
}

/// Does `bind` (`host:port`) listen on the loopback interface only?
pub fn is_loopback(bind: &str) -> bool {
    let host = bind.rsplit_once(':').map_or(bind, |(host, _)| host);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// A tailnet that `tailscale serve` and `tailscale cert` can work on.
#[derive(Debug)]
pub struct Tailnet {
    bin: PathBuf,
    status: TailscaleStatus,
}

impl Tailnet {
    /// Ask the Tailscale CLI, before anything is started or changed.
    ///
    /// # Errors
    /// A step is missing; the text says which one and what to do.
    pub fn check() -> Result<Self, String> {
        let bin = tailscale::find_bin().ok_or_else(|| Diagnosis::NotInstalled.advice())?;
        let status = tailscale::probe_with(&bin);
        let found = diagnose(&status, pwa::DEFAULT_PORT);
        if found.blocks_tailnet() {
            return Err(match (&found, status.reported_error()) {
                (Diagnosis::Unreachable, Some(error)) => format!("{} ({error})", found.advice()),
                _ => found.advice(),
            });
        }
        Ok(Self { bin, status })
    }

    /// The logins the server answers through Serve: this computer's owner, unless the whole
    /// tailnet was asked for or the computer has none.
    #[must_use]
    pub fn logins(&self, any_user: bool) -> Vec<String> {
        self.status
            .self_login
            .iter()
            .filter(|_| !any_user)
            .cloned()
            .collect()
    }

    /// One line telling the user who can reach the served address.
    #[must_use]
    pub fn access_note(&self, any_user: bool) -> String {
        match self.logins(any_user).first() {
            Some(login) => format!(
                "Through Tailscale only the account {login} is answered (--any-tailnet-user allows the whole tailnet)."
            ),
            None => {
                "Every device your tailnet policy lets in can reach the pairing page.".to_owned()
            }
        }
    }

    /// Publish `port` with `tailscale serve --bg`.
    ///
    /// # Errors
    /// Port 443 serves something else, or Tailscale refuses.
    pub fn serve(&self, port: u16) -> Result<TailnetServe, String> {
        tailscale::start_serve(&self.bin, port)
            .map_err(|err| format!("tailscale serve failed: {err}"))?;
        Ok(TailnetServe {
            bin: self.bin.clone(),
            status: self.status.clone(),
            port,
        })
    }
}

/// `tailscale serve` in front of a loopback listener, turned off again on drop.
#[derive(Debug)]
pub struct TailnetServe {
    bin: PathBuf,
    status: TailscaleStatus,
    port: u16,
}

impl TailnetServe {
    /// The pairing address on the tailnet (`tailscale serve` publishes HTTPS on 443).
    #[must_use]
    pub fn pair_url(&self) -> Option<String> {
        self.status.pair_url(None, "/pair")
    }
}

impl Drop for TailnetServe {
    fn drop(&mut self) {
        let _ = tailscale::serve_off(&self.bin, self.port);
    }
}

/// What the CLI prints and cleans up around the running server.
struct ServeNotes {
    tailscale: bool,
    tailscale_cert: bool,
}

/// Run the companion command, writing its banner to `out` (the CLI passes stdout) and, when
/// serving, blocking until a line arrives on stdin.
pub fn run(
    command: CompanionCommand,
    data_dir: &Path,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    let write_failed = |err: std::io::Error| format!("could not write output: {err}");
    let (bind, workspace, insecure_http, tls_proxy, want_tailscale, want_cert, any_user, mdns_on) =
        match command {
            CompanionCommand::Help => {
                let usage = concat!(
                    "Usage: lumen companion [--bind 127.0.0.1:7341] [--workspace DIR] [--insecure-http]\n",
                    "                      [--tls-proxy] [--tailscale] [--tailscale-cert] [--no-mdns]\n",
                    "                      [--any-tailnet-user]\n",
                    "  Serves the Lumen companion web app (PWA); a network bind uses HTTPS with a local CA\n",
                    "  --insecure-http: force plain HTTP on a network address (unencrypted; explicit opt-in)\n",
                    "  --tls-proxy: an HTTPS reverse proxy in front terminates TLS; the device cookie is marked Secure\n",
                    "  --tailscale: run `tailscale serve --bg PORT` and listen on loopback behind it (MagicDNS name, trusted certificate)\n",
                    "  --tailscale-cert: fetch a certificate with `tailscale cert` into the data dir and serve it on a tailnet-reachable bind\n",
                    "  --no-mdns: do not advertise _lumen._tcp over mDNS (dns-sd on macOS, avahi-publish-service on Linux)\n",
                    "  --any-tailnet-user: with --tailscale, answer every tailnet account, not only this computer's owner\n",
                );
                out.write_all(usage.as_bytes()).map_err(write_failed)?;
                return Ok(());
            }
            CompanionCommand::Serve {
                bind,
                workspace,
                insecure_http,
                tls_proxy,
                tailscale,
                tailscale_cert,
                any_tailnet_user,
                mdns,
            } => (
                bind,
                workspace,
                insecure_http,
                tls_proxy,
                tailscale,
                tailscale_cert,
                any_tailnet_user,
                mdns,
            ),
        };

    let port = bind_port(&bind).unwrap_or(pwa::DEFAULT_PORT);
    let tailnet = if want_tailscale || want_cert {
        Some(Tailnet::check()?)
    } else {
        None
    };
    if want_cert {
        let Some((tailnet, name)) = tailnet
            .as_ref()
            .and_then(|tailnet| Some((tailnet, tailnet.status.magic_dns_name()?)))
        else {
            return Err(Diagnosis::NoMagicDns.advice());
        };
        tailscale::fetch_cert(&tailnet.bin, data_dir, name)
            .map_err(|err| format!("tailscale cert failed: {err}"))?;
    }
    let logins = tailnet
        .as_ref()
        .filter(|_| want_tailscale)
        .map(|tailnet| tailnet.logins(any_user))
        .unwrap_or_default();

    let config = pwa::CompanionConfig {
        bind,
        data_dir: data_dir.to_path_buf(),
        workspace,
        insecure_http,
        tls_proxy,
    };
    // The listener, with its account check, is up before Serve points at it.
    let server = pwa::start_for_tailnet(config, logins)?;
    let serve = match tailnet.as_ref().filter(|_| want_tailscale) {
        Some(tailnet) => Some(tailnet.serve(port)?),
        None => None,
    };
    let advertiser = start_mdns(&server, tls_proxy, mdns_on);
    let mut banner = String::new();
    push_banner(
        &mut banner,
        &server,
        &ServeNotes {
            tailscale: want_tailscale,
            tailscale_cert: want_cert,
        },
        tailnet.as_ref().map(|tailnet| &tailnet.status),
        advertiser.as_ref(),
    );
    if let Some(tailnet) = tailnet.as_ref().filter(|_| want_tailscale) {
        banner.push_str(&tailnet.access_note(any_user));
        banner.push('\n');
    }
    if let Err(err) = out.write_all(banner.as_bytes()).and_then(|()| out.flush()) {
        drop(advertiser);
        drop(serve);
        server.stop();
        return Err(write_failed(err));
    }
    wait_for_stop();
    drop(advertiser);
    server.stop();
    drop(serve);
    Ok(())
}

/// Block until a line (or end of input) arrives on stdin, or a termination signal was received.
fn wait_for_stop() {
    let (done, waiting) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        let _ = done.send(());
    });
    while !lumen_core::shutdown::requested() {
        match waiting.recv_timeout(std::time::Duration::from_millis(200)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
}

/// Advertise `_lumen._tcp` when an mDNS publisher is installed; the banner says why not.
fn start_mdns(server: &pwa::CompanionServer, tls_proxy: bool, enabled: bool) -> Option<Advertiser> {
    if !enabled {
        return None;
    }
    let (tool, program) = mdns::find_tool()?;
    let scheme = if server.tls_mode() == TlsMode::Https || tls_proxy {
        "https"
    } else {
        "http"
    };
    let record =
        mdns::ServiceRecord::companion(server.addr().port(), scheme, server.tls_fingerprint());
    Advertiser::spawn_with(&program, tool, record).ok()
}

fn push_banner(
    text: &mut String,
    server: &pwa::CompanionServer,
    notes: &ServeNotes,
    tailnet: Option<&TailscaleStatus>,
    advertiser: Option<&Advertiser>,
) {
    use std::fmt::Write as _;
    let _ = writeln!(text, "Lumen companion listening on {}", server.addr());
    let _ = writeln!(text, "Pair URL: {}", server.pair_url());
    if let Some(fingerprint) = server.tls_fingerprint() {
        match server.ca_url() {
            Some(ca_url) => {
                let _ = writeln!(text, "TLS: local CA, SHA-256 {fingerprint}");
                let _ = writeln!(text, "Local CA certificate: {ca_url}");
            }
            None => {
                let _ = writeln!(text, "TLS: tailscale certificate, SHA-256 {fingerprint}");
            }
        }
    }
    if let Some(status) = tailnet
        && let Some(name) = status.magic_dns_name()
    {
        let port = if notes.tailscale_cert {
            Some(server.addr().port())
        } else {
            None
        };
        if let Some(url) = status.pair_url(port, "/pair") {
            let _ = writeln!(text, "Tailscale URL: {url}");
            if notes.tailscale {
                let _ = writeln!(
                    text,
                    "Served by tailscale serve on {name}; phones need no CA profile"
                );
            } else if notes.tailscale_cert {
                let _ = writeln!(
                    text,
                    "Serving the certificate fetched with tailscale cert for {name}"
                );
            }
        }
    }
    let _ = writeln!(text, "Pairing code: {}", server.pairing_code());
    let _ = writeln!(
        text,
        "The code works for {} minutes and once.",
        pwa::PAIRING_TTL_MINUTES
    );
    if let Some(advertiser) = advertiser {
        let _ = writeln!(text, "Local discovery: {}", advertiser.banner());
    }
    if server.tls_mode() == TlsMode::Proxy {
        let _ = writeln!(
            text,
            "Behind a TLS proxy: the device cookie is Secure, so open the app through the HTTPS address of the proxy (see docs/architecture/companion-tls.md)."
        );
    }
    let _ = writeln!(text, "Press Enter to stop.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn tailscale_serve_uses_loopback_and_marks_the_cookie_secure() {
        let dir = lumen_common::testutil::temp_dir("tailscale-args");
        let workspace = dir.to_string_lossy().into_owned();
        let serve = parse_args(&args(&["--tailscale", "-w", &workspace]));
        assert!(
            matches!(
                serve,
                Ok(CompanionCommand::Serve {
                    ref bind,
                    tls_proxy: true,
                    tailscale: true,
                    tailscale_cert: false,
                    ..
                }) if bind == DEFAULT_COMPANION_BIND
            ),
            "{serve:?}"
        );
        assert!(
            parse_args(&args(&[
                "--tailscale",
                "--bind",
                "0.0.0.0:7341",
                "-w",
                &workspace
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--tailscale",
                "--tailscale-cert",
                "-w",
                &workspace
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&["--tailscale", "--insecure-http", "-w", &workspace])).is_ok(),
            "loopback plain HTTP with --tailscale is allowed"
        );
    }
}
