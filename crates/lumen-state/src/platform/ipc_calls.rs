//! The IPC methods State implements. Called from `State::tick` on the UI thread, so they may
//! touch any state; the endpoint already authenticated the caller and checked its capability.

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
            let reply = self.ipc_dispatch(&method, &call.params.clone());
            let ok = reply.is_ok();
            lumen_platform::crash::crumb(
                "ipc",
                &format!("{} by {}", call.method, call.principal.label),
            );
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
    #[allow(
        clippy::too_many_lines,
        reason = "one flat match keeps the method table and its handlers easy to audit"
    )]
    pub fn ipc_dispatch(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        if let Some(reply) = self.ipc_query(method, params) {
            return reply;
        }
        if let Some(reply) = self.ipc_orchestration(method, params) {
            return reply;
        }
        match method {
            "workspaces.create" => self.ipc_create_workspace(params),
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
            "browser.navigate" => {
                let url = str_param(params, "url")?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(RpcError::invalid("url must be http or https"));
                }
                self.browser_navigate_to(url);
                Ok(json!({ "requested": true }))
            }
            "app.quit" => {
                self.request_window_command(lumen_input::WindowCommand::Close);
                Ok(json!({ "requested": true }))
            }
            "fs.read" => self.ipc_fs_read(params),
            "fs.list" => self.ipc_fs_list(params),
            "fs.write" => self.ipc_fs_write(params),
            "fs.search" => self.ipc_fs_search(params),
            "git.status" => self.ipc_git(&["status", "--porcelain=v1", "-b"]),
            "git.diff" => self.ipc_git_diff(params),
            "git.branches" => self.ipc_git(&["branch", "-a", "--no-color"]),
            "git.log" => self.ipc_git_log(params),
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
                    "mode": format!("{:?}", settings.mode),
                    "pet_enabled": settings.pet_enabled,
                }))
            }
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
            "diagnostics.memory" => {
                let rss = process_rss_bytes();
                Ok(json!({
                    "pid": std::process::id(),
                    "rss_bytes": rss,
                    "sessions": self.chats.sessions.len(),
                    "pending_approvals": self.pending_approvals().len(),
                    "pending_io": self.has_pending_io(),
                    "version": env!("CARGO_PKG_VERSION"),
                }))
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
            "app.badge" => Ok(json!({ "count": self.badge_count() })),
            "app.set_badge" => {
                let count = params.get("count").and_then(Value::as_u64).unwrap_or(0);
                let supported = self.set_badge_count(count as usize);
                Ok(json!({ "count": count, "supported": supported }))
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
            "terminal.rename" => {
                let title = params.get("title").and_then(Value::as_str).unwrap_or("");
                self.terminal_set_title(title);
                Ok(json!({ "title": title }))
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
            other => Err(RpcError::new(
                "not_implemented",
                format!("{other} is not available in this build"),
            )),
        }
    }

    /// The read-only methods; `None` when `method` is not one of them.
    fn ipc_query(&mut self, method: &str, params: &Value) -> Option<Reply> {
        Some(match method {
            "status" => {
                let mut status = self.status_json();
                status["version"] = json!(env!("CARGO_PKG_VERSION"));
                status["pending_approvals"] = json!(self.pending_approvals().len());
                status["update"] = json!(format!("{:?}", self.update_stage()));
                Ok(status)
            }
            "workspaces.list" => Ok(self.ipc_workspaces()),
            "sessions.list" => Ok(
                json!({ "sessions": self.chats.sessions.iter().enumerate().map(|(index, session)| json!({
                "index": index, "id": session.id, "title": session.title,
                "messages": self.transcript_len(session), "updated": session.updated,
            })).collect::<Vec<_>>() }),
            ),
            "sessions.read" => self.ipc_read_session(params),
            "runs.list" => Ok(json!({
                "busy": self.busy(),
                "active_agents": self.active_agents(),
                "queued_prompts": self.chat.turn.queue.len(),
                "active_session": self.active_session().map(|session| session.id.clone()),
            })),
            "approvals.list" => Ok(json!({ "approvals": self.approvals_for_scripts() })),
            "notes.list" => {
                self.refresh_notes();
                Ok(json!({ "notes": self.notes().iter().map(|note| json!({
                    "file": note.file, "title": note.title, "modified": note.modified, "size": note.size,
                })).collect::<Vec<_>>() }))
            }
            "browser.tabs" => {
                self.browser_tabs_refresh();
                Ok(
                    json!({ "tabs": self.preview.browser_ui.tabs.iter().map(|tab| json!({
                    "id": tab.id, "title": tab.title, "url": tab.url,
                })).collect::<Vec<_>>() }),
                )
            }
            _ => return None,
        })
    }

    fn browser_tabs_json(&self) -> Vec<Value> {
        self.preview
            .browser_ui
            .tabs
            .iter()
            .map(|tab| json!({ "id": tab.id, "title": tab.title, "url": tab.url }))
            .collect()
    }

    fn workspace_root(&self) -> Result<PathBuf, RpcError> {
        lumen_common::paths::canonicalize(&self.ws.cwd).map_err(|err| {
            RpcError::new("io", format!("workspace directory is unavailable: {err}"))
        })
    }

    fn confined_path(
        &self,
        params: &Value,
        name: &str,
        required: bool,
    ) -> Result<PathBuf, RpcError> {
        let raw = match params.get(name).and_then(Value::as_str) {
            Some(text) if !text.trim().is_empty() => text,
            _ if !required => return Ok(self.workspace_root()?.join(".")),
            _ => return Err(RpcError::invalid(format!("{name} is required"))),
        };
        if raw.contains('\0') {
            return Err(RpcError::invalid("path contains a NUL byte"));
        }
        let root = self.workspace_root()?;
        let candidate = Path::new(raw);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let normalized = if joined.exists() {
            lumen_common::paths::canonicalize(&joined)
                .map_err(|err| RpcError::new("io", err.to_string()))?
        } else {
            let parent = joined
                .parent()
                .and_then(|parent| lumen_common::paths::canonicalize(parent).ok())
                .ok_or_else(|| RpcError::invalid("parent directory does not exist"))?;
            let name = joined
                .file_name()
                .ok_or_else(|| RpcError::invalid("path needs a file name"))?;
            parent.join(name)
        };
        if !normalized.starts_with(&root) {
            return Err(RpcError::new(
                "permission_denied",
                "path is outside the current workspace",
            ));
        }
        Ok(normalized)
    }

    fn ipc_fs_read(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", true)?;
        let meta = std::fs::metadata(&path)
            .map_err(|err| RpcError::new("not_found", format!("no such file: {err}")))?;
        if !meta.is_file() {
            return Err(RpcError::invalid("path is not a regular file"));
        }
        let max = params
            .get("max_bytes")
            .and_then(Value::as_u64)
            .map_or(MAX_READ_BYTES, |value| (value as usize).min(MAX_READ_BYTES));
        let bytes = read_head(&path, max).map_err(|err| RpcError::new("io", err.to_string()))?;
        let total = usize::try_from(meta.len())
            .unwrap_or(usize::MAX)
            .max(bytes.len());
        let truncated = total > max;
        let slice = &bytes[..bytes.len().min(max)];
        Ok(json!({
            "path": path.display().to_string(),
            "text": String::from_utf8_lossy(slice),
            "bytes": total,
            "truncated": truncated,
        }))
    }

    fn ipc_fs_list(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", false)?;
        let meta = std::fs::metadata(&path)
            .map_err(|err| RpcError::new("not_found", format!("no such directory: {err}")))?;
        if !meta.is_dir() {
            return Err(RpcError::invalid("path is not a directory"));
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&path)
            .map_err(|err| RpcError::new("io", err.to_string()))?
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == "node_modules" || name == "target" {
                continue;
            }
            let file_type = entry.file_type().ok();
            entries.push(json!({
                "name": name,
                "path": entry.path().display().to_string(),
                "dir": file_type.is_some_and(|kind| kind.is_dir()),
                "symlink": file_type.is_some_and(|kind| kind.is_symlink()),
            }));
            if entries.len() >= 1000 {
                break;
            }
        }
        entries.sort_by(|left, right| {
            left["name"]
                .as_str()
                .unwrap_or("")
                .cmp(right["name"].as_str().unwrap_or(""))
        });
        Ok(json!({ "path": path.display().to_string(), "entries": entries }))
    }

    fn ipc_fs_write(&self, params: &Value) -> Reply {
        let path = self.confined_path(params, "path", true)?;
        let text = params
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::invalid("text is required"))?;
        if text.len() > MAX_READ_BYTES * 2 {
            return Err(RpcError::invalid("text is too large"));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| RpcError::new("io", err.to_string()))?;
        }
        lumen_core::fsutil::write_atomic(&path, text)
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        Ok(json!({ "path": path.display().to_string(), "bytes": text.len() }))
    }

    fn ipc_fs_search(&self, params: &Value) -> Reply {
        let query = str_param(params, "query")?.to_owned();
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 200) as usize;
        let root = self.workspace_root()?;
        let mut results = Vec::new();
        let mut scanned = 0usize;
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            if scanned > 4000 || results.len() >= limit {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if scanned > 4000 || results.len() >= limit {
                    break;
                }
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name == ".git" || name == "node_modules" || name == "target" || name == "dist" {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    stack.push(entry.path());
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() > 1024 * 1024 {
                    continue;
                }
                scanned += 1;
                let Ok(text) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                for (number, line) in text.lines().enumerate() {
                    if line.contains(&query) {
                        let path = entry.path();
                        let relative =
                            crate::util::relative_text(path.strip_prefix(&root).unwrap_or(&path));
                        results.push(json!({
                            "path": relative,
                            "line": number + 1,
                            "text": line.chars().take(240).collect::<String>(),
                        }));
                        if results.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Ok(json!({ "query": query, "results": results, "scanned": scanned }))
    }

    fn run_git_args(&self, args: &[&str]) -> Result<String, RpcError> {
        use lumen_common::proc::{CaptureLimits, WaitOutcome, capture};
        // An external client's request runs on the window thread: bound it, and never let git
        // prompt on a terminal that is not there.
        let mut child = lumen_common::proc::command("git")
            .current_dir(&self.ws.cwd)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        let captured = capture(
            &mut child,
            CaptureLimits {
                timeout: Duration::from_secs(10),
                max_bytes: 16 * 1024 * 1024,
                grace: Duration::from_secs(1),
                timeout_grace: Duration::from_millis(200),
            },
        );
        match captured.outcome {
            WaitOutcome::Exited(status) if status.success() => {
                Ok(String::from_utf8_lossy(&captured.stdout).into_owned())
            }
            WaitOutcome::Exited(_) => Err(RpcError::new(
                "git_failed",
                String::from_utf8_lossy(&captured.stderr).trim().to_owned(),
            )),
            WaitOutcome::TimedOut => Err(RpcError::new("git_failed", "git timed out")),
            WaitOutcome::Failed(err) => Err(RpcError::new("io", err.to_string())),
        }
    }

    fn ipc_git(&self, args: &[&str]) -> Reply {
        let text = self.run_git_args(args)?;
        let lines: Vec<&str> = text.lines().collect();
        Ok(json!({ "output": text, "lines": lines }))
    }

    fn ipc_git_diff(&self, params: &Value) -> Reply {
        let mut args = vec!["diff", "--no-color"];
        if params
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            args.push("--staged");
        }
        if let Some(path) = params.get("path").and_then(Value::as_str) {
            args.push("--");
            args.push(path);
        }
        let text = self.run_git_args(&args)?;
        Ok(json!({ "diff": text }))
    }

    fn ipc_git_log(&self, params: &Value) -> Reply {
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 200);
        let limit = limit.to_string();
        let text = self.run_git_args(&["log", "-n", &limit, "--oneline", "--no-color"])?;
        Ok(json!({ "commits": text.lines().collect::<Vec<_>>() }))
    }

    fn ipc_workspaces(&self) -> Value {
        let windows: Vec<Value> = crate::window_registry::live_windows(&self.host.data_dir)
            .into_iter()
            .map(|window| json!({ "path": window.workspace, "title": window.title, "pid": window.pid }))
            .collect();
        let projects: Vec<Value> = self
            .ws.projects
            .projects
            .iter()
            .map(|project| json!({
                "id": project.id, "name": project.name,
                "members": project.members.iter().map(|member| json!({ "name": member.name, "path": member.path })).collect::<Vec<_>>(),
            }))
            .collect();
        json!({ "current": self.ws.cwd.display().to_string(), "windows": windows, "projects": projects })
    }

    fn ipc_create_workspace(&mut self, params: &Value) -> Reply {
        let repo = str_param(params, "repo")?;
        let branch = str_param(params, "branch")?;
        let repo = Path::new(repo);
        if !repo.is_dir() {
            return Err(RpcError::invalid("repo is not a directory"));
        }
        if lumen_core::branch::BranchName::parse(branch).is_err() {
            return Err(RpcError::invalid("branch is not a valid branch name"));
        }
        let name: String = branch
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect();
        self.set_workspace(repo);
        self.handle_worktree_command(&format!("new {name} {branch}"));
        Ok(json!({ "requested": true, "name": name }))
    }

    fn ipc_read_session(&self, params: &Value) -> Reply {
        let id = str_param(params, "id")?;
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 200);
        let session = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == id)
            .ok_or_else(|| RpcError::new("not_found", "no such session"))?;
        let messages = self
            .transcript(session)
            .ok_or_else(|| RpcError::new("io", "the transcript could not be read back"))?;
        let skip = messages
            .len()
            .saturating_sub(usize::try_from(limit).unwrap_or(20));
        Ok(json!({
            "id": session.id,
            "title": session.title,
            "messages": messages[skip..].iter().map(|msg| json!({
                "role": format!("{:?}", msg.role).to_lowercase(),
                "text": lumen_core::textutil::truncate_with(&msg.text, 8000, "…"),
            })).collect::<Vec<_>>(),
        }))
    }

    fn ipc_add_note(&mut self, text: &str) -> Reply {
        let dir = self.notes_dir();
        std::fs::create_dir_all(&dir).map_err(|err| RpcError::new("io", err.to_string()))?;
        let base = lumen_core::timeutil::now_secs();
        let mut name = format!("note-{base}.md");
        let mut bump = 2u64;
        while dir.join(&name).exists() {
            name = format!("note-{base}-{bump}.md");
            bump += 1;
        }
        lumen_core::fsutil::write_atomic(&dir.join(&name), format!("# Note\n\n{text}\n"))
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        self.refresh_notes();
        Ok(json!({ "file": name }))
    }
}

