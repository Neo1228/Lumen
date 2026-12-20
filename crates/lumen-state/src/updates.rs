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
    pub(crate) settings: UpdateSettings,
}

/// Updater preferences kept in `updates.json` next to the releases URL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub channel: lumen_platform::updater::Channel,
    /// Background behaviour; `Off` (the default) makes no request until the user asks.
    pub mode: lumen_platform::updater::Mode,
    /// Days a release must have been out before background checks offer it.
    pub delay_days: u32,
    /// Release-signing public key (minisign `.pub` text, base64 or hex); empty uses the built-in key.
    pub public_key: String,
    /// Unix time of the last finished check.
    pub last_check: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    releases_url: String,
    #[serde(flatten)]
    settings: UpdateSettings,
}

impl UpdatesState {
    /// Read `updates.json` from the data directory; missing or damaged files mean no channel.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(CONFIG_FILE);
        let saved = fs::metadata(&path)
            .ok()
            .filter(|meta| meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read_to_string(&path).ok())
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .unwrap_or_default();
        Self {
            releases_url: saved.releases_url.trim().to_owned(),
            status: UpdateStatus::Idle,
            settings: saved.settings,
        }
    }

    /// Write the URL and preferences to `updates.json`.
    pub(crate) fn persist(&self, data_dir: &Path) {
        let saved = Saved {
            releases_url: self.releases_url.clone(),
            settings: self.settings.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&saved) {
            let _ = fs::create_dir_all(data_dir);
            let _ = lumen_core::fsutil::write_atomic(&data_dir.join(CONFIG_FILE), text);
        }
    }
}

