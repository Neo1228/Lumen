//! `lumen companion` command line: argument parsing and the blocking serve loop.

use std::path::{Path, PathBuf};

use crate::mdns::{self, Advertiser};
use crate::pwa::{self, DEFAULT_BIND as DEFAULT_COMPANION_BIND, TlsMode};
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
    let mut mdns_on = true;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => return Ok(CompanionCommand::Help),
            "--insecure-http" => insecure_http = true,
            "--tls-proxy" => tls_proxy = true,
            "--tailscale" => tailscale = true,
            "--tailscale-cert" => tailscale_cert = true,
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

/// Resolve the Tailscale CLI and its status for the two tailnet flows.
fn tailscale_ready(bin: Option<PathBuf>) -> Result<(PathBuf, TailscaleStatus), String> {
    let bin = bin.or_else(tailscale::find_bin).ok_or_else(|| {
        "tailscale CLI not found: install Tailscale or run without --tailscale".to_owned()
    })?;
    let status = tailscale::probe_with(&bin);
    if !status.installed {
        return Err(status
            .error
            .unwrap_or_else(|| "tailscale status failed".to_owned()));
    }
    if !status.running {
        return Err(format!(
            "Tailscale is not running (backend state: {})",
            if status.backend_state.is_empty() {
                "unknown"
            } else {
                status.backend_state.as_str()
            }
        ));
    }
    if status.magic_dns_name().is_none() {
        return Err(
            "Tailscale has no MagicDNS name for this machine; enable MagicDNS and HTTPS certificates in the tailnet admin console"
                .to_owned(),
        );
    }
    Ok((bin, status))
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
    let (bind, workspace, insecure_http, tls_proxy, want_tailscale, want_cert, mdns_on) =
        match command {
            CompanionCommand::Help => {
                let usage = concat!(
                    "Usage: lumen companion [--bind 127.0.0.1:7341] [--workspace DIR] [--insecure-http]\n",
                    "                      [--tls-proxy] [--tailscale] [--tailscale-cert] [--no-mdns]\n",
                    "  Serves the Lumen companion web app (PWA); a network bind uses HTTPS with a local CA\n",
                    "  --insecure-http: force plain HTTP on a network address (unencrypted; explicit opt-in)\n",
                    "  --tls-proxy: an HTTPS reverse proxy in front terminates TLS; the device cookie is marked Secure\n",
                    "  --tailscale: run `tailscale serve --bg PORT` and listen on loopback behind it (MagicDNS name, trusted certificate)\n",
                    "  --tailscale-cert: fetch a certificate with `tailscale cert` into the data dir and serve it on a tailnet-reachable bind\n",
                    "  --no-mdns: do not advertise _lumen._tcp over mDNS (dns-sd on macOS, avahi-publish-service on Linux)\n",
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
                mdns,
            } => (
                bind,
                workspace,
                insecure_http,
                tls_proxy,
                tailscale,
                tailscale_cert,
                mdns,
            ),
        };

    let port = bind_port(&bind).unwrap_or(pwa::DEFAULT_PORT);
    let tailnet: Option<(PathBuf, TailscaleStatus)> = if want_tailscale || want_cert {
        Some(tailscale_ready(None)?)
    } else {
        None
    };
    if want_tailscale {
        let Some((bin, _)) = tailnet.as_ref() else {
            return Err("tailscale CLI not found".into());
        };
        tailscale::run(bin, &tailscale::serve_args(port))
            .map_err(|err| format!("tailscale serve failed: {err}"))?;
    }
    if want_cert {
        let (Some((bin, _)), Some(name)) = (
            tailnet.as_ref(),
            tailnet
                .as_ref()
                .and_then(|(_, status)| status.magic_dns_name()),
        ) else {
            return Err("tailscale has no MagicDNS name".into());
        };
        if let Err(err) = tailscale::fetch_cert(bin, data_dir, name) {
            if want_tailscale {
                let _ = tailscale::run(bin, &tailscale::serve_off_args());
            }
            return Err(format!("tailscale cert failed: {err}"));
        }
    }

    let config = pwa::CompanionConfig {
        bind,
        data_dir: data_dir.to_path_buf(),
        workspace,
        insecure_http,
        tls_proxy,
    };
    let server = match pwa::start(config) {
        Ok(server) => server,
        Err(err) => {
            if want_tailscale && let Some((bin, _)) = tailnet.as_ref() {
                let _ = tailscale::run(bin, &tailscale::serve_off_args());
            }
            return Err(err);
        }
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
        tailnet.as_ref().map(|(_, status)| status),
        advertiser.as_ref(),
    );
    if let Err(err) = out.write_all(banner.as_bytes()).and_then(|()| out.flush()) {
        drop(advertiser);
        finish_tailscale(&tailnet, want_tailscale);
        server.stop();
        return Err(write_failed(err));
    }
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    drop(advertiser);
    server.stop();
    finish_tailscale(&tailnet, want_tailscale);
    Ok(())
}

fn finish_tailscale(bin: &Option<(PathBuf, TailscaleStatus)>, serve: bool) {
    if serve && let Some((bin, _)) = bin.as_ref() {
        let _ = tailscale::run(bin, &tailscale::serve_off_args());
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
    fn help_goes_to_the_given_writer() {
        let mut out = Vec::new();
        let result = run(CompanionCommand::Help, Path::new("/nonexistent"), &mut out);
        assert_eq!(result, Ok(()));
        let text = String::from_utf8_lossy(&out);
        assert!(
            text.starts_with("Usage: lumen companion [--bind "),
            "{text}"
        );
        assert!(text.contains("companion web app"), "{text}");
        assert!(text.contains("--tailscale]"), "{text}");
        assert!(text.contains("--tailscale-cert"), "{text}");
        assert!(text.contains("--no-mdns"), "{text}");
    }

    #[test]
    fn companion_args_report_usage_errors() {
        assert_eq!(parse_args(&args(&["--help"])), Ok(CompanionCommand::Help));
        assert!(parse_args(&args(&["--bogus"])).is_err());
        assert!(parse_args(&args(&["--bind"])).is_err());
        assert!(parse_args(&args(&["--bind", "nonsense"])).is_err());
        assert!(parse_args(&args(&["--workspace", "/definitely/not/here"])).is_err());
        let ok = parse_args(&args(&["--bind", "127.0.0.1:9", "-w", "/tmp"]));
        assert!(matches!(ok, Ok(CompanionCommand::Serve { .. })), "{ok:?}");
    }

    #[test]
    fn network_binds_default_to_tls_and_insecure_http_is_explicit() {
        for bind in ["0.0.0.0:7341", "192.168.1.20:7341", "[::]:7341"] {
            let tls = parse_args(&args(&["--bind", bind, "-w", "/tmp"]));
            assert!(
                matches!(
                    tls,
                    Ok(CompanionCommand::Serve {
                        insecure_http: false,
                        tls_proxy: false,
                        ..
                    })
                ),
                "{bind}: {tls:?}"
            );
            let allowed = parse_args(&args(&["--bind", bind, "-w", "/tmp", "--insecure-http"]));
            assert!(
                matches!(
                    allowed,
                    Ok(CompanionCommand::Serve {
                        insecure_http: true,
                        ..
                    })
                ),
                "{bind}: {allowed:?}"
            );
        }
        for bind in ["127.0.0.1:7341", "localhost:7341", "[::1]:7341"] {
            assert!(
                parse_args(&args(&["--bind", bind, "-w", "/tmp"])).is_ok(),
                "{bind}"
            );
        }
    }

    #[test]
    fn tls_proxy_is_a_flag_and_leaves_the_plain_http_rule_alone() {
        let on = parse_args(&args(&["--tls-proxy", "-w", "/tmp"]));
        assert!(
            matches!(
                on,
                Ok(CompanionCommand::Serve {
                    tls_proxy: true,
                    insecure_http: false,
                    ..
                })
            ),
            "{on:?}"
        );
        let off = parse_args(&args(&["-w", "/tmp"]));
        assert!(
            matches!(
                off,
                Ok(CompanionCommand::Serve {
                    tls_proxy: false,
                    ..
                })
            ),
            "{off:?}"
        );
        // A proxy on another machine still talks plain HTTP to this listener over the network.
        let refused = parse_args(&args(&[
            "--tls-proxy",
            "--bind",
            "0.0.0.0:7341",
            "-w",
            "/tmp",
        ]));
        let err = refused.err().unwrap_or_default();
        assert!(err.contains("refusing to serve plain HTTP"), "{err}");
        let explicit = parse_args(&args(&[
            "--tls-proxy",
            "--bind",
            "0.0.0.0:7341",
            "-w",
            "/tmp",
            "--insecure-http",
        ]));
        assert!(
            matches!(
                explicit,
                Ok(CompanionCommand::Serve {
                    insecure_http: true,
                    tls_proxy: true,
                    ..
                })
            ),
            "{explicit:?}"
        );
    }

    #[test]
    fn tailscale_serve_uses_loopback_and_marks_the_cookie_secure() {
        let serve = parse_args(&args(&["--tailscale", "-w", "/tmp"]));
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
                "/tmp"
            ]))
            .is_err()
        );
        assert!(parse_args(&args(&["--tailscale", "--tailscale-cert", "-w", "/tmp"])).is_err());
        assert!(
            parse_args(&args(&["--tailscale", "--insecure-http", "-w", "/tmp"])).is_ok(),
            "loopback plain HTTP with --tailscale is allowed"
        );
    }

    #[test]
    fn tailscale_cert_needs_a_reachable_listener_and_conflicts_with_plain_http() {
        let cert = parse_args(&args(&["--tailscale-cert", "-w", "/tmp"]));
        assert!(
            matches!(
                cert,
                Ok(CompanionCommand::Serve {
                    ref bind,
                    tls_proxy: false,
                    insecure_http: false,
                    tailscale_cert: true,
                    ..
                }) if bind == "0.0.0.0:7341"
            ),
            "{cert:?}"
        );
        assert!(
            parse_args(&args(&[
                "--tailscale-cert",
                "--bind",
                "127.0.0.1:7341",
                "-w",
                "/tmp"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--tailscale-cert",
                "--insecure-http",
                "-w",
                "/tmp"
            ]))
            .is_err()
        );
        assert!(parse_args(&args(&["--tailscale-cert", "--tls-proxy", "-w", "/tmp"])).is_err());
    }

    #[test]
    fn no_mdns_is_a_switch() {
        let on = parse_args(&args(&["-w", "/tmp"]));
        assert!(
            matches!(on, Ok(CompanionCommand::Serve { mdns: true, .. })),
            "{on:?}"
        );
        let off = parse_args(&args(&["--no-mdns", "-w", "/tmp"]));
        assert!(
            matches!(off, Ok(CompanionCommand::Serve { mdns: false, .. })),
            "{off:?}"
        );
    }

    #[cfg(unix)]
    fn fake_tailscale(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("tailscale");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write fake tailscale");
        let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(unix)]
    #[test]
    fn tailscale_ready_reports_missing_cli_not_running_and_no_dns_name() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-companion-ts", "bin");
        assert!(tailscale_ready(Some(dir.join("missing"))).is_err());

        let logged_out = fake_tailscale(
            &dir,
            r#"printf '%s' '{"BackendState":"NeedsLogin","Self":{"DNSName":""}}'"#,
        );
        let err = tailscale_ready(Some(logged_out)).err().unwrap_or_default();
        assert!(err.contains("not running"), "{err}");

        let running_dir = dir.join("running");
        std::fs::create_dir_all(&running_dir).expect("subdir");
        let no_name = fake_tailscale(
            &running_dir,
            r#"printf '%s' '{"BackendState":"Running","Self":{"HostName":"box"}}'"#,
        );
        let err = tailscale_ready(Some(no_name)).err().unwrap_or_default();
        assert!(err.contains("MagicDNS"), "{err}");

        let ready_dir = dir.join("ready");
        std::fs::create_dir_all(&ready_dir).expect("subdir");
        let ready = fake_tailscale(
            &ready_dir,
            r#"printf '%s' '{"BackendState":"Running","CertDomains":["box.tailnet.ts.net"],"Self":{"DNSName":"box.tailnet.ts.net."}}'"#,
        );
        let (bin, status) = tailscale_ready(Some(ready)).expect("ready");
        assert_eq!(bin.file_name().and_then(|n| n.to_str()), Some("tailscale"));
        assert_eq!(status.magic_dns_name(), Some("box.tailnet.ts.net"));
    }
}
