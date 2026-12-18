//! Release feed check for the About pane: one bounded GET against the configured
//! releases URL, parsed from GitHub-style or minimal JSON, or a plain-text version.

use std::time::Duration;

use serde::Deserialize;

use crate::error::IntegrationsError;
use crate::http;

/// Bound for one release feed request.
const TIMEOUT: Duration = Duration::from_secs(10);

/// What a release feed says the newest version is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseFeed {
    pub version: String,
    pub url: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct JsonFeed {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    notes: String,
}

/// True for an `http://` or `https://` URL with a non-empty host and no whitespace or control
/// characters: the only release-feed URLs accepted for a network request.
pub fn valid_release_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        !rest.is_empty()
            && !rest.starts_with('/')
            && !url.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    })
}

/// Fetch and parse the release feed at `url`. Only `http://` and `https://` are accepted.
pub fn fetch(url: &str) -> Result<ReleaseFeed, String> {
    fetch_typed(url).map_err(String::from)
}

/// Typed implementation of [`fetch`].
pub fn fetch_typed(url: &str) -> Result<ReleaseFeed, IntegrationsError> {
    let trimmed = url.trim();
    if !valid_release_url(trimmed) {
        return Err(IntegrationsError::Config(
            "Releases URL must start with http:// or https://".to_owned(),
        ));
    }
    let agent = http::agent(TIMEOUT, TIMEOUT);
    let (status, body) = http::finish(
        "Update check",
        agent
            .get(trimmed)
            .header("Accept", "application/json, text/plain")
            .call(),
    )?;
    if !(200..300).contains(&status) {
        return Err(IntegrationsError::Http(format!(
            "Update check failed: HTTP {status}"
        )));
    }
    parse_feed(&body)
}

/// Parse a GitHub-style release JSON object, a minimal `{"version": ...}` object, or a plain
/// text body whose first non-empty line names the version.
pub fn parse_feed(body: &str) -> Result<ReleaseFeed, IntegrationsError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(IntegrationsError::Config(
            "Release feed is empty".to_owned(),
        ));
    }
    if trimmed.starts_with('{')
        && let Ok(feed) = serde_json::from_str::<JsonFeed>(trimmed)
    {
        let version = first_nonempty(&[&feed.tag_name, &feed.version]);
        if version.is_empty() {
            return Err(IntegrationsError::Config(
                "Release feed has no version".to_owned(),
            ));
        }
        let url = first_nonempty(&[&feed.html_url, &feed.url]);
        let notes = first_nonempty(&[&feed.notes, &feed.body, &feed.name]);
        return Ok(ReleaseFeed {
            version: clean_version(&version),
            url,
            notes,
        });
    }
    let line = trimmed
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let value = line
        .split_once('=')
        .or_else(|| line.split_once(':'))
        .map_or(line, |(_, value)| value.trim());
    let version = clean_version(value);
    if version.is_empty() || !version.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Err(IntegrationsError::Config(
            "Release feed has no version".to_owned(),
        ));
    }
    Ok(ReleaseFeed {
        version,
        url: String::new(),
        notes: String::new(),
    })
}

fn first_nonempty(values: &[&str]) -> String {
    values
        .iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_owned()
}

fn clean_version(raw: &str) -> String {
    let value = raw.trim();
    let value = value
        .strip_prefix('v')
        .or_else(|| value.strip_prefix('V'))
        .unwrap_or(value);
    value.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_style_release_json() {
        let feed = parse_feed(
            r#"{"tag_name":"v0.2.0","html_url":"https://example.test/r/0.2.0","body":"Notes"}"#,
        );
        assert_eq!(
            feed,
            Ok(ReleaseFeed {
                version: "0.2.0".to_owned(),
                url: "https://example.test/r/0.2.0".to_owned(),
                notes: "Notes".to_owned(),
            })
        );
    }

    #[test]
    fn parses_minimal_json_and_plain_text() {
        let minimal = parse_feed(r#"{"version":"1.4.0","url":"https://example.test/1.4.0"}"#);
        assert_eq!(minimal.map(|feed| feed.version), Ok("1.4.0".to_owned()));
        let plain = parse_feed("version: v2.0.0\n");
        assert_eq!(plain.map(|feed| feed.version), Ok("2.0.0".to_owned()));
        assert!(parse_feed("   ").is_err());
        assert!(parse_feed("{\"name\":\"no version\"}").is_err());
        assert!(parse_feed("no digits here").is_err());
    }

    #[test]
    fn rejects_non_http_urls() {
        assert!(fetch("file:///tmp/releases.json").is_err());
        assert!(fetch("not a url").is_err());
    }

    #[test]
    fn typed_errors_keep_the_same_text() {
        let err = fetch_typed("file:///tmp/releases.json").unwrap_err();
        assert!(matches!(err, IntegrationsError::Config(_)));
        assert_eq!(
            err.to_string(),
            "Releases URL must start with http:// or https://"
        );
        let parse = parse_feed("   ").unwrap_err();
        assert_eq!(parse.to_string(), "Release feed is empty");
    }
}