/// Resident set size of this process in bytes, from `/proc` (Linux) or `ps` (macOS/Unix).
/// Event topic for a mutating IPC method.
fn event_topic(method: &str) -> &'static str {
    let prefix = method.split('.').next().unwrap_or("");
    match prefix {
        "workspaces" | "open" => "workspaces",
        "sessions" | "prompt" | "runs" => "sessions",
        "approvals" => "approvals",
        "notes" => "notes",
        "browser" => "browser",
        "orchestration" => "orchestration",
        "terminal" => "terminal",
        "git" => "git",
        "fs" => "fs",
        "settings" => "settings",
        "telemetry" => "telemetry",
        "update" => "update",
        "notifications" => "notifications",
        "automations" => "automations",
        "bots" => "bots",
        "window" => "window",
        "app" => "app",
        "plugins" => "app",
        _ => "status",
    }
}

fn process_rss_bytes() -> u64 {
    if let Ok(statm) = std::fs::read_to_string("/proc/self/statm")
        && let Some(pages) = statm
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u64>().ok())
    {
        return pages.saturating_mul(4096);
    }
    let pid = std::process::id().to_string();
    let mut command = lumen_common::proc::command("ps");
    command
        .args(["-o", "rss=", "-p", &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return 0;
    };
    let captured = lumen_core::proc::capture(
        &mut child,
        lumen_core::proc::CaptureLimits {
            timeout: Duration::from_secs(2),
            max_bytes: 64,
            grace: Duration::from_millis(100),
            timeout_grace: Duration::from_millis(100),
        },
    );
    String::from_utf8_lossy(&captured.stdout)
        .trim()
        .parse::<u64>()
        .map_or(0, |kb| kb.saturating_mul(1024))
}

/// At most `max` bytes (and one more, to show there is more) from the start of a file.
fn read_head(path: &Path, max: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::fs::File::open(path)?, limit),
        &mut bytes,
    )?;
    Ok(bytes)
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
