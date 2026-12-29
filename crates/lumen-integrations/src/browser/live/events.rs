//! Messages from the browser: responses to pending calls and page events.

use super::*;

impl Session {
    pub(super) fn handle_message(&mut self, data: &[u8]) -> Result<(), IntegrationsError> {
        let message: Incoming = match serde_json::from_slice(data) {
            Ok(message) => message,
            Err(err) => return Err(format!("invalid CDP JSON response: {err}").into()),
        };
        if let Some(id) = message.id {
            if let Some((call, _)) = self.pending.remove(&id) {
                self.handle_response(call, message.error, message.result.unwrap_or(Value::Null))?;
            }
            return Ok(());
        }
        if let Some(method) = message.method {
            self.handle_event(&method, message.params.unwrap_or(Value::Null))?;
        }
        Ok(())
    }

    pub(super) fn handle_response(
        &mut self,
        call: PendingCall,
        error: Option<ProtocolError>,
        result: Value,
    ) -> Result<(), IntegrationsError> {
        let error_text = error.and_then(|err| err.message);
        match call {
            PendingCall::Navigate => {
                if let Some(detail) = error_text {
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = 0.0;
                        snapshot.notice = Some(format!("Navigation failed: {detail}"));
                    });
                } else if let Some(detail) = result.get("errorText").and_then(Value::as_str)
                    && !detail.is_empty()
                {
                    self.document_error = Some(detail.to_owned());
                    let detail = detail.to_owned();
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = 0.0;
                        // A download or a cancelled load is not a failed page.
                        if detail != "net::ERR_ABORTED" && snapshot.load_failure.is_none() {
                            snapshot.load_failure = Some(LoadFailure {
                                url: snapshot.url.clone(),
                                kind: LoadFailureKind::from_error(&detail),
                                error: detail,
                            });
                        }
                    });
                }
            }
            PendingCall::StateQuery | PendingCall::BackHistory | PendingCall::ForwardHistory => {
                if error_text.is_some() {
                    return Ok(());
                }
                let Ok(history) = serde_json::from_value::<NavigationHistory>(result) else {
                    return Ok(());
                };
                let current = usize::try_from(history.current_index)
                    .ok()
                    .and_then(|index| history.entries.get(index))
                    .cloned();
                let can_back = history.current_index > 0
                    && !history.entries.is_empty()
                    && usize::try_from(history.current_index - 1)
                        .is_ok_and(|i| i < history.entries.len());
                let can_forward = usize::try_from(history.current_index)
                    .ok()
                    .is_some_and(|index| index + 1 < history.entries.len());
                match call {
                    PendingCall::BackHistory => {
                        let target: Option<&HistoryEntry> = history
                            .current_index
                            .checked_sub(1)
                            .and_then(|index| usize::try_from(index).ok())
                            .and_then(|index| history.entries.get(index));
                        match target {
                            Some(entry) => {
                                let id = entry.id;
                                self.fire("Page.navigateToHistoryEntry", json!({"entryId": id}))?;
                                self.shared.update(|snapshot| {
                                    snapshot.loading = true;
                                    snapshot.progress = PROGRESS_STARTED;
                                    snapshot.notice = Some("Went back".to_owned());
                                });
                            }
                            None => {
                                self.shared.update(|snapshot| {
                                    snapshot.notice =
                                        Some("Already at first history entry".to_owned());
                                });
                            }
                        }
                    }
                    PendingCall::ForwardHistory => {
                        let next_index = history.current_index.saturating_add(1);
                        let target = usize::try_from(next_index)
                            .ok()
                            .and_then(|index| history.entries.get(index));
                        match target {
                            Some(entry) => {
                                let id = entry.id;
                                self.fire("Page.navigateToHistoryEntry", json!({"entryId": id}))?;
                                self.shared.update(|snapshot| {
                                    snapshot.loading = true;
                                    snapshot.progress = PROGRESS_STARTED;
                                    snapshot.notice = Some("Went forward".to_owned());
                                });
                            }
                            None => {
                                self.shared.update(|snapshot| {
                                    snapshot.notice =
                                        Some("Already at latest history entry".to_owned());
                                });
                            }
                        }
                    }
                    _ => {}
                }
                self.shared.update(|snapshot| {
                    snapshot.can_back = can_back;
                    snapshot.can_forward = can_forward;
                    if let Some(entry) = current {
                        if !entry.url.is_empty()
                            && !(snapshot.load_failure.is_some()
                                && entry.url.starts_with("chrome-error://"))
                        {
                            snapshot.url = entry.url;
                        }
                        if !entry.title.trim().is_empty() && snapshot.title.trim().is_empty() {
                            snapshot.title = cap_title(&entry.title);
                        }
                    }
                });
            }
            PendingCall::Find => {
                if let Some(detail) = error_text {
                    self.shared.update(|snapshot| {
                        snapshot.notice = Some(format!("Find failed: {detail}"));
                    });
                    return Ok(());
                }
                let text = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str);
                if let Some(text) = text
                    && let Ok(found) = serde_json::from_str::<FindResult>(text)
                {
                    self.shared.update(|snapshot| {
                        snapshot.find = Some(found.clone());
                        snapshot.notice = Some(format!("Find: {} match(es)", found.matches));
                    });
                }
            }
            PendingCall::Probe => {
                #[derive(Deserialize)]
                struct Raw {
                    link: Option<String>,
                    image: Option<String>,
                    #[serde(default)]
                    selection: String,
                    #[serde(default)]
                    editable: bool,
                }
                let raw = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str)
                    .and_then(|text| serde_json::from_str::<Raw>(text).ok());
                self.probe_seq += 1;
                let seq = self.probe_seq;
                self.shared.update(|snapshot| {
                    snapshot.probe = Some(raw.map_or_else(
                        || PageProbe {
                            seq,
                            ..PageProbe::default()
                        },
                        |raw| PageProbe {
                            seq,
                            link: raw.link.filter(|link| !link.is_empty()),
                            image: raw.image.filter(|image| !image.is_empty()),
                            selection: raw.selection,
                            editable: raw.editable,
                        },
                    ));
                });
            }
            PendingCall::Title => {
                if let Some(value) = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str)
                {
                    let value = value.trim();
                    if !value.is_empty() {
                        let value = cap_title(value);
                        self.shared.update(|snapshot| snapshot.title = value);
                    }
                }
            }
            PendingCall::UserAgent => {
                if self.original_ua.is_none()
                    && let Some(value) = result
                        .get("result")
                        .and_then(|remote| remote.get("value"))
                        .and_then(Value::as_str)
                {
                    self.original_ua = Some(value.to_owned());
                    self.apply_user_agent()?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply_logs(&mut self) {
        let console: Vec<ConsoleEntry> = self.log.console().iter().cloned().collect();
        let network: Vec<NetworkEntry> = self.log.network().iter().cloned().collect();
        self.shared.update(|snapshot| {
            snapshot.console = console;
            snapshot.network = network;
        });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat match over CDP page events, grouped by concern"
    )]
    pub(super) fn handle_event(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<(), IntegrationsError> {
        let log_event = matches!(
            method,
            "Runtime.consoleAPICalled"
                | "Runtime.exceptionThrown"
                | "Log.entryAdded"
                | "Network.requestWillBeSent"
                | "Network.responseReceived"
                | "Network.loadingFailed"
        );
        if log_event {
            self.log.apply(method, &params);
            self.apply_logs();
        }
        match method {
            "Network.loadingFailed" => {
                if params.get("type").and_then(Value::as_str) == Some("Document")
                    && let Some(text) = params.get("errorText").and_then(Value::as_str)
                {
                    self.document_error = Some(text.to_owned());
                }
            }
            "Page.javascriptDialogOpening" => {
                self.enqueue_prompt(prompts::dialog_from_event(&params))?;
            }
            "Page.javascriptDialogClosed" => {
                self.prompts.close_dialog();
                self.publish_prompt();
            }
            "Page.fileChooserOpened" => {
                if let Some(queued) = prompts::file_chooser_from_event(&params) {
                    self.enqueue_prompt(queued)?;
                }
            }
            "Fetch.requestPaused" => {
                if let Some(request_id) = params.get("requestId").and_then(Value::as_str) {
                    self.fire("Fetch.continueRequest", json!({"requestId": request_id}))?;
                }
            }
            "Fetch.authRequired" => {
                let request_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let retry = self.prompts.auth_is_retry(&request_id);
                if let Some(queued) = prompts::auth_from_event(&params, retry) {
                    self.enqueue_prompt(queued)?;
                } else if !request_id.is_empty() {
                    self.fire(
                        "Fetch.continueWithAuth",
                        json!({
                            "requestId": request_id,
                            "authChallengeResponse": {"response": "CancelAuth"},
                        }),
                    )?;
                }
            }
            "Page.screencastFrame" => {
                let session_id = params.get("sessionId").and_then(Value::as_i64);
                if session_id.is_some() {
                    self.frames.pending = session_id;
                    self.ack_frame(Instant::now())?;
                }
                let Some(data) = params.get("data").and_then(Value::as_str) else {
                    self.shared.note_dropped_frame();
                    return Ok(());
                };
                let max_b64 = MAX_LIVE_FRAME_BYTES / 3 * 4 + 16;
                if data.len() > max_b64 {
                    self.shared.note_dropped_frame();
                    return Ok(());
                }
                match base64_decode(data) {
                    Ok(bytes)
                        if bytes.len() <= MAX_LIVE_FRAME_BYTES && bytes.starts_with(&PNG_MAGIC) =>
                    {
                        self.shared.set_frame(bytes);
                    }
                    _ => self.shared.note_dropped_frame(),
                }
            }
            "Page.frameStartedLoading" => {
                let frame_id = params.get("frameId").and_then(Value::as_str);
                if self.main_frame.is_none() || frame_id == self.main_frame.as_deref() {
                    self.shared.update(|snapshot| {
                        snapshot.loading = true;
                        snapshot.progress = snapshot.progress.max(PROGRESS_STARTED);
                    });
                }
            }
            "Page.frameNavigated" => {
                if let Some(frame) = params.get("frame")
                    && frame.get("parentId").is_none()
                {
                    let unreachable = frame
                        .get("unreachableUrl")
                        .and_then(Value::as_str)
                        .filter(|url| !url.is_empty())
                        .map(str::to_owned);
                    let failure = unreachable.as_ref().map(|url| {
                        let error = self
                            .document_error
                            .take()
                            .unwrap_or_else(|| "net::ERR_FAILED".to_owned());
                        LoadFailure {
                            url: url.clone(),
                            kind: LoadFailureKind::from_error(&error),
                            error,
                        }
                    });
                    let url = unreachable
                        .or_else(|| frame.get("url").and_then(Value::as_str).map(str::to_owned));
                    self.main_frame = frame.get("id").and_then(Value::as_str).map(str::to_owned);
                    self.shared.update(|snapshot| {
                        if let Some(url) = url
                            && !url.is_empty()
                        {
                            snapshot.url = url;
                        }
                        snapshot.load_failure = failure;
                        snapshot.loading = true;
                        snapshot.progress = snapshot.progress.max(PROGRESS_NAVIGATED);
                        snapshot.downloads.clear();
                    });
                }
            }
            "Page.navigatedWithinDocument" => {
                if let Some(url) = params.get("url").and_then(Value::as_str) {
                    let url = url.to_owned();
                    self.shared.update(|snapshot| snapshot.url = url);
                }
            }
            "Page.domContentEventFired" => {
                self.shared.update(|snapshot| {
                    snapshot.progress = snapshot.progress.max(PROGRESS_DOM_CONTENT);
                });
            }
            "Page.loadEventFired" | "Page.frameStoppedLoading" => {
                let main_stopped = match method {
                    "Page.loadEventFired" => true,
                    _ => {
                        let frame_id = params.get("frameId").and_then(Value::as_str);
                        self.main_frame.is_none() || frame_id == self.main_frame.as_deref()
                    }
                };
                if main_stopped {
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = PROGRESS_COMPLETE;
                    });
                    self.query_state()?;
                }
            }
            "Runtime.bindingCalled" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let payload = params
                    .get("payload")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name == CURSOR_BINDING {
                    let cursor = PageCursor::from_css(payload);
                    self.shared.update(|snapshot| {
                        if snapshot.cursor != cursor {
                            snapshot.cursor = cursor;
                        }
                    });
                } else if name == TITLE_BINDING {
                    let title = cap_title(payload);
                    self.shared.update(|snapshot| {
                        if snapshot.title != title {
                            snapshot.title = title;
                        }
                    });
                }
            }
            "Page.windowOpen" => {
                self.shared.update(|snapshot| {
                    snapshot.popup = Some(popup_from_event(&params, snapshot.popup.as_ref()));
                });
            }
            "Page.downloadWillBegin" | "Browser.downloadWillBegin" => {
                let guid = params
                    .get("guid")
                    .and_then(Value::as_str)
                    .unwrap_or("download")
                    .to_owned();
                let filename = params
                    .get("suggestedFilename")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("download")
                    .to_owned();
                let notice = DownloadNotice {
                    guid,
                    filename: filename.clone(),
                    state: DownloadState::InProgress,
                    received_bytes: 0,
                    total_bytes: params.get("totalBytes").and_then(Value::as_u64),
                    path: None,
                };
                self.shared.update(|snapshot| {
                    snapshot.downloads.retain(|entry| entry.guid != notice.guid);
                    snapshot.downloads.push(notice);
                    let overflow = snapshot
                        .downloads
                        .len()
                        .saturating_sub(MAX_DOWNLOAD_NOTICES);
                    if overflow > 0 {
                        snapshot.downloads.drain(..overflow);
                    }
                    snapshot.notice = Some(format!("Download started: {filename}"));
                });
            }
            "Page.downloadProgress" | "Browser.downloadProgress" => {
                let guid = params
                    .get("guid")
                    .and_then(Value::as_str)
                    .unwrap_or("download");
                let state = DownloadState::from_cdp(
                    params
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                let received = params.get("receivedBytes").and_then(Value::as_u64);
                let total = params
                    .get("totalBytes")
                    .and_then(Value::as_u64)
                    .filter(|total| *total > 0);
                let saved = params
                    .get("filePath")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from);
                self.shared.update(|snapshot| {
                    let label = if let Some(entry) =
                        snapshot.downloads.iter_mut().find(|e| e.guid == guid)
                    {
                        entry.state = state;
                        if let Some(received) = received {
                            entry.received_bytes = received;
                        }
                        if total.is_some() {
                            entry.total_bytes = total;
                        }
                        if saved.is_some() {
                            entry.path.clone_from(&saved);
                        }
                        entry.label()
                    } else {
                        let entry = DownloadNotice {
                            guid: guid.to_owned(),
                            filename: "download".to_owned(),
                            state,
                            received_bytes: received.unwrap_or(0),
                            total_bytes: total,
                            path: saved,
                        };
                        let label = entry.label();
                        snapshot.downloads.push(entry);
                        label
                    };
                    snapshot.notice = Some(label);
                });
            }
            _ => {}
        }
        Ok(())
    }
}
