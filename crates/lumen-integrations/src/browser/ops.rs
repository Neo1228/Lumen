//! Browser worker operations: CDP calls, recovery, result collection and design capture.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::browser::{
    BrowserProfile, BrowserStatus, CdpClient, ClearKind, ConsoleEntry, FindDirection, FindResult,
    NetworkEntry, PageState, PageTarget, append_visit, clear_data_summary, connect_session,
    copy_image_to_clipboard, endpoint_alive, find_device_preset, list_pages,
};

pub type Design = Result<(BrowserProfile, DesignPick), String>;

/// The element a Design Mode press picked, waiting for the note.
#[derive(Clone, Debug, Default)]
pub struct DesignPick {
    pub url: String,
    pub selector: String,
    pub html: String,
    pub css: String,
    /// PNG of the element alone; `None` when the page could not be captured.
    pub shot: Option<Vec<u8>>,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserClearKind {
    Cookies,
    Storage,
    Cache,
    All,
}

impl From<BrowserClearKind> for ClearKind {
    fn from(kind: BrowserClearKind) -> Self {
        match kind {
            BrowserClearKind::Cookies => ClearKind::Cookies,
            BrowserClearKind::Storage => ClearKind::Storage,
            BrowserClearKind::Cache => ClearKind::Cache,
            BrowserClearKind::All => ClearKind::All,
        }
    }
}

#[derive(Clone, Debug)]
pub enum BrowserOp {
    Refresh,
    Navigate(String),
    Back,
    Forward,
    Reload(bool),
    Stop,
    Find {
        query: String,
        direction: FindDirection,
        case_sensitive: bool,
    },
    ClearFind,
    Logs,
    Emulate(Option<String>),
    ClearData(BrowserClearKind),
    Screenshot {
        path: Option<PathBuf>,
        clipboard: bool,
    },
}

impl BrowserOp {
    /// Logs are captured when an action starts or changes the page; other
    /// actions keep whatever the panel already showed.
    pub fn captures_logs(&self) -> bool {
        matches!(
            self,
            Self::Refresh
                | Self::Logs
                | Self::Navigate(_)
                | Self::Back
                | Self::Forward
                | Self::Reload(_)
                | Self::Stop
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Refresh => "browser refresh",
            Self::Navigate(_) => "browser navigate",
            Self::Back => "browser back",
            Self::Forward => "browser forward",
            Self::Reload(_) => "browser reload",
            Self::Stop => "browser stop",
            Self::Find { .. } => "browser find",
            Self::ClearFind => "browser find clear",
            Self::Logs => "browser logs",
            Self::Emulate(_) => "browser device",
            Self::ClearData(_) => "browser clear data",
            Self::Screenshot { .. } => "browser screenshot",
        }
    }
}

/// Device emulation change a browser operation reports: cleared, or a preset turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceChange {
    Off,
    Preset(&'static str),
}

#[derive(Default)]
pub struct OpOutcome {
    pub message: Option<String>,
    pub find: Option<FindResult>,
    pub device: Option<DeviceChange>,
    pub screenshot: Option<(Vec<u8>, PathBuf)>,
}

pub struct BrowserResult {
    pub port: u16,
    pub status: BrowserStatus,
    pub fell_back: bool,
    pub page: Option<PageState>,
    pub tabs: Vec<PageTarget>,
    pub logs: Option<(Vec<ConsoleEntry>, Vec<NetworkEntry>)>,
    pub find: Option<FindResult>,
    pub device: Option<DeviceChange>,
    pub screenshot: Option<(Vec<u8>, PathBuf)>,
    pub message: Option<String>,
}

pub enum BrowserFailure {
    Connect {
        reason: String,
    },
    Operation {
        port: u16,
        status: BrowserStatus,
        fell_back: bool,
        tabs: Vec<PageTarget>,
        reason: String,
    },
}

/// Short event drain after a browser command so console/network logs catch up.
const EVENT_POLL_SETTLE: Duration = Duration::from_millis(120);
/// Longest wait for a navigation/reload to report idle.
const LOAD_IDLE_WAIT: Duration = Duration::from_secs(3);
/// Longest wait for idle before taking a screenshot.
const SCREENSHOT_IDLE_WAIT: Duration = Duration::from_secs(2);
/// Event drain window when the user asks to refresh logs.
const LOGS_POLL: Duration = Duration::from_millis(250);
/// Data-directory subfolder for clipboard screenshots.
const SCREENSHOTS_DIR: &str = "browser-screenshots";

pub fn screenshot_stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[allow(
    clippy::too_many_lines,
    reason = "one match over worker operations sharing outcome bookkeeping"
)]
pub fn run_op(
    client: &mut CdpClient,
    op: &BrowserOp,
    data_dir: &Path,
) -> Result<OpOutcome, String> {
    let mut outcome = OpOutcome::default();
    match op {
        BrowserOp::Refresh => {
            let _ = client.poll_events(EVENT_POLL_SETTLE);
        }
        BrowserOp::Navigate(url) => {
            client.navigate(url)?;
            let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
            outcome.message = Some(lumen_i18n::tr_args(
                "state.msg.navigated_to_url",
                &[("url", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&url)))],
            ));
        }
        BrowserOp::Back => {
            if client.back()? {
                let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
                outcome.message = Some(lumen_i18n::tr("state.msg.went_back"));
            } else {
                outcome.message = Some(lumen_i18n::tr("state.msg.already_at_first_history_entry"));
            }
        }
        BrowserOp::Forward => {
            if client.forward()? {
                let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
                outcome.message = Some(lumen_i18n::tr("state.msg.went_forward"));
            } else {
                outcome.message = Some(lumen_i18n::tr("state.msg.already_at_latest_history_entry"));
            }
        }
        BrowserOp::Reload(ignore_cache) => {
            client.reload(*ignore_cache)?;
            let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
            outcome.message = Some(lumen_i18n::tr("state.msg.reloaded"));
        }
        BrowserOp::Stop => {
            client.stop_loading()?;
            outcome.message = Some(lumen_i18n::tr("state.msg.stopped_loading"));
        }
        BrowserOp::Find {
            query,
            direction,
            case_sensitive,
        } => {
            let result = client.find_in_page(query, *direction, *case_sensitive)?;
            outcome.find = Some(result);
            outcome.message = Some(lumen_i18n::tr_args(
                "a11y_i18n.plural.state.msg.find_count_match_es",
                &[(
                    "count",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(outcome.find.as_ref().map_or(0, |f| f.matches)),
                    )),
                )],
            ));
        }
        BrowserOp::ClearFind => {
            client.clear_find()?;
        }
        BrowserOp::Logs => {
            let _ = client.poll_events(LOGS_POLL);
            outcome.message = Some(lumen_i18n::tr(
                "state.msg.refreshed_console_and_network_logs",
            ));
        }
        BrowserOp::Emulate(requested) => match requested.as_deref() {
            None | Some("") | Some("off") | Some("none") => {
                client.clear_emulation()?;
                outcome.device = Some(DeviceChange::Off);
                outcome.message = Some(lumen_i18n::tr("state.msg.device_emulation_cleared"));
            }
            Some(id) => {
                let preset = find_device_preset(id).ok_or_else(|| {
                    lumen_i18n::tr_args(
                        "state.msg.unknown_device_preset_id",
                        &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
                    )
                })?;
                client.emulate_device(preset)?;
                outcome.device = Some(DeviceChange::Preset(preset.id));
                outcome.message = Some(lumen_i18n::tr_args(
                    "state.msg.emulating_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(preset.name))),
                    )],
                ));
            }
        },
        BrowserOp::ClearData(kind) => {
            client.clear_data((*kind).into())?;
            outcome.message = Some(lumen_i18n::tr_args(
                "state.msg.cleared_what",
                &[(
                    "what",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(clear_data_summary((*kind).into())),
                    )),
                )],
            ));
        }
        BrowserOp::Screenshot { path, clipboard } => {
            let _ = client.wait_until_idle(SCREENSHOT_IDLE_WAIT);
            let png = client.screenshot_png()?;
            let target = match path {
                Some(path) => path.clone(),
                None if *clipboard => data_dir
                    .join(SCREENSHOTS_DIR)
                    .join(format!("shot-{}.png", screenshot_stamp())),
                None => {
                    return Err(lumen_i18n::tr("state.msg.screenshot_path_is_missing").to_owned());
                }
            };
            if let Some(parent) = target.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|err| {
                    lumen_i18n::tr_args(
                        "state.msg.screenshot_directory_create_failed_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    )
                })?;
            }
            lumen_core::fsutil::write_atomic(&target, &png).map_err(|err| {
                lumen_i18n::tr_args(
                    "state.msg.screenshot_write_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                )
            })?;
            let mut message = lumen_i18n::tr_args(
                "state.msg.screenshot_saved_path",
                &[(
                    "path",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(target.display()))),
                )],
            );
            if *clipboard {
                copy_image_to_clipboard(&target)?;
                message.push_str(&lumen_i18n::tr("state.msg.copied_to_clipboard"));
            }
            outcome.screenshot = Some((png, target));
            outcome.message = Some(message);
        }
    }
    Ok(outcome)
}

