//! Device authentication: bearer/cookie tokens, same-origin checks, cookie construction.

pub(crate) mod pairing;
pub(crate) mod token;

pub(crate) use pairing::{PairFailures, handle_pair, handle_pair_page};

use super::http::{Header, Headers};
use super::inner::Inner;
use token::TokenHashes;

pub(crate) const DEVICE_COOKIE: &str = "lumen_device";
const MAX_TOKEN_BYTES: usize = 256;
/// Longest base64 `Authorization: Basic` credential accepted, in bytes.
const MAX_BASIC_B64_BYTES: usize = 1024;
/// 30 days.
const COOKIE_MAX_AGE_SECS: u64 = 2_592_000;

/// Attributes every device cookie carries. `HttpOnly`: page scripts never see the token.
/// `SameSite=Strict`: the browser sends it only from this site's own pages, so no cross-site
/// request (a form post, an image, a link from another site) rides on a paired device. `Path=/`
/// with no `Domain`: host-only. A cookie answered over HTTPS also gets `Secure`.
fn cookie_attributes(secure: bool) -> &'static str {
    if secure {
        "HttpOnly; Secure; SameSite=Strict; Path=/"
    } else {
        "HttpOnly; SameSite=Strict; Path=/"
    }
}

/// `Set-Cookie` value that installs the device token (`secure`: see [`Inner::cookies_secure`]).
pub(crate) fn session_cookie(token: &str, secure: bool) -> String {
    format!(
        "{DEVICE_COOKIE}={token}; {}; Max-Age={COOKIE_MAX_AGE_SECS}",
        cookie_attributes(secure)
    )
}

/// `Set-Cookie` value that clears the device token. It repeats the attributes it was set with:
/// a browser matches the cookie by name, domain and path, but a `Secure` clear is also what a
/// `Secure` cookie needs to be overwritten from an HTTPS response.
pub(crate) fn clearing_cookie(secure: bool) -> String {
    format!("{DEVICE_COOKIE}=; {}; Max-Age=0", cookie_attributes(secure))
}

/// CSRF guard for state-changing requests: a browser always sends `Origin` on cross-site POSTs,
/// so when it is present it must name this very host. Non-browser clients send none.
pub(crate) fn same_origin_ok(headers: &Headers) -> bool {
    let Some(origin) = headers.first(Header::Origin) else {
        return true;
    };
    let Some(host) = headers.first(Header::Host) else {
        return false;
    };
    let origin = origin.trim();
    let authority = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or(origin);
    let host = host.trim();
    !host.is_empty() && authority.eq_ignore_ascii_case(host)
}

/// Token from the first `Authorization: Bearer <token>` header.
fn bearer_token(headers: &Headers) -> Option<&str> {
    headers.all(Header::Authorization).find_map(|value| {
        let value = value.trim();
        let (scheme, rest) = (value.get(..7)?, value.get(7..)?);
        scheme.eq_ignore_ascii_case("bearer ").then(|| rest.trim())
    })
}

/// Value of the device cookie in any `Cookie` header.
fn cookie_token(headers: &Headers) -> Option<&str> {
    headers.all(Header::Cookie).find_map(|value| {
        value.split(';').find_map(|part| {
            let (key, val) = part.trim().split_once('=')?;
            (key.trim() == DEVICE_COOKIE).then(|| val.trim())
        })
    })
}

/// First `Authorization: Basic <base64(id:token)>` credential.
fn basic_credentials(headers: &Headers) -> Option<(String, String)> {
    let raw = headers.all(Header::Authorization).find_map(|value| {
        let value = value.trim();
        let (scheme, rest) = (value.get(..6)?, value.get(6..)?);
        scheme.eq_ignore_ascii_case("basic ").then(|| rest.trim())
    })?;
    let decoded = base64_decode(raw)?;
    let text = String::from_utf8(decoded).ok()?;
    let (id, token) = text.split_once(':')?;
    Some((id.to_owned(), token.to_owned()))
}

/// Small strict base64 decoder for the Basic challenge (no new dependency, bounded input).
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    if input.len() > MAX_BASIC_B64_BYTES || !input.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    for quad in input.as_bytes().as_chunks::<4>().0 {
        let mut acc = 0u32;
        let mut padding = 0usize;
        for (index, byte) in quad.iter().enumerate() {
            let value = match byte {
                b'=' => {
                    padding += 1;
                    0
                }
                _ => TABLE.iter().position(|candidate| candidate == byte)? as u32,
            };
            acc |= value << (18 - 6 * index);
        }
        if padding > 2 {
            return None;
        }
        out.extend_from_slice(&acc.to_be_bytes()[1..]);
    }
    let padding = input
        .as_bytes()
        .iter()
        .rev()
        .take_while(|byte| **byte == b'=')
        .count();
    out.truncate(out.len().saturating_sub(padding));
    Some(out)
}

