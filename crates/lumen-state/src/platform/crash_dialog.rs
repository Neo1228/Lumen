//! The crash dialog's content and actions on top of the report store.

use lumen_platform::crash::{self, Report, Status};

use crate::State;

/// The fields the base crash dialog shows, copied from a stored report.
fn crash_report_from(report: &Report) -> crate::crash::CrashReport {
    crate::crash::CrashReport {
        message: report.message.clone(),
        location: report.location.clone(),
        thread: report.thread.clone(),
        version: report.version.clone(),
        time: report.time,
    }
}

/// A report waiting in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashDialog {
    pub report: Report,
    /// Optional note the user typed before sending.
    pub note: String,
    /// Last upload failure shown in the dialog, cleared on retry or success.
    pub last_error: Option<String>,
}

impl CrashDialog {
    /// The full redacted text: what Copy and Send use.
    #[must_use]
    pub fn text(&self) -> String {
        self.report.text()
    }
}

impl State {
    pub(crate) fn load_crash_dialog(&mut self) {
        self.platform.crash_dialog =
            self.platform
                .crash_store
                .latest_pending()
                .map(|report| CrashDialog {
                    report,
                    note: String::new(),
                    last_error: None,
                });
        if let Some(dialog) = self.platform.crash_dialog.as_ref() {
            crash::crumb("crash", "report found at start");
            // A report kept only in the store (a hang report, or a run where `crash.json`
            // could not be written) still needs the dialog's base fields.
            if self.crash_report.is_none() {
                self.crash_report = Some(crash_report_from(&dialog.report));
            }
        }
    }

    /// Help > Report Crash…: reopen the newest stored report, or say there is none.
    pub fn open_latest_crash_report(&mut self) {
        if self.crash_report.is_some() || self.platform.crash_dialog.is_some() {
            return;
        }
        let Some(report) = self.platform.crash_store.all().into_iter().next() else {
            self.platform_info("platform.crash.none", &[]);
            return;
        };
        self.crash_report = Some(crash_report_from(&report));
        self.platform.crash_dialog = Some(CrashDialog {
            report,
            note: String::new(),
            last_error: None,
        });
    }

    /// The report shown by the dialog, with its full text.
    #[must_use]
    pub fn crash_dialog(&self) -> Option<&CrashDialog> {
        self.platform.crash_dialog.as_ref()
    }

    /// The configured crash upload endpoint, empty when none.
    #[must_use]
    pub fn crash_endpoint(&self) -> String {
        crash::upload::endpoint(&self.data_dir)
    }

    /// True when "Send report" would reach an endpoint the user configured.
    #[must_use]
    pub fn crash_endpoint_configured(&self) -> bool {
        !self.crash_endpoint().is_empty()
    }

    /// Configure (or, empty, clear) the crash upload endpoint.
    pub fn set_crash_endpoint(&mut self, url: &str) {
        match crash::upload::set_endpoint(&self.data_dir, url) {
            Ok(()) => self.platform_info("platform.crash.endpoint_saved", &[]),
            Err(err) => self.platform_error(
                "platform.crash.endpoint_invalid",
                &[("reason", &err.to_string())],
            ),
        }
    }

    fn close_crash_dialog(&mut self, status: Status) {
        if let Some(dialog) = self.platform.crash_dialog.take() {
            let _ = self
                .platform
                .crash_store
                .set_status(&dialog.report.id, status);
        }
        self.dismiss_crash_report();
    }

    /// Copy the report text.
    pub fn copy_crash_report(&mut self) {
        if let Some(text) = self.platform.crash_dialog.as_ref().map(CrashDialog::text) {
            self.copy_text(&text, "crash report");
            self.record_event("crash_dialog", serde_json::json!({ "action": "copied" }));
        }
    }

    /// Delete the report and close the dialog.
    pub fn delete_crash_report(&mut self) {
        if let Some(dialog) = self.platform.crash_dialog.take() {
            let _ = self.platform.crash_store.delete(&dialog.report.id);
            self.record_event("crash_dialog", serde_json::json!({ "action": "deleted" }));
        }
        self.dismiss_crash_report();
        self.platform_info("platform.crash.deleted", &[]);
    }

    /// Open the prefilled issue page in the browser (the user reviews it before sending).
    pub fn open_crash_issue(&mut self) {
        let Some(url) = self
            .platform
            .crash_dialog
            .as_ref()
            .map(|dialog| crash::upload::issue_url(&dialog.report))
        else {
            return;
        };
        if crate::os::open_in_browser(&url) {
            self.record_event(
                "crash_dialog",
                serde_json::json!({ "action": "issue_opened" }),
            );
            self.platform_info("platform.crash.issue_opened", &[]);
        } else {
            self.platform_error("platform.crash.issue_failed", &[]);
        }
    }

    /// Upload the previewed report to the user's endpoint (explicit click only).
    pub fn send_crash_report(&mut self) {
        let Some((report, note)) = self
            .platform
            .crash_dialog
            .as_ref()
            .map(|dialog| (dialog.report.clone(), dialog.note.clone()))
        else {
            return;
        };
        match crash::upload::send(&self.data_dir, &report, &note) {
            Ok(()) => {
                self.record_event("crash_dialog", serde_json::json!({ "action": "sent" }));
                self.close_crash_dialog(Status::Sent);
                self.platform_info("platform.crash.sent", &[]);
            }
            Err(err) => {
                if let Some(dialog) = self.platform.crash_dialog.as_mut() {
                    dialog.last_error = Some(crate::error_text::localize(&err.to_string()));
                }
                self.platform_error(
                    "platform.crash.send_failed",
                    &[("reason", &err.to_string())],
                );
            }
        }
    }

    /// Set the optional note attached to the next upload.
    pub fn set_crash_note(&mut self, note: &str) {
        if let Some(dialog) = self.platform.crash_dialog.as_mut() {
            dialog.note = note.chars().take(8000).collect();
        }
    }

    /// Copy the report plus diagnostic details for bug reports.
    pub fn copy_crash_diagnostics(&mut self) {
        let Some(dialog) = self.platform.crash_dialog.as_ref() else {
            return;
        };
        let text = format!("{}\n{}", dialog.text(), crash::upload::diagnostics_bundle());
        self.copy_text(&text, "crash diagnostics");
    }

    /// Dismiss the dialog; the report stays in the store.
    pub fn dismiss_crash_dialog(&mut self) {
        self.record_event("crash_dialog", serde_json::json!({ "action": "dismissed" }));
        self.close_crash_dialog(Status::Dismissed);
    }
}
