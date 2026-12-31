//! Outbound HTTP proxy shared by every `ureq` agent builder.
//!
//! The app stores one proxy URL and a bypass list in its settings and pushes both here with
//! [`configure`]. Every agent builder then calls [`apply`] (or [`direct`] when the connection is
//! pinned to pre-validated addresses and must never be relayed).
//!
//! With nothing configured, `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY` of the
//! environment decide, including what a desktop start imports from the login shell. A configured
//! proxy wins over the environment, and its bypass list replaces `NO_PROXY` entirely.

use std::sync::RwLock;

use ureq::config::ConfigBuilder;
use ureq::typestate::AgentScope;
use ureq::{Proxy, ProxyProtocol};

const URL_MAX_LEN: usize = 2048;
const BYPASS_MAX_LEN: usize = 4096;

/// Hosts that never go through a proxy, whatever the user typed (a local model server, loopback
/// pairing and CDP endpoints must stay reachable).
const IMPLICIT_BYPASS: &[&str] = &["localhost", "127.0.0.1", "[::1]"];

/// Why a proxy URL was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyUrlError {
    /// Longer than 2048 bytes.
    TooLong,
    /// Not `scheme://host[:port]`.
    Invalid,
    /// Scheme is not http, https, socks, socks4, socks4a, socks5 or socks5h.
    UnsupportedProtocol,
    /// No host after the scheme.
    MissingHost,
}

impl std::fmt::Display for ProxyUrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLong => "proxy URL is too long",
            Self::Invalid => "enter a valid proxy URL",
            Self::UnsupportedProtocol => "use an http, https, socks, socks4 or socks5 proxy URL",
            Self::MissingHost => "proxy URL must include a host",
        })
    }
}

