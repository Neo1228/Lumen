//! Sharing a crash report: a prefilled issue link, and an upload to the endpoint the user
//! configured in settings. Lumen has no default endpoint and never uploads on its own: the
//! dialog shows the exact text and waits for a click.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::store::Report;
use crate::error::Result;
use crate::http;

/// Issue tracker the dialog's "Report on GitHub" button opens.
pub const ISSUE_URL: &str = "https://github.com/Neo1228/Lumen/issues/new";
const URL_BODY_MAX: usize = 3500;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    endpoint: String,
}

fn settings_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("crashes").join("settings.json")
}

/// The configured upload endpoint, empty when none.
#[must_use]
pub fn endpoint(data_dir: &Path) -> String {
    std::fs::read_to_string(settings_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
        .map(|settings| settings.endpoint)
        .unwrap_or_default()
}

/// Save (or clear, with an empty string) the upload endpoint after checking it.
pub fn set_endpoint(data_dir: &Path, url: &str) -> Result<()> {
    let url = url.trim();
    if !url.is_empty() {
        http::check_endpoint(url)?;
    }
    lumen_core::fsutil::ensure_private_dir(&data_dir.join("crashes"))?;
    lumen_core::fsutil::write_private(
        &settings_path(data_dir),
        serde_json::to_vec_pretty(&Settings {
            endpoint: url.to_owned(),
        })?,
    )?;
    Ok(())
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A new-issue URL carrying the report text, truncated to what a URL can hold.
#[must_use]
pub fn issue_url(report: &Report) -> String {
    let mut text: String = report.text().chars().take(URL_BODY_MAX).collect();
    if report.text().chars().count() > URL_BODY_MAX {
        text.push_str("\n[truncated]");
    }
    let title: String = format!("Crash: {}", report.message.lines().next().unwrap_or(""))
        .chars()
        .take(100)
        .collect();
    format!(
        "{ISSUE_URL}?title={}&body={}",
        percent_encode(&title),
        percent_encode(&format!("```\n{text}\n```"))
    )
}

/// Diagnostic bundle attached to an upload or copied with the report preview.
#[must_use]
pub fn diagnostics_bundle() -> String {
    format!(
        "diagnostics:\n  app_version: {}\n  os: {}\n  arch: {}\n  pid: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id()
    )
}

/// The JSON body of an upload: the report text and fields, plus the user's optional note.
#[must_use]
pub fn payload(report: &Report, note: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "schema": 1,
        "version": report.version,
        "os": report.os,
        "arch": report.arch,
        "note": note.chars().take(8000).collect::<String>(),
        "report": report.text(),
        "diagnostics": diagnostics_bundle(),
    }))
    .unwrap_or_default()
}

/// Upload to the configured endpoint. Fails without one.
pub fn send(data_dir: &Path, report: &Report, note: &str) -> Result<()> {
    let url = endpoint(data_dir);
    if url.is_empty() {
        return Err(crate::PlatformError::Config(
            "no crash report endpoint is configured".to_owned(),
        ));
    }
    let status = http::post_json(&url, &payload(report, note), Duration::from_secs(15))?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(crate::PlatformError::Http(format!(
            "the crash endpoint answered HTTP {status}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeServer, Route};

    fn report() -> Report {
        Report::new(
            "index out of bounds: the len is 3",
            "src/a.rs:9:1",
            "main",
            "frame",
            vec![],
            77,
        )
    }

    #[test]
    fn issue_links_are_encoded_and_bounded() {
        let mut big = report();
        big.backtrace = "x".repeat(20_000);
        let url = issue_url(&big);
        assert!(url.starts_with(ISSUE_URL));
        assert!(!url.contains(' ') && !url.contains('\n'));
        assert!(url.len() < 12_000);
        assert!(
            url.contains("Crash%3A%20index")
                || url.contains("Crash%3A+index")
                || url.contains("Crash%3A%20")
        );
    }

    #[test]
    fn upload_needs_an_endpoint_and_sends_exactly_the_previewed_text() {
        let data = lumen_core::testutil::temp_dir("crash-upload");
        assert!(send(&data, &report(), "").is_err(), "no default endpoint");
        let server = FakeServer::start();
        server.set("/crash", Route::Status(200));
        assert!(set_endpoint(&data, "http://crash.invalid/x").is_err());
        set_endpoint(&data, &server.url("/crash")).expect("endpoint");
        send(&data, &report(), "it happened after save").expect("send");
        let seen = server.seen();
        let wire: serde_json::Value = serde_json::from_str(&seen[0].body).expect("json");
        assert_eq!(wire["report"], report().text());
        assert_eq!(wire["note"], "it happened after save");
        server.set("/crash", Route::Status(500));
        assert!(send(&data, &report(), "").is_err());
    }
}
