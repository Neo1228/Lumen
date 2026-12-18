//! Landing browser worker results into the panel state and the status line.

use lumen_integrations::browser::{BrowserProfile, BrowserStatus};

use super::model::{BrowserFailure, BrowserResult, BrowserUi, DeviceChange};
use crate::State;
use crate::common;
use crate::os::open_in_browser;

pub(super) fn valid_active_tab(ui: &BrowserUi) -> Option<String> {
    ui.active_tab
        .as_deref()
        .filter(|id| ui.tabs.iter().any(|target| target.id == *id))
        .map(str::to_owned)
        .or_else(|| {
            ui.tabs
                .iter()
                .find(|target| !target.url.starts_with("devtools://"))
                .or_else(|| ui.tabs.first())
                .map(|target| target.id.clone())
        })
}

pub(super) fn apply_success(state: &mut State, result: BrowserResult, announce: bool) {
    state.browser_profile = Some(BrowserProfile { port: result.port });
    state.browser_ui.status = result.status;
    state.browser_ui.tabs = result.tabs;
    if result.fell_back {
        state.browser_ui.active_tab = None;
        state.browser_ui.notice = Some("Selected page closed; attached to another page".to_owned());
    }
    state.browser_ui.active_tab = valid_active_tab(&state.browser_ui);
    if let Some(page) = result.page {
        if !page.url.is_empty() {
            state.browser_ui.address = page.url.clone();
        }
        state.browser_ui.page = page;
    } else {
        state.browser_ui.page.loading = false;
    }
    if let Some((console, network)) = result.logs {
        state.browser_ui.console = console;
        state.browser_ui.network = network;
    }
    if let Some(find) = result.find {
        state.browser_ui.find_result = find;
    }
    if let Some(change) = result.device {
        state.browser_ui.device = match change {
            DeviceChange::Off => None,
            DeviceChange::Preset(id) => Some(id),
        };
    }
    if let Some((png, path)) = result.screenshot {
        state.browser_ui.screenshot_png = Some(png);
        state.browser_ui.screenshot_path = Some(path);
    }
    if let Some(message) = result.message {
        state.browser_ui.notice = Some(message.clone());
        state.status = common::subject_status("Browser", &message);
    } else {
        state.status = common::subject_status("Browser", state.browser_ui.status.describe());
    }
    if announce {
        let mut lines = vec![state.browser_ui.status.describe()];
        let page = &state.browser_ui.page;
        if !page.url.is_empty() || !page.title.is_empty() {
            lines.push(format!(
                "Page: {}{} ({} tab(s), back {}, forward {}, {})",
                if page.title.is_empty() {
                    "(untitled)"
                } else {
                    &page.title
                },
                if page.url.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", page.url)
                },
                state.browser_ui.tabs.len(),
                page.can_back,
                page.can_forward,
                if result_loading(&state.browser_ui) {
                    "loading"
                } else {
                    "idle"
                },
            ));
        }
        if let Some(notice) = &state.browser_ui.notice {
            lines.push(notice.clone());
        }
        state.push_system(lines.join("\n"));
    }
}

pub(super) fn result_loading(ui: &BrowserUi) -> bool {
    ui.page.loading
}

pub(super) fn apply_failure(
    state: &mut State,
    failure: BrowserFailure,
    announce: bool,
    fallback_url: Option<String>,
) {
    match failure {
        BrowserFailure::Connect { reason } => {
            let previous_port = state.browser_profile.as_ref().map(|profile| profile.port);
            state.browser_ui.status = match previous_port {
                Some(port) => BrowserStatus::Disconnected {
                    port: Some(port),
                    reason: reason.clone(),
                },
                None => BrowserStatus::Unavailable {
                    reason: reason.clone(),
                },
            };
            state.browser_ui.notice = Some(reason.clone());
            state.browser_ui.page.loading = false;
            if let Some(url) = fallback_url
                && open_in_browser(&url)
            {
                state.browser_ui.notice = Some(format!(
                    "Opened system browser; workspace CDP unavailable: {}",
                    crate::util::shorten(&reason, super::model::REASON_SHOWN_CHARS)
                ));
            }
            state.status = common::subject_status("Browser", state.browser_ui.status.describe());
            if announce {
                state.push_system(format!("Browser error: {reason}"));
            }
        }
        BrowserFailure::Operation {
            port,
            status,
            fell_back,
            tabs,
            reason,
        } => {
            state.browser_profile = Some(BrowserProfile { port });
            state.browser_ui.status = status;
            state.browser_ui.tabs = tabs;
            if fell_back {
                state.browser_ui.active_tab = None;
            }
            state.browser_ui.active_tab = valid_active_tab(&state.browser_ui);
            state.browser_ui.page.loading = false;
            state.browser_ui.notice = Some(reason.clone());
            state.status =
                common::short_subject_status("Browser", &reason, super::model::REASON_SHOWN_CHARS);
            if announce {
                state.push_system(format!("Browser error: {reason}"));
            }
        }
    }
}

pub(super) fn apply_browser_result(
    state: &mut State,
    result: Result<BrowserResult, BrowserFailure>,
    announce: bool,
    fallback_url: Option<String>,
) {
    match result {
        Ok(result) => apply_success(state, result, announce),
        Err(failure) => apply_failure(state, failure, announce, fallback_url),
    }
}
