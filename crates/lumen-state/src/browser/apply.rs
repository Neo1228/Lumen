//! Landing browser worker results into the panel state and the status line.

use lumen_integrations::browser::ops::{BrowserFailure, BrowserResult, DeviceChange};
use lumen_integrations::browser::{
    BrowserProfile, BrowserStatus, LiveSnapshot, PagePrompt, PagePromptKind, PageTarget,
    find_device_preset,
};

use super::model::BrowserUi;
use crate::State;
use crate::common;
use crate::os::open_in_browser;

pub(super) fn valid_active_tab(ui: &BrowserUi) -> Option<String> {
    let live = || {
        ui.tabs
            .iter()
            .filter(|target| !target.id.starts_with(super::routing::FROZEN_PREFIX))
    };
    ui.active_tab
        .as_deref()
        .filter(|id| live().any(|target| target.id == *id))
        .map(str::to_owned)
        .or_else(|| {
            live()
                .find(|target| !target.url.starts_with("devtools://"))
                .or_else(|| live().next())
                .map(|target| target.id.clone())
        })
}

/// Keep the tabs Memory Saver unloaded in the tab list, after the browser's own tabs.
pub(super) fn append_frozen(ui: &mut BrowserUi) {
    ui.tabs
        .retain(|tab| !tab.id.starts_with(super::routing::FROZEN_PREFIX));
    let frozen: Vec<PageTarget> = ui
        .frozen_tabs
        .iter()
        .map(|tab| PageTarget {
            id: tab.id.clone(),
            url: tab.url.clone(),
            title: tab.title.clone(),
            ws_url: String::new(),
        })
        .collect();
    ui.tabs.extend(frozen);
}

pub(super) fn apply_success(state: &mut State, result: BrowserResult, announce: bool) {
    state.preview.browser_profile = Some(BrowserProfile { port: result.port });
    state.preview.browser_ui.status = result.status;
    state.preview.browser_ui.tabs = result.tabs;
    append_frozen(&mut state.preview.browser_ui);
    if result.fell_back {
        state.preview.browser_ui.active_tab = None;
        state.preview.browser_ui.notice = Some(lumen_i18n::tr(
            "state.msg.selected_page_closed_attached_to_another_page",
        ));
    }
    state.preview.browser_ui.active_tab = valid_active_tab(&state.preview.browser_ui);
    if let Some(page) = result.page {
        if !page.url.is_empty() {
            state.preview.browser_ui.address = page.url.clone();
        }
        state.preview.browser_ui.page = page;
    } else {
        state.preview.browser_ui.page.loading = false;
    }
    if let Some((console, network)) = result.logs {
        state.preview.browser_ui.console = console;
        state.preview.browser_ui.network = network;
    }
    if let Some(find) = result.find {
        state.preview.browser_ui.find_result = find;
    }
    if let Some(change) = result.device {
        state.preview.browser_ui.device = match change {
            DeviceChange::Off => None,
            DeviceChange::Preset(id) => Some(id),
        };
    }
    if let Some((png, path)) = result.screenshot {
        state.preview.browser_ui.screenshot_png = Some(png);
        state.preview.browser_ui.screenshot_path = Some(path);
    }
    if let Some(message) = result.message {
        state.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&message));
        state.status = common::subject_status(&lumen_i18n::tr("state.msg.browser"), &message);
    } else {
        state.status = common::subject_status(
            &lumen_i18n::tr("state.msg.browser"),
            super::status_text(&state.preview.browser_ui.status),
        );
    }
    if announce {
        let mut lines = vec![super::status_text(&state.preview.browser_ui.status)];
        let page = &state.preview.browser_ui.page;
        if !page.url.is_empty() || !page.title.is_empty() {
            lines.push(lumen_i18n::tr_with(
                "korean.msg.page_tab_s_back_forward",
                &[
                    (
                        "a1",
                        &(if page.title.is_empty() {
                            "(untitled)"
                        } else {
                            &page.title
                        }),
                    ),
                    (
                        "a2",
                        &(if page.url.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", page.url)
                        }),
                    ),
                    ("a3", &state.preview.browser_ui.tabs.len()),
                    ("a4", &page.can_back),
                    ("a5", &page.can_forward),
                    (
                        "a6",
                        &(if result_loading(&state.preview.browser_ui) {
                            "loading"
                        } else {
                            "idle"
                        }),
                    ),
                ],
            ));
        }
        if let Some(notice) = &state.preview.browser_ui.notice {
            lines.push(notice.clone());
        }
        state.push_system(lines.join("\n"));
    }
}

