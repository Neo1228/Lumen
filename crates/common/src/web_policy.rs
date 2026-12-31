//! Outbound fetch policy shared by the `web_fetch` tool and HTTP helpers.
//!
//! Strict by default: only `http://` and `https://`, no credentials in the URL, and the host must
//! resolve to public addresses only. Loopback, private, link-local, carrier-grade NAT, multicast,
//! broadcast, documentation and unspecified ranges are refused after DNS resolution, so names
//! such as `localhost`, `2130706433` and `[::ffff:127.0.0.1]` cannot reach the local machine or its
//! metadata services. Redirects must be re-validated by the caller on every hop.

pub use crate::text::ellipsize_chars as truncate_chars;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

/// Default redirect limit followed by a fetch.
pub const MAX_REDIRECTS: usize = 5;
/// Default response body cap in bytes.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Default extracted text cap in characters.
pub const MAX_TEXT_CHARS: usize = 40_000;
/// Default whole-request budget.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
/// Default connect budget.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Fetch limits and budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchLimits {
    pub max_redirects: usize,
    pub max_bytes: u64,
    pub max_chars: usize,
    pub timeout: Duration,
    pub connect_timeout: Duration,
}

impl Default for FetchLimits {
    fn default() -> Self {
        Self {
            max_redirects: MAX_REDIRECTS,
            max_bytes: MAX_BYTES,
            max_chars: MAX_TEXT_CHARS,
            timeout: DEFAULT_TIMEOUT,
            connect_timeout: CONNECT_TIMEOUT,
        }
    }
}

/// A validated URL: scheme, host, port and the request target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedUrl {
    /// Lowercase scheme (`http` or `https`).
    pub scheme: String,
    /// Host without IPv6 brackets and without a trailing dot (lowercase).
    pub host: String,
    /// Effective port (80/443 when absent).
    pub port: u16,
    /// Path and query, starting with `/`.
    pub target: String,
    /// Resolved addresses that passed the policy.
    pub addrs: Vec<SocketAddr>,
    /// The URL with scheme, host and port, without fragment.
    pub normalized: String,
}

/// True when `ip` is not a public unicast address.
#[must_use]
pub(crate) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => is_blocked_v6(v6),
    }
}

fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let first = octets[0];
    let second = octets[1];
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
        || first == 0
        || (first == 100 && (64..=127).contains(&second))
        || (first == 192 && second == 0 && octets[2] == 0)
        || (first == 198 && matches!(second, 18 | 19))
        || first >= 240
}

fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_v4(v4);
    }
    let segments = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
        || segments[0] == 0x2001 && segments[1] == 0x0db8
        || segments[0] == 0x0064 && segments[1] == 0xff9b
}

/// Why a URL was refused, as one sentence for the tool result.
fn refuse(url: &str, reason: &str) -> String {
    format!("refused {url}: {reason}")
}

/// Parse `scheme://host[:port][/path][?query]` without accepting userinfo, control characters,
/// odd schemes, empty hosts or non-numeric ports. A trailing dot and host case are normalised.
pub fn split_url(raw: &str) -> Result<(String, String, Option<u16>, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(refuse(raw, "URL contains whitespace or control characters"));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(refuse(raw, "URL must start with http:// or https://"));
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return Err(refuse(
            raw,
            &format!("unsupported scheme '{scheme}://' (only http:// and https:// are allowed)"),
        ));
    }
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, target) = match rest.find(['/', '?']) {
        Some(at) => (&rest[..at], rest[at..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = split_authority(raw, authority)?;
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(refuse(raw, "loopback host names are not allowed"));
    }
    let target = if target.starts_with('/') {
        target
    } else {
        format!("/{target}")
    };
    Ok((scheme, host, port, target))
}

/// The host, lowercase without brackets or trailing dot, and port of `host[:port]` as it stands
/// in `raw`. Credentials, odd spellings and non-numeric ports are refused.
pub(crate) fn split_authority(raw: &str, authority: &str) -> Result<(String, Option<u16>), String> {
    if authority.is_empty() {
        return Err(refuse(raw, "URL has no host"));
    }
    if authority
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(refuse(raw, "URL contains whitespace or control characters"));
    }
    if authority.contains('@') {
        return Err(refuse(raw, "URL must not carry credentials"));
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, tail)) = bracketed.split_once(']') else {
            return Err(refuse(raw, "unclosed IPv6 host bracket"));
        };
        let port = match tail {
            "" => None,
            tail => {
                let Some(port) = tail.strip_prefix(':') else {
                    return Err(refuse(raw, "invalid authority after IPv6 host"));
                };
                Some(parse_port(raw, port)?)
            }
        };
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err(refuse(raw, "IPv6 hosts must be bracketed"));
        }
        (host, Some(parse_port(raw, port)?))
    } else {
        (authority, None)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err(refuse(raw, "URL has no host"));
    }
    if host.starts_with('.') || host.contains("..") {
        return Err(refuse(raw, "invalid host name"));
    }
    if is_ambiguous_numeric_host(&host) {
        return Err(refuse(raw, "ambiguous numeric host is not allowed"));
    }
    Ok((host, port))
}