/// Id of the paired device that sent this request, if its token is valid.
pub(crate) fn authenticate(inner: &Inner, headers: &Headers) -> Option<String> {
    let now = lumen_core::timeutil::now_secs();
    if let Some(token) = bearer_token(headers).or_else(|| cookie_token(headers)) {
        if token.is_empty() || token.len() > MAX_TOKEN_BYTES {
            return None;
        }
        return inner.devices.authenticate(&TokenHashes::of(token), now);
    }
    // Basic carries a reusable secret, so it is never accepted on a network-reachable plain-HTTP
    // listener: only loopback or the explicit --insecure-http opt-in.
    if !inner.basic_auth_allowed() {
        return None;
    }
    let (id, token) = basic_credentials(headers)?;
    if id.is_empty() || token.is_empty() || token.len() > MAX_TOKEN_BYTES {
        return None;
    }
    inner
        .devices
        .authenticate_basic(&id, &TokenHashes::of(&token), now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(Header, &str)]) -> Headers {
        pairs
            .iter()
            .fold(Headers::default(), |headers, (name, value)| {
                headers.with(*name, value)
            })
    }

    #[test]
    fn cookies_are_http_only_strict_and_scoped() {
        let set = session_cookie("tok", false);
        assert!(set.starts_with("lumen_device=tok;"));
        for flag in ["HttpOnly", "SameSite=Strict", "Path=/", "Max-Age=2592000"] {
            assert!(set.contains(flag), "{flag} missing in {set}");
        }
        assert!(
            !set.contains("Secure"),
            "plain HTTP must not get Secure: {set}"
        );
        assert!(!set.contains("Domain"), "host-only: {set}");
        let clear = clearing_cookie(false);
        assert!(clear.starts_with("lumen_device=;"));
        assert!(clear.contains("Max-Age=0") && clear.contains("HttpOnly"));
        assert!(clear.contains("SameSite=Strict"), "{clear}");
    }

    #[test]
    fn secure_cookies_carry_every_other_attribute_too() {
        for cookie in [session_cookie("tok", true), clearing_cookie(true)] {
            for flag in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
                assert!(cookie.contains(flag), "{flag} missing in {cookie}");
            }
        }
    }

    #[test]
    fn same_origin_allows_missing_origin_and_matching_host() {
        assert!(same_origin_ok(&headers(&[])));
        let host = (Header::Host, "127.0.0.1:7341");
        assert!(same_origin_ok(&headers(&[
            (Header::Origin, "http://127.0.0.1:7341"),
            host
        ])));
        assert!(same_origin_ok(&headers(&[
            (Header::Origin, "https://127.0.0.1:7341"),
            host
        ])));
        assert!(same_origin_ok(&headers(&[
            (Header::Origin, "http://127.0.0.1:7341"),
            (Header::Host, "127.0.0.1:7341")
        ])));
        // The authority compare is case-insensitive; the scheme prefix is matched exactly.
        assert!(same_origin_ok(&headers(&[
            (Header::Origin, "http://LOCALHOST:1"),
            (Header::Host, "localhost:1")
        ])));
        assert!(same_origin_ok(&headers(&[
            (Header::Origin, "127.0.0.1:7341"),
            host
        ])));
    }

    #[test]
    fn same_origin_rejects_foreign_origin_and_missing_host() {
        let host = (Header::Host, "127.0.0.1:7341");
        assert!(!same_origin_ok(&headers(&[
            (Header::Origin, "http://evil.example"),
            host
        ])));
        assert!(!same_origin_ok(&headers(&[
            (Header::Origin, "http://127.0.0.1:7342"),
            host
        ])));
        assert!(!same_origin_ok(&headers(&[(
            Header::Origin,
            "http://127.0.0.1:7341"
        )])));
        assert!(!same_origin_ok(&headers(&[(Header::Origin, "null"), host])));
        assert!(!same_origin_ok(&headers(&[
            (Header::Origin, "HTTP://127.0.0.1:7341"),
            host
        ])));
        assert!(!same_origin_ok(&headers(&[
            (Header::Origin, "http://"),
            (Header::Host, "")
        ])));
    }

    #[test]
    fn bearer_is_case_insensitive_and_skips_other_schemes() {
        assert_eq!(
            bearer_token(&headers(&[(Header::Authorization, "Bearer abc")])),
            Some("abc")
        );
        assert_eq!(
            bearer_token(&headers(&[(Header::Authorization, "bEaReR   abc  ")])),
            Some("abc")
        );
        assert_eq!(
            bearer_token(&headers(&[
                (Header::Authorization, "Basic Zm9v"),
                (Header::Authorization, "Bearer second"),
            ])),
            Some("second")
        );
        assert_eq!(
            bearer_token(&headers(&[(Header::Authorization, "Bearer")])),
            None
        );
        assert_eq!(
            bearer_token(&headers(&[(Header::Authorization, "Token abc")])),
            None
        );
        assert_eq!(bearer_token(&headers(&[])), None);
    }

    #[test]
    fn basic_credentials_decode_and_reject_bad_input() {
        assert_eq!(
            basic_credentials(&headers(&[(
                Header::Authorization,
                "Basic ZGV2aWNlOnR3MA=="
            )])),
            Some(("device".to_owned(), "tw0".to_owned()))
        );
        assert_eq!(
            basic_credentials(&headers(&[(Header::Authorization, "Basic !!!!")])),
            None
        );
        assert_eq!(basic_credentials(&headers(&[])), None);
    }

    #[test]
    fn cookie_token_scans_all_cookie_headers() {
        assert_eq!(
            cookie_token(&headers(&[(Header::Cookie, "a=1; lumen_device=t0k ; b=2")])),
            Some("t0k")
        );
        assert_eq!(
            cookie_token(&headers(&[
                (Header::Cookie, "a=1"),
                (Header::Cookie, "lumen_device=second")
            ])),
            Some("second")
        );
        assert_eq!(
            cookie_token(&headers(&[(Header::Cookie, "lumen_device2=x; other")])),
            None
        );
        assert_eq!(cookie_token(&headers(&[])), None);
    }
}
