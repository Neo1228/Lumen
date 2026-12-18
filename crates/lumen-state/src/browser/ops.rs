//! Browser worker operations: CDP calls, recovery, result collection and design capture.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lumen_integrations::browser::{
    BrowserProfile, BrowserStatus, CdpClient, PageState, add_annotation, append_visit,
    clear_data_summary, connect_session, copy_image_to_clipboard, endpoint_alive,
    find_device_preset, format_annotation_for_chat, list_pages,
};

use super::model::{BrowserFailure, BrowserOp, BrowserResult, DeviceChange, OpOutcome};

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

pub(super) fn screenshot_stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub(super) fn run_op(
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
            outcome.message = Some(format!("Navigated to {url}"));
        }
        BrowserOp::Back => {
            if client.back()? {
                let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
                outcome.message = Some("Went back".to_owned());
            } else {
                outcome.message = Some("Already at first history entry".to_owned());
            }
        }
        BrowserOp::Forward => {
            if client.forward()? {
                let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
                outcome.message = Some("Went forward".to_owned());
            } else {
                outcome.message = Some("Already at latest history entry".to_owned());
            }
        }
        BrowserOp::Reload(ignore_cache) => {
            client.reload(*ignore_cache)?;
            let _ = client.wait_until_idle(LOAD_IDLE_WAIT);
            outcome.message = Some("Reloaded".to_owned());
        }
        BrowserOp::Stop => {
            client.stop_loading()?;
            outcome.message = Some("Stopped loading".to_owned());
        }
        BrowserOp::Find {
            query,
            direction,
            case_sensitive,
        } => {
            let result = client.find_in_page(query, *direction, *case_sensitive)?;
            outcome.find = Some(result);
            outcome.message = Some(format!(
                "Find: {} match(es)",
                outcome.find.as_ref().map_or(0, |f| f.matches)
            ));
        }
        BrowserOp::ClearFind => {
            client.clear_find()?;
        }
        BrowserOp::Logs => {
            let _ = client.poll_events(LOGS_POLL);
            outcome.message = Some("Refreshed console and network logs".to_owned());
        }
        BrowserOp::Emulate(requested) => match requested.as_deref() {
            None | Some("") | Some("off") | Some("none") => {
                client.clear_emulation()?;
                outcome.device = Some(DeviceChange::Off);
                outcome.message = Some("Device emulation cleared".to_owned());
            }
            Some(id) => {
                let preset =
                    find_device_preset(id).ok_or_else(|| format!("unknown device preset: {id}"))?;
                client.emulate_device(preset)?;
                outcome.device = Some(DeviceChange::Preset(preset.id));
                outcome.message = Some(format!("Emulating {}", preset.name));
            }
        },
        BrowserOp::ClearData(kind) => {
            client.clear_data((*kind).into())?;
            outcome.message = Some(format!("Cleared {}", clear_data_summary((*kind).into())));
        }
        BrowserOp::Screenshot { path, clipboard } => {
            let _ = client.wait_until_idle(SCREENSHOT_IDLE_WAIT);
            let png = client.screenshot_png()?;
            let target = match path {
                Some(path) => path.clone(),
                None if *clipboard => data_dir
                    .join(SCREENSHOTS_DIR)
                    .join(format!("shot-{}.png", screenshot_stamp())),
                None => return Err("screenshot path is missing".to_owned()),
            };
            if let Some(parent) = target.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("screenshot directory create failed: {err}"))?;
            }
            lumen_core::fsutil::write_atomic(&target, &png)
                .map_err(|err| format!("Screenshot write failed: {err}"))?;
            let mut message = format!("Screenshot saved: {}", target.display());
            if *clipboard {
                copy_image_to_clipboard(&target)?;
                message.push_str(" · copied to clipboard");
            }
            outcome.screenshot = Some((png, target));
            outcome.message = Some(message);
        }
    }
    Ok(outcome)
}

pub(super) fn finish_result(
    mut handle: lumen_integrations::browser::BrowserHandle,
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

pub(super) fn run_browser_op(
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

pub(super) fn record_nav_visit(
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

pub(super) type Design = Result<(BrowserProfile, String, String), String>;

/// Worker half of `/browser design`: launch/attach, capture the element, store the annotation.
/// `Err` is the finished status line.
pub(super) fn capture_design(
    cwd: &Path,
    data_dir: &Path,
    target_id: Option<&str>,
    selector: &str,
    note: &str,
) -> Design {
    let profile = lumen_integrations::browser::launch(cwd, data_dir, None)
        .map_err(|err| format!("Browser unavailable: {err}"))?;
    let mut client = match target_id {
        Some(id) => CdpClient::connect_target(profile.port, id)
            .or_else(|_| CdpClient::connect(profile.port, None)),
        None => CdpClient::connect(profile.port, None),
    }
    .map_err(|err| format!("CDP connect failed: {err}"))?;
    let _ = client.wait_until_idle(SCREENSHOT_IDLE_WAIT);
    let (html, css, _selector) = client
        .capture_element(selector)
        .map_err(|err| format!("Element capture failed: {err}"))?;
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
    let annotation = add_annotation(cwd, data_dir, &url, selector, &html, &css, note)
        .map_err(|err| format!("Design annotation failed: {err}"))?;
    let text = format_annotation_for_chat(&annotation);
    Ok((profile, text, annotation.id))
}
