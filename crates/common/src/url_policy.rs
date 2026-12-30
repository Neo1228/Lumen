//! Where credentials may be sent: `https://`, or plain `http://` only to the local machine.
//!
//! API keys, Jira tokens and the like go out in request headers. Over `http://` to another host they cross
//! the network readable by anyone on the path, so base URLs from the environment or a config file are
//! checked here. A network that really is trusted (an internal gateway without TLS) opts in with
//! [`ALLOW_INSECURE_ENV`].

/// Environment variable that accepts plain `http://` base URLs for non-loopback hosts.
pub const ALLOW_INSECURE_ENV: &str = "LUMEN_ALLOW_INSECURE_HTTP";

/// The host of a URL or bare authority, without credentials, port, path, query or fragment. An
/// IPv6 address keeps its brackets. `None` when there is no host, or when the authority holds
/// a backslash or text after the closing bracket, which other parsers read differently.
#[must_use]
pub fn authority_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('\\') {
        return None;
    }
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if authority.starts_with('[') {
        let end = authority.find(']')? + 1;
        let tail = &authority[end..];
        (tail.is_empty() || tail.starts_with(':')).then(|| &authority[..end])?
    } else {
        authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host)
    };
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is `localhost` or a loopback address literal, bracketed or not. A trailing
/// dot and an IPv4-mapped IPv6 address do not count.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Why `url` must not carry credentials, or `None` when it may. `what` names the setting for the message.
pub fn transport_problem(url: &str, what: &str) -> Option<String> {
    let url = url.trim();
    let scheme = url
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https") => None,
        Some("http") => {
            let loopback = authority_host(url).is_some_and(is_loopback_host);
            (!loopback).then(|| {
                format!(
                    "{what} {url} uses plain http:// to another machine, so credentials would travel unencrypted. \
                     Use https://, or set {ALLOW_INSECURE_ENV}=1 if that network is trusted"
                )
            })
        }
        Some(other) => Some(format!(
            "{what} {url}: unsupported scheme '{other}://' (use https://)"
        )),
        None => Some(format!(
            "{what} {url}: expected a URL starting with https://"
        )),
    }
}

/// Is the opt-in for plain `http://` set in the environment?
#[must_use]
pub fn insecure_allowed() -> bool {
    crate::proc::login_env::var(ALLOW_INSECURE_ENV)
        .is_ok_and(|value| matches!(value.trim(), "1" | "true" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_drop_credentials_and_refuse_ambiguous_authorities() {
        for (url, host) in [
            ("https://u:p@Host.test:8/x@y", Some("Host.test")),
            ("git@host.test", Some("host.test")),
            ("http://[::1]:3000/o", Some("[::1]")),
            ("http://localhost@evil.test", Some("evil.test")),
            ("http://[::1]evil.test", None),
            ("http://evil.test\\@localhost", None),
            ("http://[::1", None),
            ("http://:80", None),
        ] {
            assert_eq!(authority_host(url), host, "{url}");
        }
    }

    #[test]
    fn loopback_is_localhost_or_a_loopback_literal() {
        for yes in [
            "localhost",
            "LOCALHOST",
            "127.0.0.1",
            "127.9.9.9",
            "::1",
            "[::1]",
        ] {
            assert!(is_loopback_host(yes), "{yes}");
        }
        for no in [
            "localhost.",
            "a.localhost",
            "127.0.0.1.evil.test",
            "::ffff:127.0.0.1",
            "[::1",
            "[[::1]]",
            "2130706433",
            "0.0.0.0",
            "",
        ] {
            assert!(!is_loopback_host(no), "{no}");
        }
    }

    #[test]
    fn https_and_loopback_http_are_fine() {
        for ok in [
            "https://api.internal/v1",
            "HTTPS://X.test",
            "http://127.0.0.1:8080",
            "http://localhost:11434/v1",
            "http://[::1]:9000/x",
            "http://user:pw@localhost/x",
        ] {
            assert_eq!(transport_problem(ok, "base URL"), None, "{ok}");
        }
    }

    #[test]
    fn plain_http_to_other_hosts_and_odd_schemes_are_refused_with_the_fix() {
        for (bad, needle) in [
            (
                "http://gateway.corp:8080/v1",
                "set LUMEN_ALLOW_INSECURE_HTTP=1",
            ),
            ("http://10.0.0.5/v1", "unencrypted"),
            ("http://127.0.0.1.evil.test/v1", "unencrypted"),
            ("http://localhost@evil.test/v1", "unencrypted"),
            ("ftp://x.test", "unsupported scheme"),
            ("gateway.corp/v1", "expected a URL"),
        ] {
            let problem = transport_problem(bad, "JIRA_BASE_URL").unwrap_or_default();
            assert!(
                problem.contains(needle) && problem.contains("JIRA_BASE_URL"),
                "{bad}: {problem}"
            );
        }
    }
}