/// Reject decimal, octal and hexadecimal IPv4 spellings other than a canonical dotted quad.
/// Resolution of such spellings differs between libc and other parsers, which is a classic SSRF
/// bypass; a canonical dotted quad still goes through the address check.
fn is_ambiguous_numeric_host(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    if labels
        .iter()
        .any(|label| label.len() > 2 && label[..2].eq_ignore_ascii_case("0x"))
    {
        return true;
    }
    let all_digits = labels
        .iter()
        .all(|label| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit()));
    if !all_digits {
        return false;
    }
    if labels.len() == 4
        && labels.iter().all(|label| {
            label.len() <= 3
                && (label.len() == 1 || !label.starts_with('0'))
                && label.parse::<u16>().is_ok_and(|part| part <= 255)
        })
    {
        return false;
    }
    true
}

fn parse_port(raw: &str, port: &str) -> Result<u16, String> {
    if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(refuse(raw, "invalid port"));
    }
    let port = port
        .parse::<u16>()
        .map_err(|_err| refuse(raw, "invalid port"))?;
    if port == 0 {
        return Err(refuse(raw, "invalid port"));
    }
    Ok(port)
}

/// Validate `url` and resolve its host. Every resolved address must be public; a name that
/// resolves to both a public and a private address is refused outright.
pub fn validate_url(raw: &str) -> Result<ValidatedUrl, String> {
    validate_url_with(raw, &|host, port| {
        (host, port)
            .to_socket_addrs()
            .map(|addrs| addrs.collect())
            .map_err(|err| format!("could not resolve host '{host}': {err}"))
    })
}

/// Host resolver used by [`validate_url_with`].
pub type HostResolver<'a> = &'a dyn Fn(&str, u16) -> Result<Vec<SocketAddr>, String>;

/// Validate `url` with an explicit host resolver. The returned addresses are the ones the caller
/// must connect to, so a second lookup (which a hostile DNS server could answer differently) is
/// never made: connect to [`ValidatedUrl::addrs`] with the original host for `Host` and TLS SNI.
pub fn validate_url_with(raw: &str, resolver: HostResolver<'_>) -> Result<ValidatedUrl, String> {
    let (scheme, host, port, target) = split_url(raw)?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = port.unwrap_or(default_port);
    let literal = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(&host);
    let addrs: Vec<SocketAddr> = if let Ok(ip) = literal.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        resolver(&host, port).map_err(|err| refuse(raw, &err))?
    };
    if addrs.is_empty() {
        return Err(refuse(raw, "host resolved to no addresses"));
    }
    for addr in &addrs {
        if is_blocked_ip(addr.ip()) {
            return Err(refuse(
                raw,
                &format!("host '{host}' resolves to non-public address {}", addr.ip()),
            ));
        }
    }
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let authority = if port == default_port {
        host_part
    } else {
        format!("{host_part}:{port}")
    };
    let normalized = format!("{scheme}://{authority}{target}");
    Ok(ValidatedUrl {
        scheme,
        host,
        port,
        target,
        addrs,
        normalized,
    })
}

