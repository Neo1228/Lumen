//! Telemetry in State: consent dialog, settings pane data, the local event viewer.

use lumen_platform::telemetry::{Choice, Disabled, Effective, Event};
use serde_json::{Map, Value};

use crate::State;

/// What the Privacy pane and the viewer show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryPane {
    pub enabled: bool,
    /// Why it is off, as a catalog id; `None` while on.
    pub off_reason: Option<&'static str>,
    pub endpoint: String,
    pub logged: usize,
    pub queued: usize,
}

impl State {
    /// Record one telemetry event when the user opted in; always a silent no-op otherwise.
    pub(crate) fn record_event(&mut self, name: &str, props: Value) {
        let props: Map<String, Value> = props.as_object().cloned().unwrap_or_default();
        let _ = self
            .app
            .platform
            .telemetry
            .record(name, props, lumen_core::timeutil::now_secs());
    }

    /// Record `feature_used` once per session for a feature area from the fixed registry list
    /// (a no-op without opt-in or for an unregistered name).
    pub(crate) fn note_feature(&mut self, feature: &'static str) {
        if !lumen_platform::telemetry::events::FEATURES.contains(&feature) {
            return;
        }
        if self.app.platform.features_seen.insert(feature) {
            self.record_event("feature_used", serde_json::json!({ "feature": feature }));
        }
    }

    /// Snapshot of the telemetry settings.
    #[must_use]
    pub fn telemetry_pane(&self) -> TelemetryPane {
        let view = self.app.platform.telemetry.view();
        let off_reason = match view.effective {
            Effective::Enabled => None,
            Effective::Disabled(Disabled::NotAsked) => Some("platform.telemetry.off_not_asked"),
            Effective::Disabled(Disabled::UserOptOut) => Some("platform.telemetry.off_user"),
            Effective::Disabled(Disabled::DoNotTrack) => Some("platform.telemetry.off_dnt"),
            Effective::Disabled(Disabled::EnvDisabled) => Some("platform.telemetry.off_env"),
            Effective::Disabled(Disabled::Ci) => Some("platform.telemetry.off_ci"),
        };
        TelemetryPane {
            enabled: view.effective.enabled(),
            off_reason,
            endpoint: view.endpoint,
            logged: view.logged,
            queued: view.queued,
        }
    }

    /// True while the first-run consent dialog is up (never while another start-up card is).
    #[must_use]
    pub fn consent_dialog_open(&self) -> bool {
        self.app.platform.consent_open
            && self.crash_report().is_none()
            && !self.onboarding_visible()
    }

    /// Answer the consent dialog or flip the Privacy toggle.
    pub fn set_telemetry_choice(&mut self, opted_in: bool) {
        self.app.platform.consent_open = false;
        let choice = if opted_in {
            Choice::OptedIn
        } else {
            Choice::OptedOut
        };
        match self
            .app
            .platform
            .telemetry
            .set_choice(choice, lumen_core::timeutil::now_secs())
        {
            Ok(()) => self.platform_info(
                if opted_in {
                    "platform.telemetry.on"
                } else {
                    "platform.telemetry.off"
                },
                &[],
            ),
            Err(err) => {
                self.platform_error("platform.telemetry.failed", &[("reason", &err.to_string())])
            }
        }
    }

    /// Flip the Privacy toggle.
    #[cfg(test)]
    pub fn toggle_telemetry(&mut self) {
        let on = self.app.platform.telemetry.effective().enabled();
        self.set_telemetry_choice(!on);
    }

    /// Set (or clear) the endpoint batches are sent to. Lumen ships none.
    pub fn set_telemetry_endpoint(&mut self, url: &str) {
        match self.app.platform.telemetry.set_endpoint(url) {
            Ok(()) => self.platform_info(
                if url.trim().is_empty() {
                    "platform.telemetry.endpoint_cleared"
                } else {
                    "platform.telemetry.endpoint_set"
                },
                &[],
            ),
            Err(err) => self.platform_error(
                "platform.telemetry.endpoint_invalid",
                &[("reason", &err.to_string())],
            ),
        }
    }

    /// Delete the local log and the outbox.
    pub fn delete_telemetry_data(&mut self) {
        self.app.platform.telemetry.delete_all();
        self.platform_info("platform.telemetry.deleted", &[]);
    }

    /// Show or hide the local event log viewer.
    pub fn set_telemetry_viewer(&mut self, open: bool) {
        if open {
            self.close_other_modals();
        }
        self.app.platform.telemetry_viewer_open = open;
    }

    /// True while the viewer is open.
    #[must_use]
    pub fn telemetry_viewer_open(&self) -> bool {
        self.app.platform.telemetry_viewer_open
    }

    /// The newest `limit` logged events, newest first.
    #[must_use]
    pub fn telemetry_events(&self, limit: usize) -> Vec<Event> {
        let mut events = self.app.platform.telemetry.log();
        events.reverse();
        events.truncate(limit);
        events
    }

    /// The newest `limit` events as `time  name  {props}` lines, newest first.
    #[must_use]
    pub fn telemetry_event_lines(&self, limit: usize) -> Vec<String> {
        self.telemetry_events(limit)
            .into_iter()
            .map(|event| {
                format!(
                    "{}  {}  {}",
                    event.ts,
                    event.event,
                    Value::Object(event.props)
                )
            })
            .collect()
    }

    /// The exact request body the next upload would send.
    #[must_use]
    pub fn telemetry_preview(&self) -> Option<String> {
        self.app.platform.telemetry.preview()
    }

    /// Try to upload queued events now (no-op without opt-in and an endpoint).
    pub fn flush_telemetry(&mut self) {
        match self.app.platform.telemetry.flush() {
            Ok(0) => {}
            Ok(_) => self.platform_info("platform.telemetry.sent", &[]),
            Err(err) => {
                self.platform_error("platform.telemetry.failed", &[("reason", &err.to_string())])
            }
        }
    }
}
