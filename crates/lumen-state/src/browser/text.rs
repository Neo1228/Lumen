//! Browser status and notices in the interface language. The integration layer words them in
//! English; the parts Lumen wrote are translated here, operating-system reasons stay as sent.

use lumen_integrations::browser::{BrowserStatus, DownloadNotice, DownloadState};

use crate::i18n::{tr, tr_with};

/// The reason inside a status line.
fn reason_text(reason: &str) -> String {
    if let Some(port) = reason
        .strip_prefix("port ")
        .and_then(|rest| rest.strip_suffix(" stopped answering"))
    {
        return tr_with("korean.browser.port_stopped_answering", &[("port", &port)]);
    }
    crate::i18n::tr_source(reason)
}

/// One line for the status bar and the browser panel.
#[must_use]
pub fn status_text(status: &BrowserStatus) -> String {
    match status {
        BrowserStatus::Connected { port } => {
            tr_with("korean.browser.connected_devtools_port", &[("port", port)])
        }
        BrowserStatus::Recovered { port, reason } => tr_with(
            "korean.browser.reconnected_to_a_restarted_browser_on_port",
            &[("port", port), ("reason", &reason_text(reason))],
        ),
        BrowserStatus::Disconnected { port, reason } => match port {
            Some(port) => tr_with(
                "korean.browser.browser_disconnected_port",
                &[("port", port), ("reason", &reason_text(reason))],
            ),
            None => tr_with(
                "korean.browser.browser_disconnected",
                &[("reason", &reason_text(reason))],
            ),
        },
        BrowserStatus::Unavailable { reason } => tr_with(
            "korean.browser.browser_unavailable",
            &[("reason", &reason_text(reason))],
        ),
    }
}

/// One line for the download banner and the downloads drawer.
#[must_use]
pub fn download_text(download: &DownloadNotice) -> String {
    let name = &download.filename;
    match download.state {
        DownloadState::InProgress => match download.total_bytes.filter(|total| *total > 0) {
            Some(total) => {
                let percent = download
                    .received_bytes
                    .saturating_mul(100)
                    .checked_div(total)
                    .unwrap_or(0)
                    .min(100);
                tr_with(
                    "korean.browser.downloading",
                    &[("name", name), ("percent", &percent)],
                )
            }
            None => tr_with("korean.browser.downloading_2", &[("name", name)]),
        },
        DownloadState::Completed => tr_with("korean.browser.downloaded", &[("name", name)]),
        DownloadState::Canceled => tr_with("korean.browser.download_canceled", &[("name", name)]),
    }
}

/// A notice from the live browser worker.
pub(super) fn notice_text(notice: &str) -> String {
    match notice {
        "Live browser worker failed to start" => {
            tr("korean.browser.live_browser_worker_failed_to_start")
        }
        "Tabs need the browser Lumen launched" => {
            tr("korean.browser.tabs_need_the_browser_lumen_launched")
        }
        "Went back" => tr("state.msg.went_back"),
        "Went forward" => tr("state.msg.went_forward"),
        _ => wrapped_notice(notice).unwrap_or_else(|| notice.to_owned()),
    }
}

/// The notices that carry a detail between fixed words.
fn wrapped_notice(notice: &str) -> Option<String> {
    const SHAPES: [(&str, &str, &str, &str); 9] = [
        ("Loading ", "", "url", "state.msg.loading_url"),
        (
            "Browser unavailable (",
            "); retrying",
            "reason",
            "korean.browser.browser_unavailable_retrying",
        ),
        (
            "Browser disconnected (",
            "); reconnecting",
            "reason",
            "korean.browser.browser_disconnected_reconnecting",
        ),
        (
            "Could not open a tab: ",
            "",
            "reason",
            "korean.browser.could_not_open_a_tab",
        ),
        (
            "Could not close the tab: ",
            "",
            "reason",
            "korean.browser.could_not_close_the_tab",
        ),
        (
            "Navigation failed: ",
            "",
            "reason",
            "korean.browser.navigation_failed",
        ),
        ("Find failed: ", "", "reason", "korean.browser.find_failed"),
        ("Find: ", " match(es)", "n", "korean.browser.find_match_es"),
        (
            "Download started: ",
            "",
            "name",
            "korean.browser.download_started",
        ),
    ];
    SHAPES.iter().find_map(|(head, tail, name, id)| {
        let detail = notice.strip_prefix(head)?.strip_suffix(tail)?;
        Some(tr_with(id, &[(name, &reason_text(detail))]))
    })
}