pub(super) fn result_loading(ui: &BrowserUi) -> bool {
    ui.page.loading
}

/// Copy one live snapshot into the panel state. Returns true when the
/// snapshot revision was new (the view needs a rebuild).
#[allow(
    clippy::too_many_lines,
    reason = "applies every live snapshot field in one place"
)]
pub(super) fn apply_live_snapshot(state: &mut State, snapshot: LiveSnapshot) -> bool {
    if snapshot.revision == state.preview.browser_ui.live_revision {
        return false;
    }
    let editing_address = state.composer.fields.kb_focus.as_deref() == Some("browser.address");
    let previous_url = state.preview.browser_ui.page.url.clone();
    let ui = &mut state.preview.browser_ui;
    ui.live_revision = snapshot.revision;
    let status_changed = ui.status != snapshot.status;
    if status_changed {
        ui.status = snapshot.status.clone();
        if ui.status.is_connected()
            && let Some(port) = ui.status.port()
            && state
                .preview
                .browser_profile
                .as_ref()
                .map(|profile| profile.port)
                != Some(port)
        {
            state.preview.browser_profile = Some(BrowserProfile { port });
        }
        state.status = common::subject_status(
            &lumen_i18n::tr("state.msg.browser"),
            super::status_text(&ui.status),
        );
        if matches!(
            ui.status,
            BrowserStatus::Disconnected { .. } | BrowserStatus::Unavailable { .. }
        ) {
            ui.mouse_down = false;
        }
    }
    if !snapshot.url.is_empty() {
        if !editing_address {
            ui.address.clone_from(&snapshot.url);
        }
        ui.page.url.clone_from(&snapshot.url);
    }
    ui.page.title.clone_from(&snapshot.title);
    ui.page.can_back = snapshot.can_back;
    ui.page.can_forward = snapshot.can_forward;
    ui.page.loading = snapshot.loading;
    ui.load_progress = snapshot.progress.clamp(0.0, 1.0);
    if snapshot.console != ui.console {
        ui.console = snapshot.console;
    }
    if snapshot.network != ui.network {
        ui.network = snapshot.network;
    }
    ui.downloads = snapshot.downloads;
    ui.cursor = snapshot.cursor;
    ui.agent_cursor = snapshot.agent_cursor;
    if let Some(popup) = snapshot.popup.as_ref()
        && popup.seq != ui.popup_seen
    {
        ui.popup_seen = popup.seq;
        ui.popup_wait = Some(super::model::PopupWait {
            known: ui.tabs.iter().map(|tab| tab.id.clone()).collect(),
            url: popup.url.clone(),
            follow: popup.user_gesture,
            started: std::time::Instant::now(),
        });
    }
    let mut page_menu = None;
    if let Some(probe) = snapshot.probe.as_ref()
        && probe.seq != ui.probe_seen
    {
        ui.probe_seen = probe.seq;
        if let Some((x, y)) = ui.probe_wait.take() {
            page_menu = Some((x, y, probe.clone()));
        }
    }
    apply_prompt(ui, &mut state.layout.pending_focus_key, snapshot.prompt);
    ui.load_failure = snapshot.load_failure;
    ui.dropped_frames = snapshot.dropped_frames;
    if ui.preedit != snapshot.preedit {
        ui.preedit.clone_from(&snapshot.preedit);
    }
    if let Some(find) = snapshot.find
        && ui.find_result != find
    {
        ui.find_result = find;
    }
    if let Some(opened) = snapshot.opened_tab.as_ref()
        && opened.seq != ui.tab_opened_seen
    {
        ui.tab_opened_seen = opened.seq;
        if ui.tab_open_follow && !opened.background {
            ui.tab_open_wait = Some(opened.id.clone());
        }
        ui.tab_open_follow = false;
    }
    apply_tabs(ui, snapshot.tabs, (snapshot.active_tab, snapshot.fell_back));
    let device = snapshot
        .device
        .as_deref()
        .and_then(find_device_preset)
        .map(|preset| preset.id);
    if ui.device != device {
        ui.device = device;
    }
    if snapshot.notice != ui.live_notice {
        ui.live_notice.clone_from(&snapshot.notice);
        if let Some(notice) = snapshot.notice {
            ui.notice = Some(super::text::notice_text(&notice));
        }
    }
    let visited = snapshot.url.starts_with("http") && snapshot.url != previous_url;
    let visit = visited.then(|| (snapshot.url.clone(), snapshot.title.clone()));
    if let Some((url, title)) = visit {
        let _ = lumen_integrations::browser::append_visit(
            &state.ws.cwd,
            &state.host.data_dir,
            &url,
            &title,
        );
        if state.preview.browser_ui.overlay == super::model::BrowserOverlay::History {
            state.browser_history_reload();
        }
    }
    if let Some((x, y, probe)) = page_menu {
        state.browser_open_page_menu(x, y, probe);
    }
    true
}

