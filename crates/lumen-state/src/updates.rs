//! Update check for the About pane: a configurable releases URL (environment variable or
//! `updates.json` in the data directory), fetched off the UI thread with `ureq`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

/// Config file holding the optional releases URL.
pub(crate) const CONFIG_FILE: &str = "updates.json";
/// Environment variable that overrides the configured releases URL.
pub(crate) const ENV_URL: &str = "LUMEN_RELEASES_URL";
/// Shown when no releases URL is configured; no network request is made.
pub const NO_CHANNEL: &str = "no update channel configured";
const MAX_BYTES: u64 = 16 * 1024;

/// Result of the last update check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    NoChannel,
    Checking,
    UpToDate {
        current: String,
        latest: String,
    },
    Available {
        current: String,
        latest: String,
        url: String,
    },
    Failed(String),
}

#[derive(Debug, Default)]
pub(crate) struct UpdatesState {
    releases_url: String,
    pub(crate) status: UpdateStatus,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    releases_url: String,
}

impl UpdatesState {
    /// Read `updates.json` from the data directory; missing or damaged files mean no channel.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(CONFIG_FILE);
        let url = fs::metadata(&path)
            .ok()
            .filter(|meta| meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read_to_string(&path).ok())
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .map(|saved| saved.releases_url.trim().to_owned())
            .unwrap_or_default();
        Self {
            releases_url: url,
            status: UpdateStatus::Idle,
        }
    }
}

/// The app version shown in About and compared against the feed.
pub(crate) fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// True when `latest` names a newer dotted numeric version than `current`.
pub(crate) fn version_newer(latest: &str, current: &str) -> bool {
    fn numeric(part: &str) -> u64 {
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        part[..digits].parse::<u64>().unwrap_or(0)
    }
    let mut latest = latest.trim().trim_start_matches(['v', 'V']).split('.');
    let mut current = current.trim().trim_start_matches(['v', 'V']).split('.');
    loop {
        match (latest.next(), current.next()) {
            (None, None) => return false,
            (new, old) => {
                let new = new.map_or(0, numeric);
                let old = old.map_or(0, numeric);
                if new != old {
                    return new > old;
                }
            }
        }
    }
}

impl State {
    /// The releases URL in use: the environment override, else the configured file value.
    #[must_use]
    pub fn releases_url(&self) -> String {
        let env = std::env::var(ENV_URL).unwrap_or_default();
        let env = env.trim();
        if !env.is_empty() {
            return env.to_owned();
        }
        self.updates.releases_url.trim().to_owned()
    }

