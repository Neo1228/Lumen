//! The CDP session: commands, responses and events.

use super::*;

pub(super) enum PendingCall {
    Navigate,
    BackHistory,
    ForwardHistory,
    StateQuery,
    Find,
    Title,
    UserAgent,
    Probe,
}

#[derive(Deserialize)]
pub(super) struct Incoming {
    pub(super) id: Option<u64>,
    pub(super) error: Option<ProtocolError>,
    pub(super) result: Option<Value>,
    pub(super) method: Option<String>,
    pub(super) params: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct ProtocolError {
    pub(super) message: Option<String>,
}

pub(super) struct Session {
    pub(super) stream: ws::WsStream,
    pub(super) next_id: u64,
    pub(super) pending: HashMap<u64, (PendingCall, Instant)>,
    pub(super) log: EventLog,
    pub(super) shared: Arc<LiveShared>,
    pub(super) stopped: Arc<AtomicBool>,
    pub(super) port: u16,
    pub(super) direct: bool,
    /// Profile folder of the browser Lumen launched.
    pub(super) profile: Option<PathBuf>,
    /// Mouse buttons down in the page, as a CDP `buttons` mask: a move is a drag while set.
    pub(super) buttons_held: i32,
    /// Click count of the last press; its release must report the same one.
    pub(super) press_clicks: u32,
    pub(super) viewport: (f32, f32),
    pub(super) device: Option<&'static str>,
    pub(super) original_ua: Option<String>,
    /// Identity requested by the settings; applied once `original_ua` is known.
    pub(super) ua_mode: UserAgentMode,
    /// A user agent override is active on the page (identity or device preset).
    pub(super) ua_overridden: bool,
    /// Page zoom factor (1.0 = 100%).
    pub(super) zoom: f64,
    pub(super) tab_seq: u64,
    pub(super) probe_seq: u64,
    pub(super) main_frame: Option<String>,
    pub(super) frames: FramePacer,
    pub(super) agent_cursor_seq: u64,
    pub(super) prompts: PromptQueue,
    /// Last failed document request, used to explain the next error page.
    pub(super) document_error: Option<String>,
}

/// Zoom factor of a percentage, kept in the range the browser panel offers.
pub(super) fn zoom_factor(percent: u16) -> f64 {
    f64::from(percent.clamp(50, 300)) / 100.0
}

pub(super) fn cap_title(title: &str) -> String {
    if title.chars().count() <= MAX_LIVE_TITLE_CHARS {
        return title.to_owned();
    }
    let mut out: String = title.chars().take(MAX_LIVE_TITLE_CHARS).collect();
    out.push('…');
    out
}

pub(super) fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then(|| format!("{scheme}://{authority}"))
}

pub(super) fn css_modifiers(modifiers: u32) -> u32 {
    modifiers & 0x0f
}

impl Session {
    pub(super) fn send(&mut self, method: &str, params: Value) -> Result<u64, IntegrationsError> {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let request = json!({"id": id, "method": method, "params": params}).to_string();
        ws::send_text(&mut self.stream, &request)
            .map_err(|err| format!("CDP send failed for {method}: {err}"))?;
        Ok(id)
    }

