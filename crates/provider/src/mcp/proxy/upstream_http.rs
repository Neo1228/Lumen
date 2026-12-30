use super::*;

#[derive(Default)]
pub(super) struct HttpSession {
    pub(super) id: Option<String>,
    pub(super) version: Option<String>,
}

/// The Streamable HTTP side. Each message is one POST; a request's answer is read on its own
/// thread, so a server may ask something back while a call is still running.
pub(super) struct Http {
    pub(super) config: McpServerConfig,
    pub(super) agent: ureq::Agent,
    pub(super) session: Mutex<HttpSession>,
    pub(super) events: SyncSender<Event>,
    pub(super) secrets: Arc<Mutex<Vec<String>>>,
    /// The arguments a 2026-07-28 server wants repeated as headers, by tool name.
    pub(super) param_headers: Mutex<HashMap<String, DeclaredHeaders>>,
}

/// The header names a tool declares, each with the path of the argument it repeats.
pub(super) type DeclaredHeaders = Vec<(String, Vec<String>)>;

impl Http {
    pub(super) fn new(
        config: &McpServerConfig,
        events: SyncSender<Event>,
        secrets: &Arc<Mutex<Vec<String>>>,
    ) -> Self {
        Self {
            config: config.clone(),
            agent: crate::http::new_agent(|agent| {
                agent.timeout_connect(Some(crate::http::CONNECT_TIMEOUT))
            }),
            session: Mutex::default(),
            events,
            secrets: Arc::clone(secrets),
            param_headers: Mutex::default(),
        }
    }

    pub(super) fn url(&self) -> &str {
        self.config.url.as_deref().unwrap_or_default()
    }

    /// `version` is the one a request names itself, else the handshake's is sent.
    pub(super) fn headers(&self, version: Option<&str>) -> Vec<(String, String)> {
        let mut headers: Vec<(String, String)> = self
            .config
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        // Read for every request, so a refreshed sign-in is used at once.
        if let Some(token) = bearer_for(&self.config) {
            headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
            let mut secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
            if !secrets.contains(&token) {
                secrets.push(token);
            }
        }
        let session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = &session.id {
            headers.push((SESSION_HEADER.to_owned(), id.clone()));
        }
        if let Some(version) = version.or(session.version.as_deref()) {
            headers.push(("MCP-Protocol-Version".to_owned(), version.to_owned()));
        }
        headers
    }

    /// The headers a 2026-07-28 server routes by, mirrored from the body.
    pub(super) fn routing_headers(&self, message: &Value, method: &str) -> Vec<(String, String)> {
        let mut headers = vec![("Mcp-Method".to_owned(), method.to_owned())];
        let field = match method {
            "tools/call" | "prompts/get" => "name",
            "resources/read" => "uri",
            "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
            _ => return headers,
        };
        let Some(name) = message
            .get("params")
            .and_then(|params| params.get(field))
            .and_then(Value::as_str)
        else {
            return headers;
        };
        headers.push(("Mcp-Name".to_owned(), modern::header_value(name)));
        let annotated = self
            .param_headers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if method == "tools/call"
            && let Some(annotated) = annotated.get(name)
            && let Some(arguments) = message.pointer("/params/arguments")
        {
            for (header, path) in annotated {
                if let Some(text) = modern::parameter_text(arguments, path) {
                    headers.push((format!("Mcp-Param-{header}"), modern::header_value(&text)));
                }
            }
        }
        headers
    }

    /// Note the header declarations of a tool listing.
    pub(super) fn remember_headers(&self, listing: &Value) {
        let mut known = self
            .param_headers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for tool in listing
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(parse_tool)
        {
            if let Ok(headers) = modern::header_parameters(&tool.input_schema) {
                known.insert(tool.name, headers);
            }
        }
    }

    pub(super) fn send(http: &Arc<Self>, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        let request = method.is_some() && message.get("id").is_some();
        if request {
            let (worker, message) = (Arc::clone(http), message.clone());
            let spawned = thread::Builder::new()
                .name("lumen-mcp-proxy-http".to_owned())
                .spawn(move || worker.post(&message));
            if let Err(err) = spawned {
                eprintln!("lumen mcp proxy: cannot start a request thread: {err}");
            }
            return;
        }
        // Notifications and answers keep their order, and are accepted at once.
        http.post(message);
        if method == Some("notifications/initialized") {
            let listener = Arc::clone(http);
            let spawned = thread::Builder::new()
                .name("lumen-mcp-proxy-listen".to_owned())
                .spawn(move || listener.listen());
            if let Err(err) = spawned {
                eprintln!("lumen mcp proxy: cannot listen to the server: {err}");
            }
        }
    }

