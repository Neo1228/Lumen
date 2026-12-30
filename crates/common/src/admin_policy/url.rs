//! How policy rules are matched against hosts and base URLs.

/// `rule` is a host name, or `*.domain` for any host under it.
pub(crate) fn host_matches(rule: &str, host: &str) -> bool {
    match rule.strip_prefix("*.") {
        Some(domain) => host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.')),
        None => rule == host,
    }
}

pub(super) struct Url {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

impl Url {
    /// Strict: credentials, backslashes, dot segments and escapes are refused, since each can make
    /// a URL reach somewhere other than it reads.
    pub(super) fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.trim().split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "https" => 443,
            "http" => 80,
            _ => return None,
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if authority.contains(['@', '\\', '%', ' '])
            || path.contains(['\\', '%'])
            || path.split('/').any(|part| part == ".." || part == ".")
        {
            return None;
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => {
                let (host, after) = v6.split_once(']')?;
                (host, after.strip_prefix(':'))
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let port = match port {
            Some(port) => port.parse().ok()?,
            None => default_port,
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        (!host.is_empty()).then(|| Self {
            scheme,
            host,
            port,
            path: path.trim_end_matches('/').to_owned(),
        })
    }
}

/// Whether `url` is `base` or a path under it, on the same scheme, host and port.
pub(super) fn url_within(base: &str, url: &str) -> bool {
    let (Some(base), Some(url)) = (Url::parse(base), Url::parse(url)) else {
        return false;
    };
    base.scheme == url.scheme
        && base.port == url.port
        && host_matches(&base.host, &url.host)
        && url
            .path
            .strip_prefix(&base.path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub(super) fn without_userinfo(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (authority, tail) = rest.split_at(end);
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            format!("{scheme}://{host}{tail}")
        }
        None => url.to_owned(),
    }
}