/// Show the page's next dialog, login or file request, with the focus on its field.
fn apply_prompt(ui: &mut BrowserUi, focus: &mut Option<String>, incoming: Option<PagePrompt>) {
    // A prompt already answered stays hidden until the worker publishes the next one.
    let incoming = incoming.filter(|prompt| Some(prompt.id) != ui.prompt_answered);
    if ui.prompt.as_ref().map(|prompt| prompt.id) != incoming.as_ref().map(|prompt| prompt.id) {
        let snapshot_prompt = incoming;
        let incoming_focus = snapshot_prompt
            .as_ref()
            .and_then(|prompt| match prompt.kind {
                PagePromptKind::Prompt | PagePromptKind::FileChooser { .. } => {
                    Some("browser.prompt.text".to_owned())
                }
                PagePromptKind::HttpAuth { .. } => Some("browser.prompt.user".to_owned()),
                _ => None,
            });
        ui.prompt_input = snapshot_prompt
            .as_ref()
            .map(|prompt| prompt.default_text.clone())
            .unwrap_or_default();
        ui.prompt_pass.clear();
        *focus = incoming_focus;
        ui.file_chooser = State::has_file_chooser();
        ui.prompt = snapshot_prompt;
    }
}

/// The tab strip and which tab the panel is attached to.
fn apply_tabs(
    ui: &mut BrowserUi,
    tabs: Vec<PageTarget>,
    (active_tab, fell_back): (Option<String>, bool),
) {
    if !tabs.is_empty() {
        ui.tabs = tabs;
        append_frozen(ui);
    }
    if fell_back {
        ui.active_tab.clone_from(&active_tab);
        ui.notice = Some(lumen_i18n::tr(
            "state.msg.selected_page_closed_attached_to_another_page",
        ));
    } else if ui.active_tab.is_none()
        || !ui
            .tabs
            .iter()
            .any(|target| ui.active_tab.as_deref() == Some(target.id.as_str()))
    {
        ui.active_tab.clone_from(&active_tab);
    }
    ui.active_tab = valid_active_tab(ui);
}

pub(super) fn apply_failure(
    state: &mut State,
    failure: BrowserFailure,
    announce: bool,
    fallback_url: Option<String>,
) {
    match failure {
        BrowserFailure::Connect { reason } => {
            let previous_port = state
                .preview
                .browser_profile
                .as_ref()
                .map(|profile| profile.port);
            state.preview.browser_ui.status = match previous_port {
                Some(port) => BrowserStatus::Disconnected {
                    port: Some(port),
                    reason: reason.clone(),
                },
                None => BrowserStatus::Unavailable {
                    reason: reason.clone(),
                },
            };
            state.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&reason));
            state.preview.browser_ui.page.loading = false;
            if let Some(url) = fallback_url
                && open_in_browser(&url)
            {
                state.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                    "state.msg.opened_system_browser_workspace_cdp_unavailable_reason",
                    &[(
                        "reason",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                            &(crate::util::shorten(&reason, super::model::REASON_SHOWN_CHARS)),
                        )),
                    )],
                ));
            }
            state.status = common::subject_status(
                &lumen_i18n::tr("state.msg.browser"),
                super::status_text(&state.preview.browser_ui.status),
            );
            if announce {
                state.push_system(lumen_i18n::tr_with(
                    "korean.msg.browser_error",
                    &[("reason", &reason)],
                ));
            }
        }
        BrowserFailure::Operation {
            port,
            status,
            fell_back,
            tabs,
            reason,
        } => {
            state.preview.browser_profile = Some(BrowserProfile { port });
            state.preview.browser_ui.status = status;
            state.preview.browser_ui.tabs = tabs;
            append_frozen(&mut state.preview.browser_ui);
            if fell_back {
                state.preview.browser_ui.active_tab = None;
            }
            state.preview.browser_ui.active_tab = valid_active_tab(&state.preview.browser_ui);
            state.preview.browser_ui.page.loading = false;
            state.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&reason));
            state.status = common::short_subject_status(
                &lumen_i18n::tr("state.msg.browser"),
                &reason,
                super::model::REASON_SHOWN_CHARS,
            );
            if announce {
                state.push_system(lumen_i18n::tr_with(
                    "korean.msg.browser_error",
                    &[("reason", &reason)],
                ));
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