pub fn finish_result(
    mut handle: crate::browser::BrowserHandle,
    op: &BrowserOp,
    outcome: OpOutcome,
) -> BrowserResult {
    let port = handle.port;
    let _ = handle.client.poll_events(EVENT_POLL_SETTLE);
    let page = handle.client.page_state().ok();
    let tabs = list_pages(port).unwrap_or_default();
    let logs = op.captures_logs().then(|| {
        (
            handle.client.console_log().iter().cloned().collect(),
            handle.client.network_log().iter().cloned().collect(),
        )
    });
    BrowserResult {
        port,
        status: handle.status,
        fell_back: handle.fell_back_to_other_page,
        page,
        tabs,
        logs,
        find: outcome.find,
        device: outcome.device,
        screenshot: outcome.screenshot,
        message: outcome.message,
    }
}

pub fn run_browser_op(
    workspace: &Path,
    data_dir: &Path,
    previous_port: Option<u16>,
    target_id: Option<&str>,
    op: &BrowserOp,
) -> Result<BrowserResult, BrowserFailure> {
    let connect = |prev: Option<u16>, target: Option<&str>| {
        connect_session(workspace, data_dir, prev, target, None).map_err(|reason| {
            BrowserFailure::Connect {
                reason: reason.to_string(),
            }
        })
    };
    let mut handle = connect(previous_port, target_id)?;
    let first = run_op(&mut handle.client, op, data_dir);
    if first.is_err() && !endpoint_alive(handle.port) {
        // The browser went away mid-action: attach a fresh one and retry once.
        let mut retry = connect(Some(handle.port), target_id)?;
        if !matches!(retry.status, BrowserStatus::Recovered { .. }) {
            retry.status = BrowserStatus::Recovered {
                port: retry.port,
                reason: "browser restarted after disconnect".to_owned(),
            };
        }
        let outcome = run_op(&mut retry.client, op, data_dir).map_err(|reason| {
            BrowserFailure::Operation {
                port: retry.port,
                status: retry.status.clone(),
                fell_back: retry.fell_back_to_other_page,
                tabs: list_pages(retry.port).unwrap_or_default(),
                reason,
            }
        })?;
        let result = finish_result(retry, op, outcome);
        record_nav_visit(workspace, data_dir, op, result.page.as_ref());
        return Ok(result);
    }
    let outcome = match first {
        Ok(outcome) => outcome,
        Err(reason) => {
            if endpoint_alive(handle.port) {
                let tabs = list_pages(handle.port).unwrap_or_default();
                return Err(BrowserFailure::Operation {
                    port: handle.port,
                    status: handle.status.clone(),
                    fell_back: handle.fell_back_to_other_page,
                    tabs,
                    reason,
                });
            }
            return Err(BrowserFailure::Connect { reason });
        }
    };
    let result = finish_result(handle, op, outcome);
    record_nav_visit(workspace, data_dir, op, result.page.as_ref());
    Ok(result)
}