/// Resolve a `Location` header against the current URL. Absolute `http(s)` URLs are returned as
/// given; protocol-relative and path-relative forms are joined to the current origin.
pub fn resolve_redirect(current: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.is_empty() {
        return Err("empty redirect location".to_string());
    }
    if location
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("redirect location contains whitespace or control characters".to_string());
    }
    if location.contains("://") {
        return Ok(location.to_string());
    }
    let (scheme, host, port, _target) = split_url(current)?;
    if location.starts_with("//") {
        return Ok(format!("{scheme}:{location}"));
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    let port = port.unwrap_or(default_port);
    let authority = if port == default_port {
        host_part
    } else {
        format!("{host_part}:{port}")
    };
    if location.starts_with('/') {
        Ok(format!("{scheme}://{authority}{location}"))
    } else {
        let base_path = current
            .split_once("://")
            .map(|(_, rest)| rest.split(['?', '#']).next().unwrap_or("/"))
            .map(|rest| match rest.find('/') {
                Some(at) => &rest[at..],
                None => "/",
            })
            .unwrap_or("/");
        let dir = match base_path.rfind('/') {
            Some(at) => &base_path[..=at],
            None => "/",
        };
        Ok(format!("{scheme}://{authority}{dir}{location}"))
    }
}

/// Response content types that carry readable text. Binary types are refused.
#[must_use]
pub fn readable_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        mime.as_str(),
        "text/plain"
            | "text/html"
            | "text/markdown"
            | "text/x-markdown"
            | "application/xhtml+xml"
            | "application/json"
            | "text/csv"
            | "text/tab-separated-values"
            | "text/xml"
            | "application/xml"
    )
}

/// Whether a response content type is HTML (uses readable extraction).
#[must_use]
pub fn is_html_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(mime.as_str(), "text/html" | "application/xhtml+xml")
}