    /// Configure the releases URL (blank disables update checks) and persist it.
    pub fn set_releases_url(&mut self, url: &str) {
        let trimmed = url.trim().to_owned();
        self.updates.releases_url.clone_from(&trimmed);
        self.updates.status = if trimmed.is_empty() {
            UpdateStatus::NoChannel
        } else {
            UpdateStatus::Idle
        };
        let saved = Saved {
            releases_url: trimmed.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&saved) {
            let _ = fs::create_dir_all(&self.data_dir);
            let _ = lumen_core::fsutil::write_atomic(&self.data_dir.join(CONFIG_FILE), text);
        }
        self.status = StatusMessage::info(if trimmed.is_empty() {
            crate::i18n::tr("state.msg.update_channel_cleared")
        } else {
            crate::i18n::tr_args(
                "state.msg.releases_url_url",
                &[(
                    "url",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&trimmed)),
                )],
            )
        });
    }

    /// The state of the last update check.
    #[must_use]
    pub fn update_status(&self) -> &UpdateStatus {
        &self.updates.status
    }

    /// Check the configured releases URL off the UI thread. Without a configured channel this
    /// reports [`NO_CHANNEL`] and sends no request.
    pub fn check_for_updates(&mut self) {
        if self.updates.status == UpdateStatus::Checking {
            return;
        }
        let url = self.releases_url();
        if url.is_empty() {
            self.updates.status = UpdateStatus::NoChannel;
            self.status = StatusMessage::info(crate::i18n::tr("about.no_channel"));
            return;
        }
        if !lumen_integrations::update::valid_release_url(&url) {
            let message = crate::i18n::tr("state.msg.releases_url_must_start_with_http_or_https");
            self.updates.status = UpdateStatus::Failed(message.clone());
            self.status = StatusMessage::error(message);
            return;
        }
        self.updates.status = UpdateStatus::Checking;
        self.spawn_task(
            "Check for updates",
            move || lumen_integrations::update::fetch(&url),
            |state, result| state.apply_update_result(result),
        );
    }

    pub(crate) fn apply_update_result(
        &mut self,
        result: Result<lumen_integrations::update::ReleaseFeed, String>,
    ) {
        let current = current_version().to_owned();
        match result {
            Ok(feed) => {
                if version_newer(&feed.version, &current) {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.update_available_lumen_arg0",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(feed.version))),
                        )],
                    ));
                    self.updates.status = UpdateStatus::Available {
                        current,
                        latest: feed.version,
                        url: feed.url,
                    };
                } else {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.lumen_current_is_up_to_date",
                        &[(
                            "current",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&current)),
                        )],
                    ));
                    self.updates.status = UpdateStatus::UpToDate {
                        current,
                        latest: feed.version,
                    };
                }
            }
            Err(message) => {
                self.status = StatusMessage::error(message.clone());
                self.updates.status = UpdateStatus::Failed(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-updates", name)
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_newer("0.2.0", "0.1.0"));
        assert!(version_newer("v1.10.0", "1.9.9"));
        assert!(version_newer("0.1.1", "0.1"));
        assert!(!version_newer("0.1.0", "0.1.0"));
        assert!(!version_newer("v0.1", "0.1.0"));
        assert!(!version_newer("0.0.9", "0.1.0"));
        assert!(!version_newer("garbage", "0.1.0"));
        assert!(version_newer("1.2", "1.1.9"));
        assert!(!version_newer("1.2", "1.2.0"));
        assert!(version_newer("v2.0.0", "1.99.99"));
        assert!(!version_newer("v1.0.0", "1.0.0"));
    }

    #[test]
    fn default_channel_is_unconfigured_and_makes_no_request() {
        let dir = temp_dir("default");
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data.clone());
        if std::env::var(ENV_URL).is_ok() {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        assert_eq!(state.releases_url(), "");
        state.check_for_updates();
        assert_eq!(state.update_status(), &UpdateStatus::NoChannel);
        assert_eq!(state.status(), NO_CHANNEL);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn releases_url_persists_and_invalid_urls_fail_locally() {
        let dir = temp_dir("config");
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data.clone());
        state.set_releases_url("  https://example.test/releases.json  ");
        assert_eq!(state.releases_url(), "https://example.test/releases.json");
        assert!(data.join(CONFIG_FILE).is_file());
        let reloaded = State::new_with_data_dir(data.clone());
        assert_eq!(
            reloaded.releases_url(),
            "https://example.test/releases.json"
        );
        state.set_releases_url("ftp://bad");
        assert!(!state.releases_url().is_empty());
        state.check_for_updates();
        assert!(matches!(state.update_status(), UpdateStatus::Failed(_)));
        state.set_releases_url("");
        assert!(matches!(state.update_status(), UpdateStatus::NoChannel));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_url_schemes_and_control_characters_are_refused() {
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.test/feed",
            "https://",
            "https:///feed",
            "https://example.test/\n--header",
            "http://exa mple.test",
            "data:text/plain,hi",
        ] {
            assert!(
                !lumen_integrations::update::valid_release_url(bad),
                "{bad:?}"
            );
        }
        for good in [
            "https://example.test/releases.json",
            "http://127.0.0.1:8080/latest",
        ] {
            assert!(
                lumen_integrations::update::valid_release_url(good),
                "{good:?}"
            );
        }
    }

    #[test]
    fn apply_result_reports_available_and_up_to_date() {
        let dir = temp_dir("apply");
        let mut state = State::new_with_data_dir(dir.join("data"));
        let newer = lumen_integrations::update::ReleaseFeed {
            version: "9.9.9".to_owned(),
            url: "https://example.test/r".to_owned(),
            notes: String::new(),
        };
        state.apply_update_result(Ok(newer));
        assert_eq!(
            state.update_status(),
            &UpdateStatus::Available {
                current: current_version().to_owned(),
                latest: "9.9.9".to_owned(),
                url: "https://example.test/r".to_owned(),
            }
        );
        let same = lumen_integrations::update::ReleaseFeed {
            version: current_version().to_owned(),
            url: String::new(),
            notes: String::new(),
        };
        state.apply_update_result(Ok(same));
        assert!(matches!(
            state.update_status(),
            UpdateStatus::UpToDate { .. }
        ));
        state.apply_update_result(Err("offline".to_owned()));
        assert_eq!(
            state.update_status(),
            &UpdateStatus::Failed("offline".to_owned())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_runs_off_thread_against_a_local_feed() {
        let dir = temp_dir("local");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let body = r#"{"tag_name":"v9.0.0","html_url":"https://example.test/9"}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data);
        state.set_releases_url(&format!("http://{addr}/latest"));
        state.check_for_updates();
        assert_eq!(state.update_status(), &UpdateStatus::Checking);
        state.settle_background_jobs(Duration::from_secs(5));
        match state.update_status() {
            UpdateStatus::Available { latest, .. } => assert_eq!(latest, "9.0.0"),
            other => panic!("unexpected update status: {other:?}"),
        }
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }
}