pub fn record_nav_visit(
    workspace: &Path,
    data_dir: &Path,
    op: &BrowserOp,
    page: Option<&PageState>,
) {
    let BrowserOp::Navigate(url) = op else {
        return;
    };
    let title = page
        .map(|page| page.title.trim())
        .filter(|title| !title.is_empty() && *title != url)
        .unwrap_or(url)
        .to_owned();
    let _ = append_visit(workspace, data_dir, url, &title);
}

/// Page script: a CSS selector for the element at viewport point (`x`, `y`), empty when none.
pub fn selector_at_script(x: f32, y: f32) -> String {
    format!(
        "(function(x,y){{var e=document.elementFromPoint(x,y);if(!e)return '';var p=[];\
while(e&&e.nodeType===1&&e!==document.documentElement){{if(e.id){{p.unshift('#'+CSS.escape(e.id));break;}}\
var n=e.tagName.toLowerCase(),i=1,s=e;while((s=s.previousElementSibling)){{if(s.tagName===e.tagName)i++;}}\
p.unshift(n+':nth-of-type('+i+')');e=e.parentElement;}}return p.join(' > ');}})({x:.1},{y:.1})"
    )
}

/// Worker half of the element picker: attach, find the element under the click and return its
/// selector with the profile that was attached.
pub fn pick_selector_at(
    cwd: &Path,
    data_dir: &Path,
    target_id: Option<&str>,
    x: f32,
    y: f32,
) -> Result<(BrowserProfile, String), String> {
    let profile = crate::browser::launch(cwd, data_dir, None)
        .map_err(|err| lumen_i18n::tr_with("korean.msg.browser_unavailable", &[("err", &err)]))?;
    let mut client = match target_id {
        Some(id) => CdpClient::connect_target(profile.port, id)
            .or_else(|_| CdpClient::connect(profile.port, None)),
        None => CdpClient::connect(profile.port, None),
    }
    .map_err(|err| lumen_i18n::tr_with("korean.msg.cdp_connect_failed", &[("err", &err)]))?;
    let value = client
        .evaluate(&selector_at_script(x, y))
        .map_err(|err| lumen_i18n::tr_with("korean.msg.element_lookup_failed", &[("err", &err)]))?;
    let selector = value
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("result")
                .and_then(|v| v.get("value"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if selector.is_empty() {
        return Err(lumen_i18n::tr("korean.msg.no_element_at_that_point"));
    }
    Ok((profile, selector))
}

/// Worker half of Grab: the element's markup and styles as one text for the clipboard.
pub fn grab_element(
    cwd: &Path,
    data_dir: &Path,
    target_id: Option<&str>,
    x: f32,
    y: f32,
) -> Result<(BrowserProfile, String), String> {
    let (profile, selector) = pick_selector_at(cwd, data_dir, target_id, x, y)?;
    let mut client = match target_id {
        Some(id) => CdpClient::connect_target(profile.port, id)
            .or_else(|_| CdpClient::connect(profile.port, None)),
        None => CdpClient::connect(profile.port, None),
    }
    .map_err(|err| lumen_i18n::tr_with("korean.msg.cdp_connect_failed", &[("err", &err)]))?;
    let (html, css, _) = client.capture_element(&selector).map_err(|err| {
        lumen_i18n::tr_with("korean.msg.element_capture_failed", &[("err", &err)])
    })?;
    Ok((profile, format!("{selector}\n\n{html}\n\n{css}")))
}

/// Worker half of Design Mode: attach, then read the element's markup, style and picture.
/// `Err` is the finished status line.
pub fn capture_design(
    cwd: &Path,
    data_dir: &Path,
    target_id: Option<&str>,
    selector: &str,
) -> Design {
    let profile = crate::browser::launch(cwd, data_dir, None)
        .map_err(|err| lumen_i18n::tr_with("korean.msg.browser_unavailable", &[("err", &err)]))?;
    let mut client = match target_id {
        Some(id) => CdpClient::connect_target(profile.port, id)
            .or_else(|_| CdpClient::connect(profile.port, None)),
        None => CdpClient::connect(profile.port, None),
    }
    .map_err(|err| lumen_i18n::tr_with("korean.msg.cdp_connect_failed", &[("err", &err)]))?;
    let _ = client.wait_until_idle(SCREENSHOT_IDLE_WAIT);
    let (html, css, _selector) = client.capture_element(selector).map_err(|err| {
        lumen_i18n::tr_with("korean.msg.element_capture_failed", &[("err", &err)])
    })?;
    // A missing picture still leaves a usable message, so it is not an error.
    let shot = client.element_screenshot(selector).ok();
    let url = client
        .evaluate("location.href")
        .ok()
        .and_then(|value| {
            value.as_str().map(str::to_owned).or_else(|| {
                value
                    .get("result")
                    .and_then(|v| v.get("value"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
        })
        .unwrap_or_default();
    Ok((
        profile,
        DesignPick {
            url,
            selector: selector.to_owned(),
            html,
            css,
            shot,
            note: String::new(),
        },
    ))
}
