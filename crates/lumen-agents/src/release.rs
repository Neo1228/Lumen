//! Latest-release lookup for agent CLIs.
//!
//! Reads the newest version from the registry the catalog names (npm, GitHub releases). One
//! small GET per agent, bounded in time and size, no credentials. The two base URLs are fields of
//! [`Endpoints`] so tests point them at a local server.

use std::io::Read;
use std::time::Duration;

use crate::detect::version_at_least;
use crate::spec::ReleaseSource;

/// Where release metadata is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub npm: String,
    pub github_api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            npm: "https://registry.npmjs.org".to_owned(),
            github_api: "https://api.github.com".to_owned(),
        }
    }
}

const BODY_LIMIT: u64 = 256 * 1024;

/// The newest published version of `source`. `Ok(None)` when the agent has no known source.
///
/// # Errors
/// A message when the registry cannot be reached or answers something unexpected.
pub fn latest_version(
    source: ReleaseSource,
    endpoints: &Endpoints,
) -> Result<Option<String>, String> {
    match source {
        ReleaseSource::None => Ok(None),
        ReleaseSource::Npm(package) => {
            let url = format!("{}/{package}/latest", endpoints.npm.trim_end_matches('/'));
            let body = get(&url)?;
            let value: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| e.to_string())?;
            value
                .get("version")
                .and_then(|v| v.as_str())
                .and_then(clean_version)
                .map(Some)
                .ok_or_else(|| "the registry reply has no version".to_owned())
        }
        ReleaseSource::Github { repo, tag_prefix } => {
            let url = format!(
                "{}/repos/{repo}/releases/latest",
                endpoints.github_api.trim_end_matches('/')
            );
            let body = get(&url)?;
            let value: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| e.to_string())?;
            value
                .get("tag_name")
                .and_then(|v| v.as_str())
                .map(|tag| tag.strip_prefix(tag_prefix).unwrap_or(tag))
                .and_then(clean_version)
                .map(Some)
                .ok_or_else(|| "the release reply has no tag".to_owned())
        }
    }
}

/// `v1.2.3` and `1.2.3-beta.1` as `1.2.3` / `1.2.3-beta.1`; `None` when nothing numeric is left.
fn clean_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    trimmed
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
        .then(|| trimmed.to_owned())
}

/// True when `latest` is a newer stable version than `installed`.
#[must_use]
pub fn is_newer(installed: &str, latest: &str) -> bool {
    !latest.contains('-')
        && latest != installed
        && version_at_least(latest, installed)
        && !version_at_least(installed, latest)
}

fn get(url: &str) -> Result<String, String> {
    let agent = ureq::Agent::new_with_config(
        lumen_common::net_proxy::apply(ureq::Agent::config_builder())
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(8)))
            .timeout_connect(Some(Duration::from_secs(4)))
            .build(),
    );
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "lumen-agent-update-check")
        .call()
        .map_err(|err| err.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the registry answered {status}"));
    }
    let mut text = String::new();
    response
        .body_mut()
        .as_reader()
        .take(BODY_LIMIT)
        .read_to_string(&mut text)
        .map_err(|err| err.to_string())?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Serve `routes` (path, status, body) on a local port, one request per connection.
    fn serve(routes: Vec<(&'static str, u16, &'static str)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                let path = first.split_whitespace().nth(1).unwrap_or("").to_owned();
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok() && line.trim() != "" {
                    line.clear();
                }
                let (status, body) = routes
                    .iter()
                    .find(|(p, _, _)| *p == path)
                    .map_or((404, "{}"), |(_, s, b)| (*s, *b));
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = reader.get_mut().write_all(reply.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn reads_npm_and_github_versions() {
        let base = serve(vec![
            (
                "/@anthropic-ai/claude-code/latest",
                200,
                r#"{"name":"x","version":"2.3.4"}"#,
            ),
            (
                "/repos/o/r/releases/latest",
                200,
                r#"{"tag_name":"rust-v0.9.1"}"#,
            ),
            ("/broken/latest", 200, "not json"),
            ("/gone/latest", 500, "{}"),
        ]);
        let ep = Endpoints {
            npm: base.clone(),
            github_api: base,
        };
        assert_eq!(
            latest_version(ReleaseSource::Npm("@anthropic-ai/claude-code"), &ep),
            Ok(Some("2.3.4".to_owned()))
        );
        assert_eq!(
            latest_version(
                ReleaseSource::Github {
                    repo: "o/r",
                    tag_prefix: "rust-v"
                },
                &ep
            ),
            Ok(Some("0.9.1".to_owned()))
        );
        assert!(latest_version(ReleaseSource::Npm("broken"), &ep).is_err());
        assert!(latest_version(ReleaseSource::Npm("gone"), &ep).is_err());
        assert_eq!(latest_version(ReleaseSource::None, &ep), Ok(None));
    }

    #[test]
    fn newer_means_a_higher_stable_version() {
        assert!(is_newer("2.1.0", "2.1.1"));
        assert!(!is_newer("2.1.1", "2.1.1"));
        assert!(!is_newer("2.2.0", "2.1.9"));
        assert!(!is_newer("2.1.0", "2.2.0-beta.1"));
    }
}
