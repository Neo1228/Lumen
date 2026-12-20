//! The on-disk side of telemetry: consent and endpoint settings, the local event log, the outbox
//! of events waiting for a user-configured endpoint, and the one-call delete.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::consent::{self, Choice, Effective, Env};
use super::events::{self, Event};
use crate::error::{PlatformError, Result};
use crate::http;

const SETTINGS_FILE: &str = "settings.json";
const LOG_FILE: &str = "events.jsonl";
const OUTBOX_FILE: &str = "outbox.jsonl";
/// Events kept in the local log.
pub const LOG_CAP: usize = 500;
/// Events kept in the outbox while no endpoint accepts them.
pub const OUTBOX_CAP: usize = 1000;
/// Events accepted per session before the rest are dropped.
pub const SESSION_CAP: u32 = 1000;
const MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    choice: Choice,
    /// Where batches are POSTed; empty means nothing is ever sent.
    endpoint: String,
    /// Random id created at opt-in and deleted at opt-out; never derived from the machine.
    install_id: String,
    asked_at: u64,
}

/// What the UI shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryView {
    pub effective: Effective,
    pub choice: Choice,
    pub endpoint: String,
    pub logged: usize,
    pub queued: usize,
}

/// Telemetry state rooted at `<data_dir>/telemetry`.
#[derive(Debug)]
pub struct Telemetry {
    dir: PathBuf,
    settings: Settings,
    env: Env,
    buckets: HashMap<&'static str, (u64, u32)>,
    session_events: u32,
}

