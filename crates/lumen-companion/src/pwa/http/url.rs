//! Percent-decoding and query-string lookup.

use std::borrow::Cow;

use lumen_common::percent;

/// Decode `%XX` escapes (and `+` as space when `plus_as_space`). `None` on a broken escape or
/// invalid UTF-8. Input without escapes is returned borrowed, so the common path never allocates.
pub(crate) fn percent_decode(input: &str, plus_as_space: bool) -> Option<Cow<'_, str>> {
    percent::decode_strict(input, plus_as_space).ok()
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
