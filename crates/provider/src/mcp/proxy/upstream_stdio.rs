use super::*;

/// The text of a tool result, as post-tool checks read it.
pub(super) fn result_text(result: &Value) -> String {
    let mut parts: Vec<String> = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    if parts.is_empty()
        && let Some(structured) = result.get("structuredContent")
    {
        parts.push(structured.to_string());
    }
    parts.join("\n")
}

/// Read the messages of `reader` into `events` until it ends: one per line, or a legacy
/// `Content-Length` frame.
pub(super) fn pump(
    mut reader: impl BufRead,
    events: &SyncSender<Event>,
    event: fn(Vec<u8>) -> Event,
) {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(MAX_LINE_BYTES as u64)
            .read_until(b'\n', &mut line);
        if !matches!(read, Ok(count) if count > 0) {
            return;
        }
        if line.len() >= MAX_LINE_BYTES && line.last() != Some(&b'\n') {
            eprintln!("lumen mcp proxy: a message is too large to pass on");
            return;
        }
        let message = line.trim_ascii();
        let framed = message
            .get(..15)
            .is_some_and(|head| head.eq_ignore_ascii_case(b"content-length:"));
        let message = if framed {
            match read_frame(&mut reader, &message[15..]) {
                Some(body) => body,
                None => return,
            }
        } else if message.is_empty() {
            continue;
        } else {
            message.to_vec()
        };
        if events.send(event(message)).is_err() {
            return;
        }
    }
}

pub(super) fn read_frame(reader: &mut impl BufRead, length: &[u8]) -> Option<Vec<u8>> {
    let length: usize = std::str::from_utf8(length).ok()?.trim().parse().ok()?;
    if length > MAX_LINE_BYTES {
        return None;
    }
    // Skip the other headers.
    let mut header = String::new();
    loop {
        header.clear();
        if (&mut *reader).take(8192).read_line(&mut header).ok()? == 0 {
            return None;
        }
        if header.trim().is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(body)
}

pub(super) enum Upstream {
    Stdio { child: Child, lines: Sender<String> },
    Http(Arc<Http>),
}

impl Upstream {
    pub(super) fn start(
        config: &McpServerConfig,
        root: &Path,
        events: SyncSender<Event>,
        secrets: &Arc<Mutex<Vec<String>>>,
    ) -> Result<Self, McpError> {
        if config.is_http() {
            return Ok(Self::Http(Arc::new(Http::new(config, events, secrets))));
        }
        let program = lumen_common::proc::resolve_program(&config.command);
        let mut command = lumen_common::proc::agent_command(lumen_common::host::program(program));
        command.args(&config.args).env_clear();
        for (key, value) in server_env(&config.env) {
            command.env(key, value);
        }
        lumen_common::host::isolate(&mut command);
        command
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            redact(
                &format!("failed to spawn '{}': {err}", config.command),
                &config.env.values().cloned().collect::<Vec<_>>(),
            )
        })?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            return Err(McpError::Message(
                "MCP child pipes were not created".to_owned(),
            ));
        };
        let (lines, queued) = mpsc::channel::<String>();
        let masked: Vec<String> = config.env.values().cloned().collect();
        let started = thread::Builder::new()
            .name("lumen-mcp-proxy-out".to_owned())
            .spawn(move || {
                pump(BufReader::new(stdout), &events, Event::Server);
                let _ = events.send(Event::ServerGone);
            })
            .and_then(|_| {
                // A thread of its own: a server that stops reading must not stall the proxy.
                thread::Builder::new()
                    .name("lumen-mcp-proxy-write".to_owned())
                    .spawn(move || {
                        for line in queued {
                            if stdin
                                .write_all(line.as_bytes())
                                .and_then(|()| stdin.flush())
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
            })
            .and_then(|_| {
                thread::Builder::new()
                    .name("lumen-mcp-proxy-err".to_owned())
                    .spawn(move || {
                        for line in BufReader::new(stderr).split(b'\n') {
                            let Ok(line) = line else { break };
                            eprintln!("{}", redact(&String::from_utf8_lossy(&line), &masked));
                        }
                    })
            });
        if let Err(err) = started {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            return Err(McpError::Message(format!(
                "failed to start the MCP proxy threads: {err}"
            )));
        }
        Ok(Self::Stdio { child, lines })
    }

    pub(super) fn send(&mut self, message: &Value) {
        match self {
            // A server that is gone is noticed by the reader.
            Self::Stdio { lines, .. } => {
                let _ = lines.send(format!("{message}\n"));
            }
            Self::Http(http) => Http::send(http, message),
        }
    }

    pub(super) fn shutdown(&mut self) {
        match self {
            Self::Stdio { child, .. } => {
                lumen_common::proc::kill_tree(child);
                let _ = child.wait();
            }
            Self::Http(http) => http.close(),
        }
    }
}