fn read_bounded(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn read_lines(path: &Path) -> Vec<String> {
    read_bounded(path)
        .map(|text| {
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn rewrite(path: &Path, lines: &[String]) -> Result<()> {
    if lines.is_empty() {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    let mut text = lines.join("\n");
    text.push('\n');
    lumen_core::fsutil::write_private(path, text)?;
    Ok(())
}

fn append(path: &Path, line: &str, cap: usize) -> Result<()> {
    if let Some(parent) = path.parent() {
        lumen_core::fsutil::ensure_private_dir(parent)?;
    }
    if !path.exists() {
        lumen_core::fsutil::write_private(path, "")?;
    }
    let mut file = fs::OpenOptions::new().append(true).open(path)?;
    writeln!(file, "{line}")?;
    drop(file);
    let mut lines = read_lines(path);
    let too_big = fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_FILE_BYTES);
    let excess =
        lines
            .len()
            .saturating_sub(cap)
            .max(if too_big { lines.len() / 10 + 1 } else { 0 });
    if excess > 0 {
        lines.drain(..excess.min(lines.len()));
        rewrite(path, &lines)?;
    }
    Ok(())
}

fn parse_events(lines: &[String]) -> Vec<Event> {
    lines
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

impl Telemetry {
    /// Open the store under `data_dir/telemetry`, reading the process environment.
    #[must_use]
    pub fn open(data_dir: &Path) -> Self {
        Self::open_with_env(data_dir, Env::from_process())
    }

    /// [`Telemetry::open`] with an explicit environment (tests).
    #[must_use]
    pub fn open_with_env(data_dir: &Path, env: Env) -> Self {
        let dir = data_dir.join("telemetry");
        let settings = read_bounded(&dir.join(SETTINGS_FILE))
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            dir,
            settings,
            env,
            buckets: HashMap::new(),
            session_events: 0,
        }
    }

    fn save(&self) -> Result<()> {
        lumen_core::fsutil::ensure_private_dir(&self.dir)?;
        lumen_core::fsutil::write_private(
            &self.dir.join(SETTINGS_FILE),
            serde_json::to_vec_pretty(&self.settings)?,
        )?;
        Ok(())
    }

    /// Consent combined with the environment.
    #[must_use]
    pub fn effective(&self) -> Effective {
        consent::effective(self.settings.choice, self.env)
    }

    /// True once the user has answered the consent dialog (either way).
    #[must_use]
    pub fn asked(&self) -> bool {
        self.settings.choice != Choice::Unset
    }

    /// Snapshot for the settings pane.
    #[must_use]
    pub fn view(&self) -> TelemetryView {
        TelemetryView {
            effective: self.effective(),
            choice: self.settings.choice,
            endpoint: self.settings.endpoint.clone(),
            logged: read_lines(&self.dir.join(LOG_FILE)).len(),
            queued: read_lines(&self.dir.join(OUTBOX_FILE)).len(),
        }
    }

    /// Record the user's answer. Opting in creates the random install id; opting out (or
    /// resetting to `Unset`) deletes the id, the log and the outbox.
    pub fn set_choice(&mut self, choice: Choice, now: u64) -> Result<()> {
        self.settings.choice = choice;
        self.settings.asked_at = if choice == Choice::Unset { 0 } else { now };
        match choice {
            Choice::OptedIn => {
                if self.settings.install_id.is_empty() {
                    use rand::Rng as _;
                    let mut bytes = [0u8; 16];
                    rand::rng().fill_bytes(&mut bytes);
                    self.settings.install_id = lumen_common::hash::hex_encode(&bytes);
                }
                self.save()?;
                self.record("telemetry_opt_in", Map::new(), now)?;
            }
            Choice::OptedOut | Choice::Unset => {
                self.settings.install_id.clear();
                self.delete_data();
                self.save()?;
            }
        }
        Ok(())
    }

    /// Set (or, with an empty string, clear) the endpoint batches are sent to.
    pub fn set_endpoint(&mut self, url: &str) -> Result<()> {
        let url = url.trim();
        if !url.is_empty() {
            http::check_endpoint(url)?;
        }
        self.settings.endpoint = url.to_owned();
        if url.is_empty() {
            let _ = fs::remove_file(self.dir.join(OUTBOX_FILE));
        }
        self.save()
    }

    /// Record one event if telemetry is enabled; returns whether it was kept.
    pub fn record(&mut self, name: &str, props: Map<String, Value>, now: u64) -> Result<bool> {
        if !self.effective().enabled() {
            return Ok(false);
        }
        let event = events::validate(name, props, now)?;
        let Some(def) = events::definition(name) else {
            return Ok(false);
        };
        let minute = now / 60;
        let bucket = self.buckets.entry(def.name).or_insert((minute, 0));
        if bucket.0 != minute {
            *bucket = (minute, 0);
        }
        if bucket.1 >= def.per_minute || self.session_events >= SESSION_CAP {
            return Ok(false);
        }
        bucket.1 += 1;
        self.session_events += 1;
        let line = serde_json::to_string(&event)?;
        append(&self.dir.join(LOG_FILE), &line, LOG_CAP)?;
        if !self.settings.endpoint.is_empty() {
            append(&self.dir.join(OUTBOX_FILE), &line, OUTBOX_CAP)?;
        }
        Ok(true)
    }

    /// The local log, oldest first.
    #[must_use]
    pub fn log(&self) -> Vec<Event> {
        parse_events(&read_lines(&self.dir.join(LOG_FILE)))
    }

    /// The exact JSON body the next flush would send, or `None` when nothing is queued.
    #[must_use]
    pub fn preview(&self) -> Option<String> {
        let queued = parse_events(&read_lines(&self.dir.join(OUTBOX_FILE)));
        (!queued.is_empty()).then(|| {
            serde_json::to_string_pretty(
                &self.payload(&queued[..queued.len().min(super::transport::BATCH)]),
            )
            .unwrap_or_default()
        })
    }

    /// The request body for `batch`.
    #[must_use]
    pub fn payload(&self, batch: &[Event]) -> Value {
        serde_json::json!({
            "schema": 1,
            "install_id": self.settings.install_id,
            "app_version": env!("CARGO_PKG_VERSION"),
            "events": batch,
        })
    }

    /// Send queued events to the configured endpoint (a no-op without consent or an endpoint).
    /// Returns how many events the endpoint accepted.
    pub fn flush(&mut self) -> Result<usize> {
        if !self.effective().enabled() || self.settings.endpoint.is_empty() {
            return Ok(0);
        }
        let path = self.dir.join(OUTBOX_FILE);
        let lines = read_lines(&path);
        let mut sent = 0;
        let mut remaining = lines.as_slice();
        while !remaining.is_empty() {
            let take = remaining.len().min(super::transport::BATCH);
            let batch = parse_events(&remaining[..take]);
            let body = serde_json::to_string(&self.payload(&batch))?;
            let status =
                http::post_json(&self.settings.endpoint, &body, super::transport::TIMEOUT)?;
            if !(200..300).contains(&status) {
                rewrite(&path, remaining)?;
                return Err(PlatformError::Http(format!(
                    "the telemetry endpoint answered HTTP {status}"
                )));
            }
            sent += take;
            remaining = &remaining[take..];
        }
        rewrite(&path, remaining)?;
        Ok(sent)
    }

    fn delete_data(&self) {
        let _ = fs::remove_file(self.dir.join(LOG_FILE));
        let _ = fs::remove_file(self.dir.join(OUTBOX_FILE));
    }

    /// Delete the local log and the outbox (consent and endpoint settings stay).
    pub fn delete_all(&mut self) {
        self.delete_data();
        self.session_events = 0;
        self.buckets.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeServer;

    fn props(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn feature(name: &str) -> Map<String, Value> {
        props(serde_json::json!({ "feature": name }))
    }

    fn open(dir: &Path) -> Telemetry {
        Telemetry::open_with_env(dir, Env::default())
    }

    #[test]
    fn nothing_is_recorded_before_consent_and_no_files_appear() {
        let data = lumen_core::testutil::temp_dir("telemetry-default");
        let mut t = open(&data);
        assert!(!t.asked());
        assert!(
            !t.record("feature_used", feature("settings"), 100)
                .expect("record")
        );
        assert!(!data.join("telemetry").exists());
        t.set_choice(Choice::OptedOut, 5).expect("out");
        assert!(
            !t.record("feature_used", feature("settings"), 100)
                .expect("record")
        );
        assert!(t.log().is_empty());
    }

    #[test]
    fn opting_in_records_locally_and_opting_out_deletes_everything() {
        let data = lumen_core::testutil::temp_dir("telemetry-optin");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 120).expect("in");
        assert!(
            t.record("feature_used", feature("settings"), 130)
                .expect("record")
        );
        let log = t.log();
        assert_eq!(
            log.iter().map(|e| e.event.as_str()).collect::<Vec<_>>(),
            ["telemetry_opt_in", "feature_used"]
        );
        assert!(
            t.view().queued == 0,
            "no endpoint: nothing is queued for sending"
        );
        let id = fs::read_to_string(data.join("telemetry/settings.json")).expect("settings");
        assert!(id.contains("install_id"));
        t.set_choice(Choice::OptedOut, 200).expect("out");
        assert!(t.log().is_empty());
        assert!(
            !fs::read_to_string(data.join("telemetry/settings.json"))
                .expect("settings")
                .contains("\"install_id\": \"0")
        );
        assert_eq!(open(&data).view().choice, Choice::OptedOut);
    }

    #[test]
    fn the_environment_blocks_recording_even_after_opt_in() {
        let data = lumen_core::testutil::temp_dir("telemetry-env");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 1).expect("in");
        let mut ci = Telemetry::open_with_env(
            &data,
            Env {
                ci: true,
                ..Env::default()
            },
        );
        assert!(
            !ci.record("feature_used", feature("settings"), 1000)
                .expect("record")
        );
        assert!(!ci.effective().enabled());
    }

    #[test]
    fn burst_caps_drop_the_excess() {
        let data = lumen_core::testutil::temp_dir("telemetry-burst");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 0).expect("in");
        let kept = (0..50)
            .filter(|_| {
                t.record(
                    "app_opened",
                    props(serde_json::json!({"version":"0.1.0","os":"linux","arch":"x86_64"})),
                    600,
                )
                .expect("r")
            })
            .count();
        assert_eq!(kept, 2);
        assert!(
            t.record(
                "app_opened",
                props(serde_json::json!({"version":"0.1.0","os":"linux","arch":"x86_64"})),
                700
            )
            .expect("next minute")
        );
    }

    #[test]
    fn the_log_is_bounded() {
        let data = lumen_core::testutil::temp_dir("telemetry-cap");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 0).expect("in");
        for index in 0..(LOG_CAP as u64 + 40) {
            t.session_events = 0;
            let _ = t
                .record("feature_used", feature("settings"), index * 60)
                .expect("r");
        }
        assert_eq!(t.log().len(), LOG_CAP);
    }

    #[test]
    fn invalid_endpoints_are_refused_and_empty_clears() {
        let data = lumen_core::testutil::temp_dir("telemetry-endpoint");
        let mut t = open(&data);
        assert!(t.set_endpoint("http://collector.invalid/in").is_err());
        assert!(t.set_endpoint("https://collector.invalid/in").is_ok());
        t.set_endpoint("").expect("clear");
        assert_eq!(t.view().endpoint, "");
    }

    #[test]
    fn events_go_only_to_the_configured_endpoint_and_the_preview_matches_the_wire() {
        let server = FakeServer::start();
        server.set("/in", crate::testing::Route::Status(204));
        let data = lumen_core::testutil::temp_dir("telemetry-send");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 0).expect("in");
        assert_eq!(t.flush().expect("no endpoint"), 0);
        assert!(server.seen().is_empty());
        t.set_endpoint(&server.url("/in")).expect("endpoint");
        t.record("feature_used", feature("ipc"), 60).expect("r");
        let preview = t.preview().expect("preview");
        assert!(preview.contains("\"feature\": \"ipc\""));
        assert_eq!(t.flush().expect("flush"), 1);
        let seen = server.seen();
        assert_eq!(seen.len(), 1);
        let wire: Value = serde_json::from_str(&seen[0].body).expect("json");
        let shown: Value = serde_json::from_str(&preview).expect("json");
        assert_eq!(wire, shown);
        assert_eq!(t.view().queued, 0);
        assert!(!seen[0].body.contains(data.to_string_lossy().as_ref()));
    }

    #[test]
    fn a_failing_endpoint_keeps_events_queued() {
        let server = FakeServer::start();
        server.set("/in", crate::testing::Route::Status(500));
        let data = lumen_core::testutil::temp_dir("telemetry-fail");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 0).expect("in");
        t.set_endpoint(&server.url("/in")).expect("endpoint");
        t.record("feature_used", feature("settings"), 60)
            .expect("r");
        assert!(t.flush().is_err());
        assert_eq!(t.view().queued, 1);
    }

    #[test]
    fn delete_all_clears_log_and_outbox_but_keeps_consent() {
        let data = lumen_core::testutil::temp_dir("telemetry-delete");
        let mut t = open(&data);
        t.set_choice(Choice::OptedIn, 0).expect("in");
        t.set_endpoint("http://127.0.0.1:9/in").expect("endpoint");
        t.record("feature_used", feature("settings"), 60)
            .expect("r");
        t.delete_all();
        let view = t.view();
        assert_eq!((view.logged, view.queued), (0, 0));
        assert_eq!(view.choice, Choice::OptedIn);
    }
}
