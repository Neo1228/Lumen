//! Percent-decoding and query-string lookup.

use std::borrow::Cow;

const fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes (and `+` as space when `plus_as_space`). `None` on a broken escape or
/// invalid UTF-8. Input without escapes is returned borrowed, so the common path never allocates.
pub(crate) fn percent_decode(input: &str, plus_as_space: bool) -> Option<Cow<'_, str>> {
    let needs_decoding = input
        .bytes()
        .any(|b| b == b'%' || (plus_as_space && b == b'+'));
    if !needs_decoding {
        return Some(Cow::Borrowed(input));
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = *bytes.get(index)?;
        match byte {
            b'%' => {
                let hi = hex_val(*bytes.get(index + 1)?)?;
                let lo = hex_val(*bytes.get(index + 2)?)?;
                out.push(hi * 16 + lo);
                index += 3;
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                index += 1;
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok().map(Cow::Owned)
}

/// First value of `key` in a query string, decoded.
pub(crate) fn query_param<'a>(query: &'a str, key: &str) -> Option<Cow<'a, str>> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .find_map(|pair| {
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(raw_key, true).as_deref() == Some(key))
                .then(|| percent_decode(raw_value, true))
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_borrows_when_nothing_to_decode() {
        assert!(matches!(
            percent_decode("/api/state", false),
            Some(Cow::Borrowed(_))
        ));
        assert!(matches!(
            percent_decode("a+b", false),
            Some(Cow::Borrowed("a+b"))
        ));
    }

    #[test]
    fn decode_handles_escapes_and_plus() {
        assert_eq!(
            percent_decode("Test%20Phone", true).as_deref(),
            Some("Test Phone")
        );
        assert_eq!(percent_decode("a+b", true).as_deref(), Some("a b"));
        assert_eq!(percent_decode("%2e%2E", false).as_deref(), Some(".."));
        assert_eq!(percent_decode("%C3%A9", false).as_deref(), Some("é"));
    }

    #[test]
    fn decode_rejects_broken_input() {
        assert_eq!(percent_decode("%", false), None);
        assert_eq!(percent_decode("%4", false), None);
        assert_eq!(percent_decode("%zz", false), None);
        assert_eq!(percent_decode("%ff", false), None, "invalid utf-8");
    }

    #[test]
    fn query_param_finds_first_decoded_value() {
        assert_eq!(
            query_param("code=123456&name=My+Phone", "name").as_deref(),
            Some("My Phone")
        );
        assert_eq!(query_param("a=1&a=2", "a").as_deref(), Some("1"));
        assert_eq!(query_param("&&code=7", "code").as_deref(), Some("7"));
        assert_eq!(query_param("flag", "flag").as_deref(), Some(""));
        assert_eq!(query_param("%63ode=9", "code").as_deref(), Some("9"));
        assert_eq!(query_param("a=1", "b"), None);
        assert_eq!(query_param("", "b"), None);
        assert_eq!(query_param("code=%zz", "code"), None);
    }
}