impl std::error::Error for ProxyUrlError {}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Parsed {
    protocol: ProxyProtocol,
    host: String,
    port: Option<u16>,
    username: Option<String>,
    password: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Configured {
    parsed: Parsed,
    bypass: Vec<String>,
}

/// What the settings say about the proxy.
#[derive(Debug)]
enum Setting {
    Unset,
    Set(Configured),
    /// A proxy is set but cannot be used: requests are refused rather than sent around it.
    Unusable,
}

static CONFIG: RwLock<Setting> = RwLock::new(Setting::Unset);

/// Where a connection goes.
#[derive(Debug)]
pub enum Route {
    Direct,
    Via(Proxy),
    Unusable,
}

/// Environment variables that name a proxy, in `ureq`'s order.
const PROXY_VARS: [&str; 6] = [
    "ALL_PROXY",
    "all_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
];
/// Host of the stand-in proxy of [`Setting::Unusable`]; `.invalid` never resolves.
const UNUSABLE_HOST: &str = "unusable-proxy.invalid";

fn protocol_for(scheme: &str) -> Option<ProxyProtocol> {
    Some(match scheme.to_ascii_lowercase().as_str() {
        "http" => ProxyProtocol::Http,
        "https" => ProxyProtocol::Https,
        "socks" | "socks5" => ProxyProtocol::Socks5,
        "socks4" => ProxyProtocol::Socks4,
        "socks4a" => ProxyProtocol::Socks4A,
        "socks5h" => ProxyProtocol::Socks5h,
        _ => return None,
    })
}

fn parse(url: &str) -> Result<Parsed, ProxyUrlError> {
    let url = url.trim();
    if url.len() > URL_MAX_LEN {
        return Err(ProxyUrlError::TooLong);
    }
    let (scheme, rest) = url.split_once("://").ok_or(ProxyUrlError::Invalid)?;
    let protocol = protocol_for(scheme).ok_or(ProxyUrlError::UnsupportedProtocol)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    let (host, port) = if let Some(stripped) = hostport.strip_prefix('[') {
        let (inside, after) = stripped.split_once(']').ok_or(ProxyUrlError::Invalid)?;
        let port = after.strip_prefix(':').filter(|p| !p.is_empty());
        (format!("[{inside}]"), port)
    } else {
        match hostport.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port).filter(|p| !p.is_empty())),
            None => (hostport.to_owned(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err(ProxyUrlError::MissingHost);
    }
    let port = match port {
        Some(text) => Some(text.parse::<u16>().ok().ok_or(ProxyUrlError::Invalid)?),
        None => None,
    };
    let (username, password) = match userinfo {
        Some(info) => match info.split_once(':') {
            Some((user, pass)) => (
                Some(crate::percent::decode_lossy(user, false)),
                Some(crate::percent::decode_lossy(pass, false)),
            ),
            None => (Some(crate::percent::decode_lossy(info, false)), None),
        },
        None => (None, None),
    };
    Ok(Parsed {
        protocol,
        host,
        port,
        username,
        password,
    })
}

/// Validate `value` as a proxy URL. An empty string is valid and means "no proxy".
///
/// # Errors
/// Returns a [`ProxyUrlError`] naming the first problem.
pub fn validate_url(value: &str) -> Result<(), ProxyUrlError> {
    if value.trim().is_empty() {
        return Ok(());
    }
    let configured = Configured {
        parsed: parse(value)?,
        bypass: Vec::new(),
    };
    build(&configured).map(drop).ok_or(ProxyUrlError::Invalid)
}

/// Split a bypass list on `;`, `,` and newlines, trim each rule and drop empties.
#[must_use]
pub(crate) fn split_bypass(value: &str) -> Vec<String> {
    value
        .chars()
        .take(BYPASS_MAX_LEN)
        .collect::<String>()
        .split([';', ',', '\n', '\r'])
        .map(str::trim)
        .filter(|rule| !rule.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Install the proxy every later [`apply`] uses. An empty `url` hands the decision back to the
/// environment. A `url` that cannot be used makes every later request fail, so a typo neither
/// leaves a stale proxy active nor sends traffic around the proxy the user asked for.
///
/// # Errors
///
/// Returns the reason when a non-empty `url` is refused.
pub fn configure(url: &str, bypass: &str) -> Result<(), ProxyUrlError> {
    let (next, result) = if url.trim().is_empty() {
        (Setting::Unset, Ok(()))
    } else {
        match validate_url(url).and_then(|()| parse(url)) {
            Ok(parsed) => (
                Setting::Set(Configured {
                    parsed,
                    bypass: split_bypass(bypass),
                }),
                Ok(()),
            ),
            Err(err) => (Setting::Unusable, Err(err)),
        }
    };
    let mut slot = CONFIG
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = next;
    result
}

fn build(configured: &Configured) -> Option<Proxy> {
    let parsed = &configured.parsed;
    let mut builder = Proxy::builder(parsed.protocol).host(&parsed.host);
    if let Some(port) = parsed.port {
        builder = builder.port(port);
    }
    if let Some(user) = &parsed.username {
        builder = builder.username(user);
        if let Some(pass) = &parsed.password {
            builder = builder.password(pass);
        }
    }
    for rule in IMPLICIT_BYPASS {
        builder = builder.no_proxy(rule);
    }
    for rule in &configured.bypass {
        builder = builder.no_proxy(rule);
    }
    builder.build().ok()
}

/// The proxy the environment names, read through `lookup`.
fn env_proxy(lookup: impl Fn(&str) -> Option<String>) -> Option<Proxy> {
    let bypass = lookup("NO_PROXY")
        .or_else(|| lookup("no_proxy"))
        .unwrap_or_default();
    PROXY_VARS.iter().find_map(|name| {
        let value = lookup(name)?;
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        let url = if value.contains("://") {
            value.to_owned()
        } else {
            format!("http://{value}")
        };
        build(&Configured {
            parsed: parse(&url).ok()?,
            bypass: split_bypass(&bypass),
        })
    })
}

/// The stand-in that keeps loopback reachable and lets nothing else out.
fn unusable() -> Option<Proxy> {
    let mut builder = Proxy::builder(ProxyProtocol::Http)
        .host(UNUSABLE_HOST)
        .port(9);
    for rule in IMPLICIT_BYPASS {
        builder = builder.no_proxy(rule);
    }
    builder.build().ok()
}

/// Whether `proxy` stands for a setting that cannot be used.
#[must_use]
pub fn is_unusable(proxy: &Proxy) -> bool {
    proxy.host() == UNUSABLE_HOST
}

/// The proxy in force: the settings', else the one of the environment (as a terminal start and a
/// desktop start both see it, through [`crate::proc::login_env`]).
fn chosen() -> Route {
    let slot = CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match &*slot {
        Setting::Set(configured) => build(configured).map_or(Route::Unusable, Route::Via),
        Setting::Unusable => Route::Unusable,
        Setting::Unset => env_proxy(|name| crate::proc::login_env::var(name).ok())
            .map_or(Route::Direct, Route::Via),
    }
}

/// The proxy in force in words, without credentials.
#[must_use]
pub fn describe() -> String {
    let from = match *CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        Setting::Unset => "environment",
        Setting::Set(_) | Setting::Unusable => "settings",
    };
    match chosen() {
        Route::Direct => "none".to_owned(),
        Route::Unusable => {
            "the URL in the settings cannot be used; requests are refused".to_owned()
        }
        Route::Via(proxy) => {
            let scheme = format!("{:?}", proxy.protocol()).to_ascii_lowercase();
            format!("{scheme}://{}:{} ({from})", proxy.host(), proxy.port())
        }
    }
}

/// How a socket that is not a `ureq` agent reaches `host`. Loopback is never proxied.
#[must_use]
pub fn route(host: &str, port: u16) -> Route {
    let loopback = host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if loopback {
        return Route::Direct;
    }
    let authority = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let bypassed = |proxy: &Proxy| {
        format!("https://{authority}/")
            .parse::<ureq::http::Uri>()
            .is_ok_and(|uri| proxy.is_no_proxy(&uri))
    };
    match chosen() {
        Route::Via(proxy) if bypassed(&proxy) => Route::Direct,
        route => route,
    }
}

/// Give the agent the app's TLS settings ([`crate::net_tls`]) and route it through the proxy in
/// force.
#[must_use]
pub fn apply(builder: ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope> {
    let proxy = match chosen() {
        Route::Via(proxy) => Some(proxy),
        Route::Direct => None,
        Route::Unusable => unusable(),
    };
    builder
        .tls_config(crate::net_tls::tls_config())
        .proxy(proxy)
}

/// Force a direct connection, ignoring settings and environment. For agents whose resolver pins
/// pre-validated addresses: a relay would resolve the target itself and defeat the pin.
#[must_use]
pub fn direct(builder: ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope> {
    builder.tls_config(crate::net_tls::tls_config()).proxy(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_credentials_port_and_ipv6() {
        let parsed = parse("http://us%40er:p%3Aw@proxy.local:3128").expect("parse");
        assert_eq!(parsed.host, "proxy.local");
        assert_eq!(parsed.port, Some(3128));
        assert_eq!(parsed.username.as_deref(), Some("us@er"));
        assert_eq!(parsed.password.as_deref(), Some("p:w"));
        let v6 = parse("socks5://[::1]:1080").expect("v6");
        assert_eq!(v6.host, "[::1]");
        assert_eq!(v6.port, Some(1080));
        assert_eq!(v6.protocol, ProxyProtocol::Socks5);
    }

    #[test]
    fn rejects_bad_urls() {
        assert_eq!(parse("proxy:3128"), Err(ProxyUrlError::Invalid));
        assert_eq!(
            parse("ftp://proxy:21"),
            Err(ProxyUrlError::UnsupportedProtocol)
        );
        assert_eq!(parse("http://"), Err(ProxyUrlError::MissingHost));
        assert_eq!(parse("http://h:99999"), Err(ProxyUrlError::Invalid));
        assert!(validate_url("").is_ok());
        let long = format!("http://{}", "a".repeat(URL_MAX_LEN));
        assert_eq!(validate_url(&long), Err(ProxyUrlError::TooLong));
    }

    #[test]
    fn bypass_split_accepts_all_separators() {
        assert_eq!(
            split_bypass("a.com; b.com,\n .c.com ,,"),
            vec!["a.com", "b.com", ".c.com"]
        );
    }

    #[test]
    fn bypass_rules_decide_per_host() {
        let configured = Configured {
            parsed: parse("http://proxy.local:3128").expect("parse"),
            bypass: split_bypass("*.corp.test,intranet"),
        };
        let proxy = build(&configured).expect("proxy");
        let skip = |host: &str| {
            let uri: ureq::http::Uri = format!("https://{host}/").parse().expect("uri");
            proxy.is_no_proxy(&uri)
        };
        assert!(skip("git.corp.test"));
        assert!(skip("intranet"));
        assert!(skip("localhost"));
        assert!(skip("127.0.0.1"));
        assert!(!skip("api.example.org"));
        assert_eq!(proxy.host(), "proxy.local");
        assert_eq!(proxy.port(), 3128);
    }

    /// The settings are process-wide; tests that change them take turns.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn listener() -> (std::net::TcpListener, u16) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        (listener, port)
    }

    fn first_line(listener: &std::net::TcpListener) -> String {
        use std::io::{BufRead, BufReader, Write};
        let (mut stream, _) = listener.accept().expect("accept");
        let mut line = String::new();
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        reader.read_line(&mut line).expect("request line");
        // Consume the whole head: closing with unread bytes resets the connection on Windows.
        let mut header = String::new();
        while reader.read_line(&mut header).is_ok_and(|read| read > 0) && header != "\r\n" {
            header.clear();
        }
        let _ = stream.write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n");
        line
    }

    #[test]
    fn agents_connect_through_the_configured_proxy_and_skip_it_for_loopback() {
        let _turn = serial();
        let (proxy_listener, proxy_port) = listener();
        configure(&format!("http://127.0.0.1:{proxy_port}"), "").expect("configure");
        let agent = crate::net_tls::agent(
            apply(ureq::Agent::config_builder())
                .http_status_as_error(false)
                .timeout_global(Some(std::time::Duration::from_secs(5)))
                .build(),
        );
        // Plain HTTP to a remote host is forwarded: the proxy gets the absolute URL. HTTPS is
        // tunnelled with CONNECT, so the proxy never sees the request.
        let remote =
            std::thread::spawn(move || (first_line(&proxy_listener), first_line(&proxy_listener)));
        let _ = agent.get("http://upstream.invalid/x").call();
        let _ = agent.get("https://upstream.invalid/x").call();
        let (plain, tls) = remote.join().expect("proxy thread");
        assert!(
            plain.starts_with("GET http://upstream.invalid/x "),
            "{plain}"
        );
        assert!(tls.starts_with("CONNECT upstream.invalid:443 "), "{tls}");
        // Loopback never does: the origin sees the request itself.
        let (origin, origin_port) = listener();
        let direct = std::thread::spawn(move || first_line(&origin));
        let _ = agent
            .get(&format!("http://127.0.0.1:{origin_port}/y"))
            .call();
        let line = direct.join().expect("origin thread");
        assert!(line.starts_with("GET /y "), "{line}");
        // `direct` ignores the setting even for a remote host.
        let (blocked, blocked_port) = listener();
        configure(&format!("http://127.0.0.1:{blocked_port}"), "").expect("configure");
        let pinned = crate::net_tls::agent(
            direct_builder()
                .http_status_as_error(false)
                .timeout_global(Some(std::time::Duration::from_secs(2)))
                .build(),
        );
        blocked.set_nonblocking(true).expect("nonblocking");
        let _ = pinned.get("http://upstream.invalid/z").call();
        assert!(
            blocked.accept().is_err(),
            "a direct agent must not reach the proxy"
        );
        configure("", "").expect("clear");
    }

    fn direct_builder() -> ConfigBuilder<AgentScope> {
        direct(ureq::Agent::config_builder())
    }

    #[test]
    fn a_proxy_that_cannot_be_built_refuses_requests_instead_of_going_around_it() {
        let _turn = serial();
        let typo = "http://pr\u{f8}xy.corp:3128";
        assert!(validate_url(typo).is_err());
        assert!(configure(typo, "").is_err());
        let agent = crate::net_tls::agent(apply(ureq::Agent::config_builder()).build());
        let refused = agent.get("http://upstream.invalid/").call();
        assert!(
            matches!(refused, Err(ureq::Error::InvalidProxyUrl)),
            "{refused:?}"
        );
        assert!(matches!(route("upstream.invalid", 443), Route::Unusable));
        // Loopback stays reachable.
        let (origin, port) = listener();
        let served = std::thread::spawn(move || first_line(&origin));
        let _ = agent.get(&format!("http://127.0.0.1:{port}/y")).call();
        let line = served.join().expect("origin thread");
        assert!(line.starts_with("GET /y "), "{line}");
        configure("", "").expect("clear");
    }

    #[test]
    fn a_desktop_start_reads_proxy_and_certificates_like_a_terminal_start() {
        let shell: std::collections::BTreeMap<String, String> = [
            ("ALL_PROXY", "socks5://all.corp:1080"),
            ("HTTPS_PROXY", "secure.corp:3128"),
            ("NO_PROXY", "intranet.corp"),
            ("SSL_CERT_FILE", "/corp/ca.pem"),
            ("SSL_CERT_DIR", "/corp/certs"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        // A launcher start has none of them; the import adds what the shell exports.
        let imported: std::collections::BTreeMap<String, String> =
            crate::proc::launch_environment(Some(&shell), |_| None, &[])
                .into_iter()
                .filter_map(|(name, value)| Some((name, value.into_string().ok()?)))
                .collect();
        for (name, value) in &shell {
            assert_eq!(imported.get(name), Some(value), "{name}");
        }
        let desktop = env_proxy(|name| imported.get(name).cloned()).expect("proxy");
        let terminal = env_proxy(|name| shell.get(name).cloned()).expect("proxy");
        assert_eq!((desktop.host(), desktop.port()), ("all.corp", 1080));
        assert_eq!(desktop.protocol(), terminal.protocol());
        assert!(desktop.is_no_proxy(&"https://intranet.corp/".parse().expect("uri")));
        assert!(desktop.is_no_proxy(&"http://127.0.0.1/".parse().expect("uri")));
        let trust = crate::net_trust::override_from(|name| imported.get(name).map(Into::into))
            .expect("override");
        assert_eq!(
            trust.sources(),
            "SSL_CERT_FILE=/corp/ca.pem, SSL_CERT_DIR=/corp/certs"
        );
    }

    #[test]
    fn configure_sets_and_clears() {
        let _turn = serial();
        assert!(configure("http://proxy.local:3128", "").is_ok());
        assert_eq!(
            configure("gopher://x", ""),
            Err(ProxyUrlError::UnsupportedProtocol)
        );
        assert!(configure("", "").is_ok());
        assert!(matches!(
            route("api.test", 443),
            Route::Direct | Route::Via(_)
        ));
    }
}