    pub(super) fn post(&self, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        let id = method.and(message.get("id"));
        let answered = self.exchange(message, method, id);
        let Some(id) = id else {
            if let Err(why) = answered {
                eprintln!("lumen mcp proxy: {why}");
            }
            return;
        };
        let why = match answered {
            Ok(true) => return,
            Ok(false) => "the server gave no answer".to_owned(),
            Err(why) => why,
        };
        self.emit(rpc_error_reply(id, -32000, &why).to_string());
    }

    pub(super) fn emit(&self, message: String) {
        let _ = self.events.send(Event::Server(message.into_bytes()));
    }

    /// Whether the answer to `id` was passed on.
    pub(super) fn exchange(
        &self,
        message: &Value,
        method: Option<&str>,
        id: Option<&Value>,
    ) -> Result<bool, String> {
        let failed = |err: String| {
            let secrets = self.secrets.lock().unwrap_or_else(PoisonError::into_inner);
            redact(&err, &secrets)
        };
        let mut builder = self
            .agent
            .post(self.url())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        let version = modern_version(message);
        for (name, value) in self.headers(version) {
            builder = builder.header(name, value);
        }
        if let Some(method) = method
            && version.is_some()
        {
            for (name, value) in self.routing_headers(message, method) {
                builder = builder.header(name, value);
            }
        }
        let limit = id.is_none().then_some(POST_TIMEOUT);
        let mut response = builder
            .config()
            .timeout_global(limit)
            .build()
            .send(message.to_string().as_bytes())
            .map_err(|err| failed(format!("MCP HTTP request failed: {err}")))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = crate::http::capped_error_text(response.body_mut().as_reader());
            return Err(failed(format!(
                "MCP HTTP {status}: {}",
                crate::wire::extract_api_error(&body)
            )));
        }
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
        };
        if let Some(session) = header(SESSION_HEADER)
            && !session.is_empty()
            && session.len() <= MAX_SESSION_ID_BYTES
        {
            self.session
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .id = Some(session.to_owned());
        }
        let stream = header("content-type")
            .is_some_and(|kind| kind.to_ascii_lowercase().contains("text/event-stream"));
        if stream {
            return self
                .stream(response.body_mut().as_reader(), message, id)
                .map_err(failed);
        }
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_LINE_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|err| failed(format!("MCP HTTP body read failed: {err}")))?;
        if body.len() > MAX_LINE_BYTES {
            return Err("MCP response is too large".to_owned());
        }
        if body.trim_ascii().is_empty() {
            return Ok(false);
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|err| format!("MCP response is not JSON: {err}"))?;
        Ok(self.pass(&value, message, id))
    }

    pub(super) fn stream(
        &self,
        body: impl Read,
        sent: &Value,
        id: Option<&Value>,
    ) -> Result<bool, String> {
        let mut events = SseReader::new(BufReader::new(body));
        let mut answered = false;
        while let Some(payload) = events.next_payload().map_err(|err| err.to_string())? {
            if let Ok(value) = serde_json::from_str::<Value>(payload) {
                answered |= self.pass(&value, sent, id);
            }
        }
        Ok(answered)
    }

    /// Hand one message on; true when it answers `id`.
    pub(super) fn pass(&self, value: &Value, sent: &Value, id: Option<&Value>) -> bool {
        let method = sent.get("method").and_then(Value::as_str);
        let answers = value.get("method").is_none() && id.is_some() && value.get("id") == id;
        if answers && method == Some("tools/list") && modern_version(sent).is_some() {
            self.remember_headers(value);
        }
        if answers
            && method == Some("initialize")
            && let Some(version) = value
                .pointer("/result/protocolVersion")
                .and_then(Value::as_str)
        {
            self.session
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .version = Some(version.to_owned());
        }
        self.emit(value.to_string());
        answers
    }

    /// The stream for what the server says on its own. A server without one says 405.
    pub(super) fn listen(&self) {
        let mut builder = self
            .agent
            .get(self.url())
            .header("Accept", "text/event-stream");
        for (name, value) in self.headers(None) {
            builder = builder.header(name, value);
        }
        if let Ok(mut response) = builder.call()
            && response.status().as_u16() == 200
        {
            let _ = self.stream(response.body_mut().as_reader(), &Value::Null, None);
        }
    }

    /// End the session; a server that keeps none has nothing to end.
    pub(super) fn close(&self) {
        if self
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .id
            .is_none()
        {
            return;
        }
        let mut builder = self.agent.delete(self.url());
        for (name, value) in self.headers(None) {
            builder = builder.header(name, value);
        }
        let _ = builder
            .config()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .call();
    }
}