/// The app version shown in About and compared against the feed.
pub(crate) fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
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
        self.updates.status = UpdateStatus::Idle;
        self.updates.persist(&self.data_dir);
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

    /// The feed in use: the configured or environment URL, else the project's GitHub releases.
    #[must_use]
    pub fn feed_url(&self) -> String {
        let url = self.releases_url();
        if url.is_empty() {
            lumen_platform::updater::DEFAULT_FEED.to_owned()
        } else {
            url
        }
    }

    /// Check the feed off the UI thread (a manual check: it ignores the adoption delay).
    pub fn check_for_updates(&mut self) {
        self.check_updates(false);
    }

    pub(crate) fn check_updates(&mut self, automatic: bool) {
        if self.updates.status == UpdateStatus::Checking || self.platform.flow.auto_job.is_some() {
            return;
        }
        let url = self.feed_url();
        if lumen_platform::http::check_endpoint(&url).is_err() {
            let message = crate::i18n::tr("state.msg.releases_url_must_start_with_http_or_https");
            self.updates.status = UpdateStatus::Failed(message.clone());
            if !automatic {
                self.status = StatusMessage::error(message);
            }
            return;
        }
        let key = match lumen_platform::updater::trust_key(&self.updates.settings.public_key) {
            Ok(key) => key,
            Err(err) => {
                let message = crate::i18n::tr_args(
                    "platform.update.key_invalid",
                    &[("reason", crate::i18n::Arg::Str(&err.to_string()))],
                );
                self.updates.status = UpdateStatus::Failed(message.clone());
                if !automatic {
                    self.status = StatusMessage::error(message);
                }
                return;
            }
        };
        let channel = self.updates.settings.channel;
        let work = move || {
            let current = lumen_platform::version::Version::parse(current_version())
                .map_err(|err| err.to_string())?;
            lumen_platform::updater::check(&url, channel, &current, key.as_ref())
                .map_err(|err| err.to_string())
        };
        self.updates.status = UpdateStatus::Checking;
        if automatic {
            self.platform.flow.auto_job = Some(lumen_core::jobs::Job::spawn(work));
        } else {
            self.spawn_task("Check for updates", work, |state, result| {
                state.apply_check(result, false);
            });
        }
    }

    pub(crate) fn apply_check(
        &mut self,
        result: Result<lumen_platform::updater::CheckOutcome, String>,
        automatic: bool,
    ) {
        use lumen_platform::updater::CheckOutcome;
        let current = current_version().to_owned();
        self.updates.settings.last_check = lumen_core::timeutil::now_secs();
        let channel = self.updates.settings.channel.as_str();
        let outcome = match &result {
            Ok(CheckOutcome::Available(_)) => "available",
            Ok(CheckOutcome::UpToDate { .. }) => "up_to_date",
            Err(_) => "failed",
        };
        lumen_platform::crash::crumb("update", &format!("check {outcome}"));
        self.record_event(
            "update_check",
            serde_json::json!({ "outcome": outcome, "channel": channel }),
        );
        match result {
            Ok(CheckOutcome::Available(release)) => {
                self.platform.flow.failures = 0;
                let now = lumen_core::timeutil::now_secs();
                if automatic
                    && !lumen_platform::updater::schedule::release_ready(
                        release.published,
                        self.updates.settings.delay_days,
                        now,
                    )
                {
                    self.updates.status = UpdateStatus::Idle;
                    self.updates.persist(&self.data_dir);
                    return;
                }
                let latest = release.version.to_string();
                if !automatic {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.update_available_lumen_arg0",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&latest)),
                        )],
                    ));
                }
                self.updates.status = UpdateStatus::Available {
                    current,
                    latest,
                    url: release.page_url.clone(),
                };
                self.platform.flow.offer(*release);
                if automatic
                    && self.updates.settings.mode == lumen_platform::updater::Mode::Download
                {
                    self.download_update();
                }
            }
            Ok(CheckOutcome::UpToDate { latest }) => {
                self.platform.flow.failures = 0;
                self.platform.flow.release = None;
                if !automatic {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.lumen_current_is_up_to_date",
                        &[(
                            "current",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&current)),
                        )],
                    ));
                }
                self.updates.status = UpdateStatus::UpToDate {
                    current,
                    latest: latest.to_string(),
                };
            }
            Err(message) => {
                if automatic {
                    self.platform.flow.failures = self.platform.flow.failures.saturating_add(1);
                } else {
                    self.status = StatusMessage::error(message.clone());
                }
                self.updates.status = UpdateStatus::Failed(message);
            }
        }
        self.updates.persist(&self.data_dir);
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
    fn nothing_is_requested_until_the_user_asks() {
        let dir = temp_dir("default");
        let state = State::new_with_data_dir(dir.join("data"));
        if std::env::var(ENV_URL).is_ok() {
            return;
        }
        assert_eq!(state.releases_url(), "");
        assert_eq!(state.feed_url(), lumen_platform::updater::DEFAULT_FEED);
        assert_eq!(
            state.update_settings().mode,
            lumen_platform::updater::Mode::Off
        );
        assert_eq!(state.update_status(), &UpdateStatus::Idle);
    }

    #[test]
    fn releases_url_persists_and_invalid_urls_fail_locally() {
        let dir = temp_dir("config");
        let data = dir.join("data");
        let mut state = State::new_with_data_dir(data.clone());
        state.set_releases_url("  https://updates.invalid/releases.json  ");
        assert_eq!(
            state.releases_url(),
            "https://updates.invalid/releases.json"
        );
        assert!(data.join(CONFIG_FILE).is_file());
        let reloaded = State::new_with_data_dir(data.clone());
        assert_eq!(
            reloaded.releases_url(),
            "https://updates.invalid/releases.json"
        );
        state.set_releases_url("ftp://bad");
        assert!(!state.releases_url().is_empty());
        state.check_for_updates();
        assert!(matches!(state.update_status(), UpdateStatus::Failed(_)));
        state.set_releases_url("");
        assert_eq!(state.update_status(), &UpdateStatus::Idle);
        assert_eq!(state.releases_url(), "");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_url_schemes_and_control_characters_are_refused() {
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://updates.invalid/feed",
            "https://",
            "https:///feed",
            "https://updates.invalid/\n--header",
            "http://exa mple.invalid",
            "data:text/plain,hi",
        ] {
            assert!(
                lumen_platform::http::check_endpoint(bad).is_err(),
                "{bad:?}"
            );
        }
        for good in [
            "https://updates.invalid/releases.json",
            "http://127.0.0.1:8080/latest",
        ] {
            assert!(
                lumen_platform::http::check_endpoint(good).is_ok(),
                "{good:?}"
            );
        }
    }

    #[test]
    fn apply_result_reports_available_and_up_to_date() {
        use lumen_platform::updater::CheckOutcome;
        use lumen_platform::version::Version;
        let dir = temp_dir("apply");
        let mut state = State::new_with_data_dir(dir.join("data"));
        let release = lumen_platform::updater::Release {
            version: Version::parse("9.9.9").expect("version"),
            prerelease: false,
            notes: "notes".to_owned(),
            page_url: "https://updates.invalid/r".to_owned(),
            published: None,
            min_os: Vec::new(),
            artifacts: Vec::new(),
            assurance: lumen_platform::updater::Assurance::Checksum,
        };
        state.apply_check(Ok(CheckOutcome::Available(Box::new(release))), false);
        assert_eq!(
            state.update_status(),
            &UpdateStatus::Available {
                current: current_version().to_owned(),
                latest: "9.9.9".to_owned(),
                url: "https://updates.invalid/r".to_owned(),
            }
        );
        assert_eq!(state.update_notes(), Some("notes"));
        assert!(state.update_pill().is_some());
        state.apply_check(
            Ok(CheckOutcome::UpToDate {
                latest: Version::parse(current_version()).expect("version"),
            }),
            false,
        );
        assert!(matches!(
            state.update_status(),
            UpdateStatus::UpToDate { .. }
        ));
        assert!(state.update_pill().is_none());
        state.apply_check(Err("offline".to_owned()), false);
        assert_eq!(
            state.update_status(),
            &UpdateStatus::Failed("offline".to_owned())
        );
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
                let body = r#"{"tag_name":"v9.0.0","html_url":"https://updates.invalid/9"}"#;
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
