//! The IPC methods State implements. Called from `State::tick` on the UI thread, so they may
//! touch any state; the endpoint already authenticated the caller and checked its capability.

mod fs;
use fs::*;
mod events;
mod git;
mod workspace;
use events::*;
pub(crate) use events::{After, Served};
use git::GitRead;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_companion::cli_queue::CliRequest;
use lumen_platform::ipc::RpcError;
use serde_json::{Value, json};

use crate::State;

type Reply = Result<Value, RpcError>;

/// Largest text accepted for one prompt or note over IPC.
const MAX_USER_TEXT: usize = 20_000;
/// Largest file `fs.read` returns.
const MAX_READ_BYTES: usize = 512 * 1024;

fn str_param<'a>(params: &'a Value, name: &str) -> Result<&'a str, RpcError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| RpcError::invalid(format!("{name} is required")))
}

fn unavailable(method: &str) -> RpcError {
    RpcError::new(
        "not_implemented",
        format!("{method} is not available in this build"),
    )
}

impl State {
    /// Answer up to a few forwarded calls per tick.
    pub(crate) fn serve_ipc_calls(&mut self) -> bool {
        let Some(server) = &self.app.platform.ipc else {
            return false;
        };
        let calls = server.poll(8);
        let changed = !calls.is_empty();
        if changed {
            self.note_feature("ipc");
        }
        let mut published = Vec::new();
        for call in calls {
            let method = call.method.clone();
            lumen_platform::crash::crumb(
                "ipc",
                &format!("{} by {}", call.method, call.principal.label),
            );
            // Git can take seconds: a worker runs it, replies and reports back for the event.
            if let Some(read) = GitRead::parse(&self.ws.cwd, &method, &call.params) {
                let job = serve_on_worker(call, move || read.run());
                self.app.platform.ipc_workers.push(job);
                continue;
            }
            // A report keeps the task's work in git, which takes as long as the worktree is big.
            if method == "orchestration.done" {
                match self.orchestration_done_job(&call.params) {
                    Ok(work) => {
                        let job = serve_then(call, work);
                        self.app.platform.ipc_workers.push(job);
                    }
                    Err(refusal) => {
                        call.reply(Err(refusal));
                        published.push((event_topic(&method).to_owned(), method, false));
                    }
                }
                continue;
            }
            // The process size needs `ps` on some systems.
            if method == "diagnostics.memory" {
                let facts = self.memory_facts();
                let job = serve_on_worker(call, move || facts.reply());
                self.app.platform.ipc_workers.push(job);
                continue;
            }
            let reply = self.ipc_dispatch(&method, &call.params);
            let ok = reply.is_ok();
            call.reply(reply);
            published.push((event_topic(&method).to_owned(), method, ok));
        }
        if let Some(server) = &self.app.platform.ipc {
            for (topic, method, ok) in published {
                server.publish(
                    &topic,
                    json!({ "method": method, "ok": ok, "time": lumen_core::timeutil::now_secs() }),
                );
            }
        }
        changed
    }