/// Readable text extracted from an HTML document: the title (when present) and the body text
/// with scripts, styles, templates and comments removed, block tags turned into line breaks and
/// entities decoded. Whitespace is collapsed per line and blank lines are squeezed.
#[must_use]
pub fn extract_readable(html: &str) -> (Option<String>, String) {
    let title = extract_title(html);
    let mut out = String::with_capacity(html.len() / 2);
    let bytes = html.as_bytes();
    let mut i = 0usize;
    let mut in_skip: Option<&'static str> = None;
    while i < bytes.len() {
        let ch = html[i..].chars().next().unwrap_or('\0');
        if in_skip.is_none() && ch == '<' {
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i += 4 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            let Some(close) = html[i..].find('>') else {
                break;
            };
            let tag_text = &html[i + 1..i + close];
            let tag_name = tag_text
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let closing = tag_text.starts_with('/');
            match tag_name.as_str() {
                "script" => {
                    if !closing && !tag_text.ends_with('/') {
                        in_skip = Some("</script");
                    }
                }
                "style" => {
                    if !closing && !tag_text.ends_with('/') {
                        in_skip = Some("</style");
                    }
                }
                "template" => {
                    if !closing && !tag_text.ends_with('/') {
                        in_skip = Some("</template");
                    }
                }
                "noscript" => {
                    if !closing && !tag_text.ends_with('/') {
                        in_skip = Some("</noscript");
                    }
                }
                _ if !closing => {
                    if matches!(
                        tag_name.as_str(),
                        "p" | "div"
                            | "section"
                            | "article"
                            | "main"
                            | "header"
                            | "footer"
                            | "aside"
                            | "nav"
                            | "table"
                            | "tr"
                            | "ul"
                            | "ol"
                            | "blockquote"
                            | "pre"
                            | "h1"
                            | "h2"
                            | "h3"
                            | "h4"
                            | "h5"
                            | "h6"
                            | "title"
                    ) {
                        out.push('\n');
                    } else if matches!(tag_name.as_str(), "li") {
                        out.push_str("\n- ");
                    } else if matches!(tag_name.as_str(), "br" | "hr") {
                        out.push('\n');
                    } else if matches!(tag_name.as_str(), "td" | "th") {
                        out.push(' ');
                    }
                }
                _ => {
                    if matches!(
                        tag_name.as_str(),
                        "p" | "div"
                            | "section"
                            | "article"
                            | "main"
                            | "header"
                            | "footer"
                            | "aside"
                            | "nav"
                            | "table"
                            | "tr"
                            | "ul"
                            | "ol"
                            | "blockquote"
                            | "pre"
                            | "h1"
                            | "h2"
                            | "h3"
                            | "h4"
                            | "h5"
                            | "h6"
                            | "li"
                            | "title"
                    ) {
                        out.push('\n');
                    }
                }
            }
            i += close + 1;
            continue;
        }
        if let Some(needle) = in_skip {
            if ch == '<' {
                let lower = html[i..].to_ascii_lowercase();
                if lower.starts_with(needle)
                    && let Some(end) = html[i..].find('>')
                {
                    i += end + 1;
                    in_skip = None;
                    continue;
                }
            }
            i += ch.len_utf8();
            continue;
        }
        if ch == '&'
            && let Some((decoded, used)) = decode_entity(&html[i..])
        {
            out.push_str(&decoded);
            i += used;
            continue;
        }
        if ch != '\r' {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    (title, squeeze_lines(&out))
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after = lower[start..].find('>')? + start + 1;
    let end = lower[after..].find("</title>")? + after;
    let raw = html.get(after..end)?;
    let decoded = decode_entities(raw);
    let clean = squeeze_lines(&decoded).replace('\n', " ");
    let clean = clean.trim().to_string();
    (!clean.is_empty()).then(|| truncate_chars(&clean, 200))
}

/// Decode the entity subset that appears in prose and attributes; unknown entities stay as written.
fn decode_entity(text: &str) -> Option<(String, usize)> {
    let semi = text.find(';')?;
    if !(2..=12).contains(&semi) {
        return None;
    }
    let body = &text[1..semi];
    let decoded = match body {
        "amp" | "AMP" => "&".to_string(),
        "lt" | "LT" => "<".to_string(),
        "gt" | "GT" => ">".to_string(),
        "quot" | "QUOT" => "\"".to_string(),
        "apos" => "'".to_string(),
        "nbsp" => " ".to_string(),
        "mdash" => "—".to_string(),
        "ndash" => "–".to_string(),
        "hellip" => "…".to_string(),
        "copy" => "©".to_string(),
        "reg" => "®".to_string(),
        "trade" => "™".to_string(),
        "rsquo" => "’".to_string(),
        "lsquo" => "‘".to_string(),
        "rdquo" => "”".to_string(),
        "ldquo" => "“".to_string(),
        _ => {
            let digits = body.strip_prefix('#')?;
            let code = if let Some(hex) = digits
                .strip_prefix('x')
                .or_else(|| digits.strip_prefix('X'))
            {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                digits.parse::<u32>().ok()?
            };
            char::from_u32(code)?.to_string()
        }
    };
    Some((decoded, semi + 1))
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap_or('\0');
        if ch == '&'
            && let Some((decoded, used)) = decode_entity(&text[i..])
        {
            out.push_str(&decoded);
            i += used;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn squeeze_lines(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let mut line = String::new();
        let mut last_space = false;
        for ch in raw.chars() {
            if ch == '\u{00a0}' || ch == ' ' || ch == '\t' {
                if !last_space {
                    line.push(' ');
                    last_space = true;
                }
            } else {
                line.push(ch);
                last_space = false;
            }
        }
        let line = line.trim().to_string();
        if line.is_empty() && lines.last().is_none_or(String::is_empty) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// Resolver that answers every name with already validated addresses, so a second DNS answer
/// cannot redirect the connection.
#[derive(Debug)]
pub struct PinnedResolver {
    /// The addresses the URL validation accepted.
    pub addrs: Vec<SocketAddr>,
}

impl ureq::unversioned::resolver::Resolver for PinnedResolver {
    fn resolve(
        &self,
        _uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let mut out = self.empty();
        for addr in self.addrs.iter().take(16) {
            out.push(*addr);
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_allow_only_http_and_https_without_credentials() {
        assert!(split_url("https://public.test/a?b=c").is_ok());
        assert!(split_url("http://public.test:8080/x").is_ok());
        for bad in [
            "file:///etc/passwd",
            "ftp://public.test/",
            "javascript:alert(1)",
            "public.test/path",
            "https://user:pass@public.test/",
            "https://public.test@127.0.0.1/",
            "https://exa mple.com/",
            "https://public.test:0/",
            "https://public.test:99999/",
            "https:///nohost",
            "http://localhost/",
            "http://a.localhost/",
        ] {
            assert!(split_url(bad).is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn blocked_ranges_cover_loopback_private_link_local_and_aliases() {
        for ip in [
            "127.0.0.1",
            "127.10.20.30",
            "0.0.0.0",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            let parsed = ip.parse::<IpAddr>().unwrap();
            assert!(is_blocked_ip(parsed), "{ip} should be blocked");
        }
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "2606:4700:4700::1111",
        ] {
            let parsed = ip.parse::<IpAddr>().unwrap();
            assert!(!is_blocked_ip(parsed), "{ip} should be allowed");
        }
    }

    #[test]
    fn numeric_host_aliases_are_refused_after_resolution_or_parse() {
        for bad in [
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[fe80::1]/",
        ] {
            match validate_url(bad) {
                Err(_) => {}
                Ok(url) => {
                    assert!(
                        url.addrs.iter().all(|addr| is_blocked_ip(addr.ip())),
                        "{bad} resolved to public addresses: {url:?}"
                    );
                }
            }
            // Loopback names are refused before DNS.
            if bad.contains("127.0.0.1") || bad.contains("2130706433") || bad.contains("::1") {
                assert!(validate_url(bad).is_err(), "{bad} was accepted");
            }
        }
    }

    #[test]
    fn redirects_resolve_relative_locations_on_the_same_origin() {
        let base = "https://public.test/docs/page.html?x=1";
        assert_eq!(
            resolve_redirect(base, "/next").unwrap(),
            "https://public.test/next"
        );
        assert_eq!(
            resolve_redirect(base, "other.html").unwrap(),
            "https://public.test/docs/other.html"
        );
        assert_eq!(
            resolve_redirect(base, "//other.test/y").unwrap(),
            "https://other.test/y"
        );
        assert_eq!(
            resolve_redirect(base, "http://plain.test/z").unwrap(),
            "http://plain.test/z"
        );
        assert!(resolve_redirect(base, "  ").is_err());
    }

    #[test]
    fn html_extraction_drops_scripts_styles_and_keeps_readable_text() {
        let html = r#"<!doctype html><html><head><title>Test &amp; Page</title>
            <style>body { color: red }</style><script>alert("x")</script></head>
            <body><h1>Heading</h1><p>Hello <b>world</b> &mdash; &#x4e16;&#30028;.</p>
            <ul><li>one</li><li>two</li></ul><!-- comment --><p>End&nbsp;here</p></body></html>"#;
        let (title, text) = extract_readable(html);
        assert_eq!(title.as_deref(), Some("Test & Page"));
        assert!(!text.contains("alert"), "{text}");
        assert!(!text.contains("color: red"), "{text}");
        assert!(!text.contains("comment"), "{text}");
        assert!(text.contains("Heading"), "{text}");
        assert!(text.contains("Hello world — 世界."), "{text}");
        assert!(text.contains("- one"), "{text}");
        assert!(text.contains("End here"), "{text}");
    }

    #[test]
    fn content_type_filter_accepts_text_and_rejects_binary() {
        assert!(readable_content_type("text/html; charset=utf-8"));
        assert!(readable_content_type("text/plain"));
        assert!(readable_content_type("application/json"));
        assert!(readable_content_type("application/xhtml+xml"));
        assert!(!readable_content_type("image/png"));
        assert!(!readable_content_type("application/octet-stream"));
        assert!(!readable_content_type("application/pdf"));
        assert!(is_html_type("text/html; charset=utf-8"));
        assert!(!is_html_type("text/plain"));
    }
}
