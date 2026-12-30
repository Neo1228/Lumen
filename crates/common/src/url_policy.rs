//! Where credentials may be sent: `https://`, or plain `http://` only to the local machine.
//!
//! API keys, Jira tokens and the like go out in request headers. Over `http://` to another host they cross
//! the network readable by anyone on the path, so base URLs from the environment or a config file are
//! checked here. A network that really is trusted (an internal gateway without TLS) opts in with
//! [`ALLOW_INSECURE_ENV`].

/// Environment variable that accepts plain `http://` base URLs for non-loopback hosts.
pub const ALLOW_INSECURE_ENV: &str = "LUMEN_ALLOW_INSECURE_HTTP";

/// The host part of `http(s)://host[:port]/...`, without credentials, port or IPv6 brackets.
fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next()?,
        None => authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host),
    };
    (!host.is_empty()).then_some(host)
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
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
            let loopback = host_of(url).is_some_and(is_loopback_host);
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