    pub(super) fn send_pending(
        &mut self,
        method: &str,
        params: Value,
        call: PendingCall,
    ) -> Result<(), IntegrationsError> {
        if self.pending.len() >= MAX_PENDING
            && let Some(oldest) = self
                .pending
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(id, _)| *id)
        {
            self.pending.remove(&oldest);
        }
        let id = self.send(method, params)?;
        self.pending.insert(id, (call, Instant::now()));
        Ok(())
    }

    pub(super) fn fire(&mut self, method: &str, params: Value) -> Result<(), IntegrationsError> {
        let _ = self.send(method, params)?;
        Ok(())
    }

    pub(super) fn bootstrap(&mut self) -> Result<(), IntegrationsError> {
        for domain in ["Page", "Runtime", "Log", "Network"] {
            self.fire(&format!("{domain}.enable"), json!({}))?;
        }
        self.fire("Runtime.addBinding", json!({"name": CURSOR_BINDING}))?;
        self.fire("Runtime.addBinding", json!({"name": TITLE_BINDING}))?;
        self.fire(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": OBSERVER_JS}),
        )?;
        self.fire(
            "Runtime.evaluate",
            json!({"expression": OBSERVER_JS, "returnByValue": true}),
        )?;
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": "navigator.userAgent", "returnByValue": true}),
            PendingCall::UserAgent,
        )?;
        self.fire("Page.setDownloadBehavior", json!({"behavior": "default"}))?;
        // Without these the page parks forever on HTTP auth and file inputs.
        self.fire(
            "Fetch.enable",
            json!({
                "handleAuthRequests": true,
                "patterns": [{"urlPattern": "*", "requestStage": "Request"}],
            }),
        )?;
        self.fire(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled": true}),
        )?;
        self.apply_viewport()?;
        self.query_state()?;
        Ok(())
    }

    pub(super) fn query_state(&mut self) -> Result<(), IntegrationsError> {
        self.send_pending(
            "Page.getNavigationHistory",
            json!({}),
            PendingCall::StateQuery,
        )?;
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": "document.title", "returnByValue": true}),
            PendingCall::Title,
        )
    }

    pub(super) fn apply_viewport(&mut self) -> Result<(), IntegrationsError> {
        let (width, height) = (
            self.viewport.0.max(80.0).round(),
            self.viewport.1.max(80.0).round(),
        );
        let (frame_w, frame_h) = match self.device {
            Some(id) => match device_preset(id) {
                Some(preset) => (preset.width as f32, preset.height as f32),
                None => (width, height),
            },
            None => {
                // Zoom shrinks the CSS viewport and raises the pixel ratio by the same factor,
                // so the screencast keeps the pane's size while the page lays out zoomed.
                let zoom = self.zoom;
                self.fire(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": (f64::from(width) / zoom).round().max(1.0) as u32,
                        "height": (f64::from(height) / zoom).round().max(1.0) as u32,
                        "deviceScaleFactor": zoom,
                        "mobile": false,
                        "screenWidth": width as u32,
                        "screenHeight": height as u32,
                    }),
                )?;
                (width, height)
            }
        };
        self.start_screencast(frame_w, frame_h)
    }

    pub(super) fn start_screencast(
        &mut self,
        frame_w: f32,
        frame_h: f32,
    ) -> Result<(), IntegrationsError> {
        self.fire(
            "Page.startScreencast",
            json!({
                "format": SCREENCAST_FORMAT,
                "quality": SCREENCAST_QUALITY,
                "maxWidth": frame_w.max(80.0) as u32,
                "maxHeight": frame_h.max(80.0) as u32,
                "everyNthFrame": 1,
            }),
        )
    }

    pub(super) fn run(
        &mut self,
        commands: &Receiver<LiveCommand>,
    ) -> Result<(), IntegrationsError> {
        loop {
            self.sync_agent_cursor();
            if self.stopped.load(Ordering::Relaxed) {
                let _ = self.fire("Page.stopScreencast", json!({}));
                return Ok(());
            }
            let mut drained = 0usize;
            loop {
                match commands.try_recv() {
                    Ok(LiveCommand::Shutdown) => {
                        let _ = self.fire("Page.stopScreencast", json!({}));
                        return Ok(());
                    }
                    Ok(command) => {
                        self.command(command)?;
                        self.frames.active = Some(Instant::now());
                        drained += 1;
                        if drained >= 64 {
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let slice = self.frames.read_slice(Instant::now());
            match ws::read_message_timeout(&mut self.stream, slice) {
                Ok(Some(data)) => {
                    self.frames.active = Some(Instant::now());
                    self.handle_message(&data)?;
                }
                Ok(None) => {}
                Err(err) => return Err(err),
            }
            let now = Instant::now();
            self.ack_frame(now)?;
            self.pending
                .retain(|_, (_, at)| now.duration_since(*at) < PENDING_TTL);
        }
    }

    pub(super) fn ack_frame(&mut self, now: Instant) -> Result<(), IntegrationsError> {
        if let Some(session_id) = self.frames.due(now) {
            self.fire("Page.screencastFrameAck", json!({"sessionId": session_id}))?;
        }
        Ok(())
    }

    /// Copy a changed agent cursor position into the shared snapshot for the pane overlay.
    pub(super) fn sync_agent_cursor(&mut self) {
        let Some(cursor) = crate::browser::agent::current_agent_cursor() else {
            return;
        };
        if cursor.seq == self.agent_cursor_seq {
            return;
        }
        self.agent_cursor_seq = cursor.seq;
        self.shared.update(|snapshot| {
            snapshot.agent_cursor = Some(cursor);
        });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat dispatch over the small CDP command set reads clearly"
    )]
    pub(super) fn command(&mut self, command: LiveCommand) -> Result<(), IntegrationsError> {
        match command {
            LiveCommand::Navigate(url) => {
                self.send_pending("Page.navigate", json!({"url": url}), PendingCall::Navigate)?;
                self.shared.update(|snapshot| {
                    snapshot.url.clone_from(&url);
                    snapshot.loading = true;
                    snapshot.progress = PROGRESS_STARTED;
                    snapshot.notice = Some(format!("Loading {url}"));
                });
            }
            LiveCommand::Back => {
                self.send_pending(
                    "Page.getNavigationHistory",
                    json!({}),
                    PendingCall::BackHistory,
                )?;
            }
            LiveCommand::Forward => {
                self.send_pending(
                    "Page.getNavigationHistory",
                    json!({}),
                    PendingCall::ForwardHistory,
                )?;
            }
            LiveCommand::Reload { ignore_cache } => {
                self.fire("Page.reload", json!({"ignoreCache": ignore_cache}))?;
                self.shared.update(|snapshot| {
                    snapshot.loading = true;
                    snapshot.progress = PROGRESS_STARTED;
                });
            }
            LiveCommand::Stop => {
                self.fire("Page.stopLoading", json!({}))?;
                self.shared.update(|snapshot| {
                    snapshot.loading = false;
                    snapshot.progress = PROGRESS_COMPLETE;
                });
            }
            LiveCommand::Resize { width, height } => {
                let next = (width.max(80.0), height.max(80.0));
                let changed = (next.0 - self.viewport.0).abs() >= 0.5
                    || (next.1 - self.viewport.1).abs() >= 0.5;
                self.viewport = next;
                if changed {
                    self.apply_viewport()?;
                }
            }
            LiveCommand::MouseMove { x, y } => {
                let (x, y) = self.page_point(x, y);
                let held = self.buttons_held;
                let button = [LiveButton::Left, LiveButton::Middle, LiveButton::Right]
                    .into_iter()
                    .find(|button| held & button.mask() != 0)
                    .map_or("none", LiveButton::cdp);
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": held}),
                )?;
            }
            LiveCommand::MouseButton {
                x,
                y,
                button,
                down,
                click_count,
                modifiers,
            } => self.mouse_button((x, y), button, down, click_count, modifiers)?,
            LiveCommand::MouseWheel {
                x,
                y,
                delta_x,
                delta_y,
                modifiers,
            } => {
                let (x, y) = self.page_point(x, y);
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseWheel",
                        "x": x,
                        "y": y,
                        "deltaX": delta_x,
                        "deltaY": delta_y,
                        "modifiers": css_modifiers(modifiers),
                    }),
                )?;
            }
            LiveCommand::Key(key) => self.key_press(key)?,
            LiveCommand::InsertText(text) => {
                let had_preedit = self.shared.update(|snapshot| {
                    let had = !snapshot.preedit.is_empty();
                    snapshot.preedit.clear();
                    had
                });
                if had_preedit {
                    self.fire(
                        "Input.imeSetComposition",
                        json!({"text": "", "selectionStart": 0, "selectionEnd": 0}),
                    )?;
                }
                self.fire("Input.insertText", json!({"text": text}))?;
            }
            LiveCommand::ImeComposition(text) => {
                let len = text.encode_utf16().count();
                self.shared.update(|snapshot| {
                    snapshot.preedit.clone_from(&text);
                });
                self.fire(
                    "Input.imeSetComposition",
                    json!({
                        "text": text,
                        "selectionStart": len,
                        "selectionEnd": len,
                    }),
                )?;
            }
            LiveCommand::Find {
                query,
                direction,
                case_sensitive,
            } => self.find_in_page(query, direction, case_sensitive)?,
            LiveCommand::Probe { x, y } => {
                let (x, y) = self.page_point(x, y);
                let expression = format!("({PROBE_JS})({x}, {y})");
                self.send_pending(
                    "Runtime.evaluate",
                    json!({"expression": expression, "returnByValue": true}),
                    PendingCall::Probe,
                )?;
            }
            LiveCommand::ClearFind => {
                let expression = format!("({CLEAR_FIND_JS})()");
                self.fire(
                    "Runtime.evaluate",
                    json!({"expression": expression, "returnByValue": true}),
                )?;
            }
            LiveCommand::Emulate(requested) => self.emulate(requested.as_deref())?,
            LiveCommand::ClearData(kind) => self.clear_data(kind)?,
            LiveCommand::ImportCookies(cookies) => {
                if !cookies.is_empty() {
                    self.fire(
                        "Network.setCookies",
                        crate::browser::cookies::set_cookies_params(&cookies),
                    )?;
                }
            }
            LiveCommand::SeedCookies(cookies) => {
                let due = self
                    .profile
                    .as_deref()
                    .is_none_or(|profile| crate::browser::cookies::claim_seed(profile, &cookies));
                if due && !cookies.is_empty() {
                    self.fire(
                        "Network.setCookies",
                        crate::browser::cookies::set_cookies_params(&cookies),
                    )?;
                }
            }
            LiveCommand::RefreshTabs => self.refresh_tabs(),
            LiveCommand::OpenTab {
                url,
                background,
                new_window,
            } => self.open_tab(&url, background, new_window),
            LiveCommand::CloseTab(id) => self.close_tab(&id),
            LiveCommand::SetUserAgent(mode) => {
                self.ua_mode = mode;
                self.apply_user_agent()?;
            }
            LiveCommand::SetZoom(percent) => {
                let zoom = zoom_factor(percent);
                if (zoom - self.zoom).abs() > f64::EPSILON {
                    self.zoom = zoom;
                    if self.device.is_none() {
                        self.apply_viewport()?;
                    }
                }
            }
            LiveCommand::ClearLogs => {
                self.log.clear();
                self.shared.update(|snapshot| {
                    snapshot.console.clear();
                    snapshot.network.clear();
                });
            }
            LiveCommand::DismissDownloads => {
                self.shared.update(|snapshot| {
                    snapshot.downloads.clear();
                    if snapshot
                        .notice
                        .as_deref()
                        .is_some_and(|notice| notice.starts_with("Download"))
                    {
                        snapshot.notice = None;
                    }
                });
            }
            LiveCommand::PromptReply(reply) => self.answer_prompt(&reply)?,
            LiveCommand::Shutdown => {}
        }
        Ok(())
    }

    /// A press or release on the page.
    fn mouse_button(
        &mut self,
        (x, y): (f64, f64),
        button: LiveButton,
        down: bool,
        click_count: u32,
        modifiers: u32,
    ) -> Result<(), IntegrationsError> {
        if down {
            self.buttons_held |= button.mask();
            self.press_clicks = click_count.max(1);
        } else {
            self.buttons_held &= !button.mask();
        }
        let (x, y) = self.page_point(x, y);
        self.fire(
            "Input.dispatchMouseEvent",
            json!({
                "type": if down { "mousePressed" } else { "mouseReleased" },
                "x": x,
                "y": y,
                "button": button.cdp(),
                "buttons": self.buttons_held,
                "clickCount": self.press_clicks,
                "modifiers": css_modifiers(modifiers),
            }),
        )?;
        Ok(())
    }

    /// Key down and up, with the editing command the page needs.
    fn key_press(&mut self, key: LiveKey) -> Result<(), IntegrationsError> {
        let base = json!({
            "key": key.key,
            "code": key.code,
            "windowsVirtualKeyCode": key.key_code,
            "nativeVirtualKeyCode": key.key_code,
            "modifiers": css_modifiers(key.modifiers),
        });
        let mut down = base.clone();
        down["type"] = json!("keyDown");
        // The page only runs Cmd/Ctrl+A/C/X/V/Z as editing when the event names the command.
        if let Some(command) = editing_command(&key) {
            down["commands"] = json!([command]);
        }
        if let Some(text) = &key.text {
            down["text"] = json!(text);
            down["unmodifiedText"] = json!(text);
        }
        self.fire("Input.dispatchKeyEvent", down)?;
        let mut up = base;
        up["type"] = json!("keyUp");
        self.fire("Input.dispatchKeyEvent", up)?;
        Ok(())
    }

    /// Search the page text.
    fn find_in_page(
        &mut self,
        query: String,
        direction: FindDirection,
        case_sensitive: bool,
    ) -> Result<(), IntegrationsError> {
        if query.is_empty() {
            self.shared.update(|snapshot| {
                snapshot.find = Some(FindResult {
                    matches: 0,
                    index: None,
                });
            });
            return Ok(());
        }
        let options = json!({
            "query": query,
            "direction": direction.as_str(),
            "caseSensitive": case_sensitive,
        });
        let expression = format!("({FIND_JS})({options})");
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
            PendingCall::Find,
        )?;
        Ok(())
    }

    /// Mirror the queue head into the snapshot.
    pub(super) fn publish_prompt(&mut self) {
        let head = self.prompts.head().map(|queued| queued.prompt.clone());
        self.shared.update(|snapshot| snapshot.prompt = head);
    }

    pub(super) fn enqueue_prompt(&mut self, queued: QueuedPrompt) -> Result<(), IntegrationsError> {
        if let Some(dropped) = self.prompts.push(queued) {
            // Refuse the overflow so its page does not stay parked.
            self.send_prompt_reply(&dropped, &PromptReply::default())?;
        }
        self.publish_prompt();
        Ok(())
    }

    pub(super) fn send_prompt_reply(
        &mut self,
        queued: &QueuedPrompt,
        reply: &PromptReply,
    ) -> Result<(), IntegrationsError> {
        let home = lumen_common::proc::home_dir().map(|home| home.to_string_lossy().into_owned());
        if let Some((method, params)) = prompts::reply_call(queued, reply, home.as_deref()) {
            self.fire(method, params)?;
        }
        Ok(())
    }

    pub(super) fn answer_prompt(&mut self, reply: &PromptReply) -> Result<(), IntegrationsError> {
        if let Some(queued) = self.prompts.pop_answered(reply) {
            self.send_prompt_reply(&queued, reply)?;
        }
        self.publish_prompt();
        Ok(())
    }

    pub(super) fn emulate(&mut self, requested: Option<&str>) -> Result<(), IntegrationsError> {
        match requested {
            None | Some("" | "off" | "none") => {
                self.fire("Emulation.clearDeviceMetricsOverride", json!({}))?;
                self.fire(
                    "Emulation.setTouchEmulationEnabled",
                    json!({"enabled": false}),
                )?;
                if let Some(ua) = self.original_ua.clone() {
                    self.fire("Emulation.setUserAgentOverride", json!({"userAgent": ua}))?;
                }
                self.ua_overridden = false;
                self.device = None;
                self.apply_user_agent()?;
                self.shared.update(|snapshot| {
                    snapshot.device = None;
                });
                self.apply_viewport()?;
            }
            Some(id) => {
                let Some(preset) = find_device_preset(id) else {
                    return Ok(());
                };
                if self.original_ua.is_none() {
                    self.send_pending(
                        "Runtime.evaluate",
                        json!({"expression": "navigator.userAgent", "returnByValue": true}),
                        PendingCall::UserAgent,
                    )?;
                }
                self.fire(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": preset.width,
                        "height": preset.height,
                        "deviceScaleFactor": preset.device_scale_factor,
                        "mobile": preset.mobile,
                        "screenWidth": preset.width,
                        "screenHeight": preset.height,
                    }),
                )?;
                self.fire(
                    "Emulation.setTouchEmulationEnabled",
                    json!({"enabled": preset.mobile}),
                )?;
                self.fire(
                    "Emulation.setUserAgentOverride",
                    json!({"userAgent": preset.user_agent, "acceptLanguage": "en-US,en;q=0.9"}),
                )?;
                self.ua_overridden = true;
                self.device = Some(preset.id);
                self.shared.update(|snapshot| {
                    snapshot.device = Some(preset.id.to_owned());
                });
                self.start_screencast(preset.width as f32, preset.height as f32)?;
            }
        }
        Ok(())
    }

    pub(super) fn clear_data(
        &mut self,
        kind: crate::browser::cdp::ClearKind,
    ) -> Result<(), IntegrationsError> {
        use crate::browser::cdp::ClearKind;
        if matches!(kind, ClearKind::Cookies | ClearKind::All) {
            self.fire("Network.clearBrowserCookies", json!({}))?;
        }
        if matches!(kind, ClearKind::Cache | ClearKind::All) {
            self.fire("Network.clearBrowserCache", json!({}))?;
        }
        if matches!(kind, ClearKind::Storage | ClearKind::All) {
            self.fire(
                "Runtime.evaluate",
                json!({
                    "expression": "(() => { try { localStorage.clear(); sessionStorage.clear(); } catch (e) {} return true; })()",
                    "returnByValue": true,
                }),
            )?;
            let url = self.shared.snapshot().url;
            if let Some(origin) = origin_of(&url) {
                self.fire(
                    "Storage.clearDataForOrigin",
                    json!({"origin": origin, "storageTypes": "all"}),
                )?;
            }
        }
        Ok(())
    }

    /// Send the identity of [`Self::ua_mode`] to the page. A device preset owns the user agent
    /// while it is on; the identity returns when the preset is cleared.
    pub(super) fn apply_user_agent(&mut self) -> Result<(), IntegrationsError> {
        if self.device.is_some() {
            return Ok(());
        }
        let Some(original) = self.original_ua.clone() else {
            // The page's own user agent is still being read; its answer applies the mode.
            return Ok(());
        };
        match self.ua_mode.override_for(&original) {
            Some(over) => {
                self.fire("Emulation.setUserAgentOverride", over.params())?;
                self.ua_overridden = true;
            }
            None if self.ua_overridden => {
                self.fire(
                    "Emulation.setUserAgentOverride",
                    json!({"userAgent": original}),
                )?;
                self.ua_overridden = false;
            }
            None => {}
        }
        Ok(())
    }

    /// Page point in CSS pixels for a pane point: undo the zoom.
    pub(super) fn page_point(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.zoom, y / self.zoom)
    }

    pub(super) fn zoom_percent(&self) -> u16 {
        (self.zoom * 100.0).round().clamp(50.0, 300.0) as u16
    }

    pub(super) fn open_tab(&mut self, url: &str, background: bool, new_window: bool) {
        if self.direct || self.port == 0 {
            self.shared.update(|snapshot| {
                snapshot.notice = Some("Tabs need the browser Lumen launched".to_owned());
            });
            return;
        }
        match target::create_tab(self.port, url, background, new_window) {
            Ok(id) => {
                self.tab_seq += 1;
                let seq = self.tab_seq;
                self.refresh_tabs();
                self.shared.update(|snapshot| {
                    snapshot.opened_tab = Some(TabOpened {
                        seq,
                        id,
                        background,
                    });
                });
            }
            Err(err) => self.shared.update(|snapshot| {
                snapshot.notice = Some(format!("Could not open a tab: {err}"));
            }),
        }
    }

    pub(super) fn close_tab(&mut self, id: &str) {
        if self.direct || self.port == 0 {
            return;
        }
        match target::close_tab(self.port, id) {
            Ok(_) => self.refresh_tabs(),
            Err(err) => self.shared.update(|snapshot| {
                snapshot.notice = Some(format!("Could not close the tab: {err}"));
            }),
        }
    }

    pub(super) fn refresh_tabs(&mut self) {
        if self.direct || self.port == 0 {
            return;
        }
        let Ok(tabs) = list_pages(self.port) else {
            return;
        };
        self.shared.update(|snapshot| {
            let keep = snapshot
                .active_tab
                .as_deref()
                .filter(|id| tabs.iter().any(|tab| tab.id == *id))
                .map(str::to_owned);
            snapshot.active_tab = keep.or_else(|| {
                tabs.iter()
                    .find(|tab| !tab.url.starts_with("devtools://"))
                    .or_else(|| tabs.first())
                    .map(|tab| tab.id.clone())
            });
            snapshot.tabs = tabs;
        });
    }
}
