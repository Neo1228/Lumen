//! `lumen companion` command line: argument parsing and the blocking serve loop.

use std::path::{Path, PathBuf};

use crate::pwa::{self, DEFAULT_BIND as DEFAULT_COMPANION_BIND};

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
    },
}

/// Parse `lumen companion [--bind ADDR] [--workspace DIR]`; an `Err` is a usage error (exit 2).
pub fn parse_args(args: &[String]) -> Result<CompanionCommand, String> {
    let mut bind = DEFAULT_COMPANION_BIND.to_owned();
    let mut workspace = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut insecure_http = false;
    let mut tls_proxy = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => return Ok(CompanionCommand::Help),
            "--insecure-http" => insecure_http = true,
            "--tls-proxy" => tls_proxy = true,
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
    if !is_loopback(&bind) && tls_proxy && !insecure_http {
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
    })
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

/// Run the companion command, writing its banner to `out` (the CLI passes stdout) and, when
/// serving, blocking until a line arrives on stdin.
pub fn run(
    command: CompanionCommand,
    data_dir: &Path,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    let write_failed = |err: std::io::Error| format!("could not write output: {err}");
    let (bind, workspace, insecure_http, tls_proxy) = match command {
        CompanionCommand::Help => {
            writeln!(
                out,
                "Usage: lumen companion [--bind {DEFAULT_COMPANION_BIND}] [--workspace DIR] [--insecure-http] [--tls-proxy]"
            )
            .and_then(|()| {
                writeln!(
                    out,
                    "  Serves the Lumen companion web app (PWA); a network bind uses HTTPS with a local CA"
                )
            })
            .and_then(|()| {
                writeln!(
                    out,
                    "  --insecure-http: force plain HTTP on a network address (unencrypted; explicit opt-in)"
                )
            })
            .and_then(|()| {
                writeln!(
                    out,
                    "  --tls-proxy: an HTTPS reverse proxy in front terminates TLS; the device cookie is marked Secure"
                )
            })
            .map_err(write_failed)?;
            return Ok(());
        }
        CompanionCommand::Serve {
            bind,
            workspace,
            insecure_http,
            tls_proxy,
        } => (bind, workspace, insecure_http, tls_proxy),
    };
    let config = pwa::CompanionConfig {
        bind,
        data_dir: data_dir.to_path_buf(),
        workspace,
        insecure_http,
        tls_proxy,
    };
    let server = pwa::start(config)?;
    let banner = writeln!(out, "Lumen companion listening on {}", server.addr())
        .and_then(|()| writeln!(out, "Pair URL: {}", server.pair_url()))
        .and_then(|()| {
            if let Some(fingerprint) = server.tls_fingerprint() {
                writeln!(out, "TLS: local CA, SHA-256 {fingerprint}")?;
                if let Some(ca_url) = server.ca_url() {
                    writeln!(out, "Local CA certificate: {ca_url}")?;
                }
            }
            Ok(())
        })
        .and_then(|()| writeln!(out, "Pairing code: {}", server.pairing_code()))
        .and_then(|()| {
            writeln!(
                out,
                "The code works for {} minutes and once.",
                pwa::PAIRING_TTL_MINUTES
            )
        })
        .and_then(|()| {
            if insecure_http {
                writeln!(
                    out,
                    "WARNING: plain HTTP on {}: the device token and approvals are readable by anyone on the network path.",
                    server.addr()
                )
            } else {
                Ok(())
            }
        })
        .and_then(|()| {
            if tls_proxy {
                writeln!(
                    out,
                    "Behind a TLS proxy: the device cookie is Secure, so open the app through the HTTPS address of the proxy (see docs/architecture/companion-tls.md)."
                )
            } else {
                Ok(())
            }
        })
        .and_then(|()| writeln!(out, "Press Enter to stop."))
        .and_then(|()| out.flush());
    if let Err(err) = banner {
        server.stop();
        return Err(write_failed(err));
    }
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    server.stop();
    Ok(())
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
}