    /// Run one control method against this state. The endpoint has already authenticated the
    /// caller; the headless MCP fallback calls this directly for its read-only subset.
    pub fn ipc_dispatch(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        if let Some(reply) = self.ipc_query(method, params) {
            return reply;
        }
        if let Some(reply) = self.ipc_orchestration(method, params) {
            return reply;
        }
        if let Some(read) = GitRead::parse(&self.ws.cwd, method, params) {
            return read.run();
        }
        match method {
            "workspaces.create" => self.ipc_create_workspace(params),
            "approvals.resolve" => {
                let id = params.get("id").and_then(Value::as_u64).or_else(|| {
                    params
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|text| text.parse().ok())
                });
                let id = id.ok_or_else(|| RpcError::invalid("id must be an approval id"))?;
                let decision = match str_param(params, "decision")? {
                    "approve" => lumen_provider::ApprovalDecision::Approve,
                    "deny" => lumen_provider::ApprovalDecision::Deny,
                    _ => return Err(RpcError::invalid("decision must be approve or deny")),
                };
                let Some(asked) = self
                    .pending_approvals()
                    .into_iter()
                    .find(|approval| approval.id == id)
                else {
                    return Err(RpcError::new("not_found", "no such pending approval"));
                };
                // No card stands behind a script: a yes to anything long has to name what
                // was printed.
                let seen = params.get("seen").and_then(Value::as_str);
                let without_viewing =
                    params.get("without_viewing").and_then(Value::as_bool) == Some(true);
                if decision.is_approved() {
                    if let Some(why) = self.script_unread(&asked, seen) {
                        return Err(RpcError::new("unread", why));
                    }
                    if let Some(why) = self.script_unviewed(&asked, seen, without_viewing) {
                        return Err(RpcError::new("unread", why));
                    }
                }
                self.decide_approval_from(id, decision, "local");
                Ok(json!({ "resolved": true }))
            }
            "notes.add" => {
                let text = str_param(params, "text")?;
                if text.chars().count() > MAX_USER_TEXT {
                    return Err(RpcError::invalid(format!(
                        "text is longer than {MAX_USER_TEXT} characters"
                    )));
                }
                self.ipc_add_note(text)
            }
            "diagnostics.memory" => self.memory_facts().reply(),
            _ if method.starts_with("fs.") => self.ipc_files(method, params),
            _ if method.starts_with("settings.") => self.ipc_settings(method, params),
            _ if method.starts_with("automations.")
                || method.starts_with("bots.")
                || method.starts_with("plugins.") =>
            {
                self.ipc_extensions(method, params)
            }
            _ if method.starts_with("open.") || method.starts_with("prompt.") => {
                self.ipc_open(method, params)
            }
            _ if method.starts_with("terminal.") => self.ipc_terminal(method, params),
            _ if method.starts_with("browser.") => self.ipc_browser(method, params),
            _ if method.starts_with("telemetry.")
                || method.starts_with("update.")
                || method.starts_with("notifications.") =>
            {
                self.ipc_service(method, params)
            }
            _ if method.starts_with("window.") || method.starts_with("app.") => {
                self.ipc_window(method, params)
            }
            other => Err(unavailable(other)),
        }
    }

    /// Files inside the workspace.
    fn ipc_files(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "fs.read" => self.ipc_fs_read(params),
            "fs.list" => self.ipc_fs_list(params),
            "fs.write" => self.ipc_fs_write(params),
            "fs.search" => self.ipc_fs_search(params),
            "fs.watch" => {
                let path = self.confined_path(params, "path", true)?;
                let meta = std::fs::metadata(&path);
                match meta {
                    Err(_) => Ok(json!({
                        "path": path.display().to_string(),
                        "exists": false,
                    })),
                    Ok(meta) => {
                        let bytes = read_head(&path, MAX_READ_BYTES).unwrap_or_default();
                        let cap = bytes.len().min(MAX_READ_BYTES);
                        let digest = lumen_core::hash::fnv1a64(&bytes[..cap]);
                        let modified = meta
                            .modified()
                            .ok()
                            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                            .map_or(0, |elapsed| elapsed.as_secs());
                        Ok(json!({
                            "path": path.display().to_string(),
                            "exists": meta.is_file(),
                            "dir": meta.is_dir(),
                            "size": meta.len(),
                            "modified": modified,
                            "digest": format!("{digest:016x}"),
                        }))
                    }
                }
            }
            other => Err(unavailable(other)),
        }
    }

    /// Read the settings, and change the few a script may.
    fn ipc_settings(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "settings.get" => {
                let settings = self.settings();
                Ok(json!({
                    "theme_dark": settings.theme_dark,
                    "vim_mode": settings.vim_mode,
                    "format_on_save": settings.format_on_save,
                    "notifications": settings.notifications,
                    "keepawake_mode": format!("{:?}", settings.keepawake_mode),
                    "provider": settings.provider,
                    "model": settings.model,
                    "effort": format!("{:?}", settings.effort),
                    "permission": settings.permission.as_str(),
                    "pet_enabled": settings.pet_enabled,
                }))
            }
            "settings.set" => {
                let key = str_param(params, "key")?;
                let value = params
                    .get("value")
                    .ok_or_else(|| RpcError::invalid("value is required"))?;
                let bool_value = value
                    .as_bool()
                    .ok_or_else(|| RpcError::invalid("value must be a boolean for this key"))?;
                match key {
                    "theme_dark" => self.app.theme_dark = bool_value,
                    "vim_mode" => self.code.vim_mode = bool_value,
                    "format_on_save" => self.code.format_on_save = bool_value,
                    "notifications" => self.attention.notifications = bool_value,
                    "pet_enabled" => self.set_pet_enabled(bool_value),
                    _ => {
                        return Err(RpcError::invalid(format!(
                            "unknown setting {key:?}; writable: theme_dark, vim_mode, format_on_save, notifications, pet_enabled"
                        )));
                    }
                }
                self.save_now();
                Ok(json!({ "key": key, "value": bool_value }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// Automations, bots and plugins.
    fn ipc_extensions(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "automations.list" => {
                let rows: Vec<Value> = self
                    .automation
                    .automations
                    .items
                    .iter()
                    .map(|item| {
                        json!({
                            "id": item.id, "name": item.name, "schedule": item.schedule,
                            "workspace": item.workspace, "enabled": item.enabled,
                        })
                    })
                    .collect();
                Ok(json!({ "automations": rows }))
            }
            "automations.run" => {
                let id = str_param(params, "id")?.to_owned();
                if !self
                    .automation
                    .automations
                    .items
                    .iter()
                    .any(|item| item.id == id)
                {
                    return Err(RpcError::new("not_found", "no such automation"));
                }
                self.run_automation_now(&id);
                Ok(json!({ "requested": true, "id": id }))
            }
            "bots.list" => {
                let rows: Vec<Value> = self
                    .bots_list()
                    .iter()
                    .map(|bot| json!({ "id": bot.id, "name": bot.name }))
                    .collect();
                Ok(json!({ "bots": rows }))
            }
            "plugins.list" => {
                let rows: Vec<Value> = self
                    .ext
                    .plugins
                    .iter()
                    .map(|plugin| {
                        json!({
                            "id": plugin.id,
                            "name": plugin.manifest.name,
                            "version": plugin.manifest.version,
                            "enabled": plugin.enabled,
                            "trusted": plugin.trusted,
                            "changed": plugin.changed,
                            "source": plugin.source,
                        })
                    })
                    .collect();
                Ok(json!({ "plugins": rows }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// Open things and send prompts, as if typed on the command line.
    fn ipc_open(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "open.file" => {
                let path = str_param(params, "path")?.to_owned();
                if path.contains('\0') {
                    return Err(RpcError::invalid("path contains a NUL byte"));
                }
                let meta = std::fs::metadata(&path)
                    .map_err(|err| RpcError::new("not_found", format!("no such file: {err}")))?;
                if !meta.is_file() {
                    return Err(RpcError::invalid("path is not a regular file"));
                }
                self.apply_cli_request(CliRequest::OpenFile { path });
                Ok(json!({ "requested": true }))
            }
            "open.workspace" => {
                let path = str_param(params, "path")?.to_owned();
                if !Path::new(&path).is_dir() {
                    return Err(RpcError::invalid("path is not a directory"));
                }
                self.apply_cli_request(CliRequest::OpenWorkspace { path });
                Ok(json!({ "requested": true }))
            }
            "open.link" => {
                let url = str_param(params, "url")?.to_owned();
                if lumen_companion::deep_link::parse(&url).is_none() {
                    return Err(RpcError::invalid("not a routed lumen:// link"));
                }
                self.apply_cli_request(CliRequest::OpenLink { url });
                Ok(json!({ "requested": true }))
            }
            "open.session" => {
                let id = str_param(params, "id")?.to_owned();
                if !self.chats.sessions.iter().any(|session| session.id == id) {
                    return Err(RpcError::new("not_found", "no such session"));
                }
                self.apply_cli_request(CliRequest::OpenSession { id });
                Ok(json!({ "requested": true }))
            }
            "prompt.send" => {
                let text = str_param(params, "text")?.to_owned();
                if text.chars().count() > MAX_USER_TEXT {
                    return Err(RpcError::invalid(format!(
                        "text is longer than {MAX_USER_TEXT} characters"
                    )));
                }
                let workspace = params
                    .get("workspace")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let session = params
                    .get("session")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                self.apply_cli_request(CliRequest::SendPrompt {
                    text,
                    workspace,
                    session,
                });
                Ok(json!({ "queued": true }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// The terminal tabs and the viewport a phone may lease.
    fn ipc_terminal(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "terminal.list" => Ok(json!({
                "tabs": self.terminal_tab_info().iter().map(|tab| json!({
                    "title": tab.title, "active": tab.active, "exited": tab.exited,
                })).collect::<Vec<_>>(),
            })),
            "terminal.read" => {
                let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
                let lines = self
                    .terminal_screen()
                    .map(|(lines, _, _, exited)| (lines, exited))
                    .unwrap_or_default();
                let skip = lines.0.len().saturating_sub(limit);
                Ok(json!({
                    "lines": lines.0[skip..],
                    "exited": lines.1,
                }))
            }
            "terminal.send" => {
                let text = str_param(params, "text")?;
                if text.chars().count() > MAX_USER_TEXT {
                    return Err(RpcError::invalid(format!(
                        "text is longer than {MAX_USER_TEXT} characters"
                    )));
                }
                if self.terminal_tab_count() == 0 {
                    return Err(RpcError::new("not_found", "no terminal is open"));
                }
                let enter = params.get("enter").and_then(Value::as_bool).unwrap_or(true);
                let mut bytes = text.as_bytes().to_vec();
                if enter {
                    bytes.push(b'\r');
                }
                self.terminal_send(&bytes);
                Ok(json!({ "sent": bytes.len() }))
            }
            "terminal.create" => {
                if self.terminal_tab_count() == 0 {
                    self.open_terminal();
                } else {
                    self.terminal_new_tab();
                }
                Ok(json!({ "created": true, "tabs": self.terminal_tab_count() }))
            }
            "terminal.close" => {
                self.terminal_close_active_tab();
                Ok(json!({ "closed": true, "tabs": self.terminal_tab_count() }))
            }
            "terminal.selectTab" => {
                let index = params
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| RpcError::invalid("index is required"))?;
                let index = index as usize;
                if index >= self.terminal_tab_count() {
                    return Err(RpcError::invalid("no such terminal tab"));
                }
                self.terminal_select_tab(index);
                Ok(json!({ "selected": index, "tabs": self.terminal_tab_count() }))
            }
            "terminal.rename" => {
                let title = params.get("title").and_then(Value::as_str).unwrap_or("");
                self.terminal_set_title(title);
                Ok(json!({ "title": title }))
            }
            _ if method.ends_with("iewport") || method == "terminal.resize" => {
                self.ipc_viewport(method, params)
            }
            other => Err(unavailable(other)),
        }
    }

    /// The viewport a phone may lease from the desktop.
    fn ipc_viewport(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "terminal.resize" => {
                let cols = params
                    .get("cols")
                    .and_then(Value::as_u64)
                    .map(|value| value.min(u64::from(u16::MAX)) as u16);
                let rows = params
                    .get("rows")
                    .and_then(Value::as_u64)
                    .map(|value| value.min(u64::from(u16::MAX)) as u16);
                if let (Some(cols), Some(rows)) = (cols, rows) {
                    let (rows, cols) = self.terminal_mobile_viewport(cols, rows);
                    Ok(json!({ "updated": true, "applied": true, "cols": cols, "rows": rows }))
                } else {
                    Ok(json!({
                        "resized": false,
                        "detail": "pass cols and rows to lease a mobile viewport; the desktop sizes the terminal otherwise",
                    }))
                }
            }
            "terminal.releaseViewport" => {
                let released = self.terminal_release_mobile_viewport(std::time::Instant::now());
                let (cols, rows, held, _) = self.terminal_mobile_viewport_info();
                Ok(json!({
                    "released": released,
                    "cols": cols,
                    "rows": rows,
                    "held": held,
                }))
            }
            "terminal.restoreViewport" => {
                let restored = self.terminal_restore_for_desktop();
                let (cols, rows, held, _) = self.terminal_mobile_viewport_info();
                Ok(json!({
                    "restored": restored,
                    "cols": cols,
                    "rows": rows,
                    "held": held,
                }))
            }
            "terminal.viewport" => {
                let (cols, rows, held, restoring) = self.terminal_mobile_viewport_info();
                Ok(json!({
                    "cols": cols,
                    "rows": rows,
                    "held": held,
                    "restoring": restoring.is_some(),
                }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// The browser pane.
    fn ipc_browser(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "browser.navigate" => {
                let url = str_param(params, "url")?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(RpcError::invalid("url must be http or https"));
                }
                self.browser_navigate_to(url);
                Ok(json!({ "requested": true }))
            }
            "browser.tab_create" => {
                let url = params
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("about:blank");
                if url.starts_with("http://") || url.starts_with("https://") || url == "about:blank"
                {
                    self.browser_navigate_to(url);
                } else {
                    return Err(RpcError::invalid("url must be http or https"));
                }
                self.browser_tabs_refresh();
                Ok(json!({ "tabs": self.browser_tabs_json() }))
            }
            "browser.tab_close" => {
                let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                if !id.is_empty() && !self.preview.browser_ui.tabs.iter().any(|tab| tab.id == id) {
                    return Err(RpcError::new("not_found", "no such browser tab"));
                }
                self.browser_close_panel();
                Ok(json!({ "closed": id }))
            }
            "browser.tab_switch" => {
                let id = str_param(params, "id")?;
                if !self.preview.browser_ui.tabs.iter().any(|tab| tab.id == id) {
                    return Err(RpcError::new("not_found", "no such browser tab"));
                }
                self.browser_select_tab(id);
                Ok(json!({ "active": id }))
            }
            "browser.back" => {
                self.browser_back();
                Ok(json!({ "requested": true }))
            }
            "browser.forward" => {
                self.browser_forward();
                Ok(json!({ "requested": true }))
            }
            "browser.reload" => {
                self.browser_reload();
                Ok(json!({ "requested": true }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// Telemetry, updates and notifications.
    fn ipc_service(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "telemetry.status" => {
                let pane = self.telemetry_pane();
                Ok(json!({
                    "enabled": pane.enabled, "off_reason": pane.off_reason,
                    "endpoint": pane.endpoint, "logged": pane.logged, "queued": pane.queued,
                }))
            }
            "telemetry.opt_in" => {
                self.set_telemetry_choice(true);
                Ok(json!({ "enabled": true }))
            }
            "telemetry.opt_out" => {
                self.set_telemetry_choice(false);
                Ok(json!({ "enabled": false }))
            }
            "telemetry.flush" => {
                self.flush_telemetry();
                let pane = self.telemetry_pane();
                Ok(json!({ "queued": pane.queued }))
            }
            "update.status" => {
                let settings = self.update_settings();
                Ok(json!({
                    "stage": format!("{:?}", self.update_stage()),
                    "channel": settings.channel.as_str(),
                    "mode": format!("{:?}", settings.mode),
                    "delay_days": settings.delay_days,
                    "notes": self.update_notes(),
                    "assurance": self.update_assurance().map(|value| format!("{value:?}")),
                    "percent": self.update_percent(),
                    "rollback_version": self.update_rollback_version(),
                }))
            }
            "update.check" => {
                self.check_for_updates();
                Ok(json!({ "requested": true }))
            }
            "update.download" => {
                self.download_update();
                Ok(json!({ "requested": true }))
            }
            "update.install" => {
                self.install_update();
                Ok(json!({ "requested": true }))
            }
            "notifications.status" => {
                let status = self.notification_status();
                Ok(json!({
                    "platform": status.platform, "backend": status.backend,
                    "desktop_supported": status.desktop_supported,
                    "tool_available": status.tool_available,
                    "sound_supported": status.sound_supported,
                    "badge_supported": status.badge_supported,
                    "badge_note": status.badge_note, "badge_count": status.badge_count,
                    "permission_note": status.permission_note,
                    "enabled": status.enabled, "sound_enabled": status.sound_enabled,
                    "dnd": status.dnd, "quiet_hours_active": status.quiet_hours_active,
                    "desktop_ready": status.desktop_ready,
                    "blocked_by": status.blocked_by.map(|block| format!("{block:?}")),
                    "last_delivery": status.last_delivery,
                }))
            }
            "notifications.test" => {
                let title = params
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Lumen");
                let body = params
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or("Test notification from Lumen");
                let decision =
                    self.dispatch_desktop("test", &self.ws.cwd.clone(), title, body, true);
                Ok(json!({
                    "delivered": decision.desktop,
                    "sound": decision.sound,
                    "blocked": decision.blocked.map(|block| format!("{block:?}")),
                }))
            }
            "notifications.play_sound" => {
                self.play_notification_sound("turn");
                Ok(json!({ "played": true }))
            }
            "notifications.clear" => {
                self.clear_toasts();
                Ok(json!({ "cleared": true }))
            }
            other => Err(unavailable(other)),
        }
    }

    /// The application and its windows.
    fn ipc_window(&mut self, method: &str, params: &Value) -> Reply {
        match method {
            "app.quit" => {
                self.request_window_command(lumen_input::WindowCommand::Close);
                Ok(json!({ "requested": true }))
            }
            "window.list" => {
                let rows: Vec<Value> = crate::window_registry::live_windows(&self.host.data_dir)
                    .into_iter()
                    .map(|window| {
                        json!({
                            "id": window.id, "pid": window.pid, "workspace": window.workspace,
                            "title": window.title, "started": window.started,
                        })
                    })
                    .collect();
                Ok(json!({ "windows": rows }))
            }
            "window.focus" => {
                let id = str_param(params, "id")?;
                crate::window_registry::request_focus(&self.host.data_dir, id, "ipc")
                    .map_err(|err| RpcError::new("io", err))?;
                Ok(json!({ "focused": id }))
            }
            "app.badge" => Ok(json!({ "count": self.badge_count() })),
            "app.set_badge" => {
                let count = params.get("count").and_then(Value::as_u64).unwrap_or(0);
                let supported = self.set_badge_count(count as usize);
                Ok(json!({ "count": count, "supported": supported }))
            }
            "window.close" | "window.minimize" | "window.maximize" => {
                if let Some(id) = params.get("id").and_then(Value::as_str)
                    && self.current_window_id().as_deref() != Some(id)
                {
                    // Another window process owns that id; only focus has a cross-window channel.
                    crate::window_registry::request_focus(&self.host.data_dir, id, "ipc")
                        .map_err(|err| RpcError::new("io", err))?;
                    return Ok(json!({ "requested": true, "id": id, "focused": true }));
                }
                let command = match method {
                    "window.close" => lumen_input::WindowCommand::Close,
                    "window.minimize" => lumen_input::WindowCommand::Minimize,
                    _ => lumen_input::WindowCommand::ToggleMaximize,
                };
                self.request_window_command(command);
                Ok(json!({ "requested": true }))
            }
            "app.relaunch" => {
                let exe =
                    std::env::current_exe().map_err(|err| RpcError::new("io", err.to_string()))?;
                let mut command = lumen_common::proc::command(exe);
                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let child = command
                    .spawn()
                    .map_err(|err| RpcError::new("io", err.to_string()))?;
                Ok(json!({ "relaunching": true, "pid": child.id() }))
            }
            other => Err(unavailable(other)),
        }
    }
}

#[cfg(test)]
mod read_tests {
    use super::*;

    #[test]
    fn a_file_read_stops_after_the_limit() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-ipc", "head");
        let path = dir.join("big.txt");
        let _ = std::fs::write(&path, "y".repeat(5_000));
        assert_eq!(read_head(&path, 10).map(|bytes| bytes.len()).ok(), Some(11));
    }
}
