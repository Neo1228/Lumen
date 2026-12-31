//! The pipe protocol to the remote helper.

use super::*;

/// `program args` with every stream piped. Spawned and waited for on worker threads only.
pub(crate) fn piped_command(
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<Command, String> {
    crate::admin::check_ssh(program, args)?;
    let mut command = lumen_common::proc::command(lumen_common::host::program(program));
    command
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(command)
}

/// Lines read from a remote pipe and not yet taken. A full queue holds the reader, and with it
/// the remote's output: a turn streaming faster than the UI draws cannot fill memory.
const LINE_QUEUE: usize = 256;

/// Read `pipe` line by line on a thread of its own.
pub(crate) fn line_reader(pipe: impl Read + Send + 'static) -> Result<Receiver<String>, String> {
    let (sender, lines) = mpsc::sync_channel(LINE_QUEUE);
    std::thread::Builder::new()
        .name("lumen-remote-stdout".to_owned())
        .spawn(lumen_i18n::inherit(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
                lumen_core::jobs::notify_completion();
            }
            // The pipe closed: the UI learns of it now.
            drop(sender);
            lumen_core::jobs::notify_completion();
        }))
        .map_err(|err| format!("could not start reader: {err}"))?;
    Ok(lines)
}

/// One stdio session with a remote `lumen remote --stdio` process.
pub struct RemoteLink {
    pub(crate) child: Option<Child>,
    pub(crate) stdin: Box<dyn Write + Send>,
    pub(crate) lines: Receiver<String>,
    pub(crate) stderr: Arc<Mutex<String>>,
    pub(crate) next_id: u64,
}

impl std::fmt::Debug for RemoteLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteLink")
            .field("next_id", &self.next_id)
            .finish_non_exhaustive()
    }
}

impl Drop for RemoteLink {
    /// Kill now, reap on a helper thread: closing a session never waits on a wedged `ssh`.
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        lumen_common::proc::end_with_descendants(&mut child);
        let _ = std::thread::Builder::new()
            .name("lumen-remote-reap".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                let _ = child.wait();
            }));
    }
}

/// A running port forward: the ssh process and the local address it serves always go together.
#[derive(Debug)]
pub(crate) struct Forward {
    pub(crate) child: Child,
    pub(crate) url: String,
}

impl RemoteLink {
    /// Speak the protocol over a pair of streams.
    pub fn from_pipes(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
    ) -> Result<Self, String> {
        Ok(Self {
            child: None,
            stdin: Box::new(writer),
            lines: line_reader(reader)?,
            stderr: Arc::default(),
            next_id: 0,
        })
    }

    /// Spawn `program` with `args` and start the stdout/stderr reader threads.
    pub(crate) fn spawn(
        program: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> Result<Self, String> {
        let mut child = piped_command(program, args, env)?
            .spawn()
            .map_err(|err| format!("could not run {program}: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("{program}: no stdin pipe"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("{program}: no stdout pipe"))?;
        let lines = line_reader(stdout)?;
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(pipe) = child.stderr.take() {
            let buffer = Arc::clone(&stderr);
            let _ = std::thread::Builder::new()
                .name("lumen-remote-stderr".to_owned())
                .spawn(lumen_i18n::inherit(move || {
                    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                        let Ok(mut guard) = buffer.lock() else {
                            return;
                        };
                        if guard.len() > 4096 {
                            guard.clear();
                        }
                        guard.push_str(&line);
                        guard.push('\n');
                    }
                }));
        }
        Ok(Self {
            child: Some(child),
            stdin: Box::new(stdin),
            lines,
            stderr,
            next_id: 0,
        })
    }

    /// ssh's stderr, waiting briefly for the reader thread after the process closed.
    pub(crate) fn settled_stderr(&self) -> String {
        let mut stderr = String::new();
        for _ in 0..20 {
            stderr = self.stderr_text();
            if !stderr.trim().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        stderr
    }

    /// Write one request without waiting; its id.
    pub(crate) fn send(&mut self, op: &str, params: Value) -> Result<u64, RequestError> {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let mut body = json!({"id": id, "op": op});
        if let (Some(object), Value::Object(fields)) = (body.as_object_mut(), params) {
            for (key, value) in fields {
                object.insert(key, value);
            }
        }
        let line = serde_json::to_string(&body)
            .map_err(|err| RequestError::failed(format!("json: {err}")))?;
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|err| RequestError {
                message: lumen_i18n::tr_with("korean.msg.the_ssh_session_closed", &[("err", &err)]),
                session_closed: true,
            })?;
        Ok(id)
    }

    /// `Self::request` with the usual timeout and only the wording of a failure.
    pub fn call(&mut self, op: &str, params: Value) -> Result<Value, String> {
        self.request(op, params, REMOTE_TIMEOUT)
            .map_err(|err| err.message)
    }

    /// Everything the process wrote to stderr so far.
    pub(crate) fn stderr_text(&self) -> String {
        self.stderr
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// True while the process is still running.
    pub(crate) fn is_alive(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// Send one request and wait for the reply with the same `id`.
    pub(crate) fn request(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RequestError> {
        let id = self.send(op, params)?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RequestError::failed(lumen_i18n::tr_with(
                    "korean.msg.timed_out_waiting_for_the_remote_host",
                    &[("op", &op)],
                )));
            }
            match self
                .lines
                .recv_timeout(remaining.min(Duration::from_millis(200)))
            {
                Ok(line) => {
                    let Ok(reply) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if reply.get("id").and_then(Value::as_u64) != Some(id) {
                        continue;
                    }
                    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
                        return Ok(reply);
                    }
                    let error = reply.get("error").and_then(Value::as_str).map_or_else(
                        || lumen_i18n::tr_source("the remote host refused the request"),
                        str::to_owned,
                    );
                    return Err(RequestError::failed(error));
                }
                Err(RecvTimeoutError::Timeout) => {
                    // The greeting (the first request) waits on a Tailscale sign-in the user
                    // cannot see from here: stop and show the link instead.
                    if id == 1 && tailscale_check_url(&self.stderr_text()).is_some() {
                        return Err(RequestError::failed(lumen_i18n::tr_with(
                            "korean.msg.timed_out_waiting_for_the_remote_host",
                            &[("op", &op)],
                        )));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(RequestError {
                        message: lumen_i18n::tr("korean.msg.the_ssh_session_closed_2"),
                        session_closed: true,
                    });
                }
            }
        }
    }
}

impl Forward {
    pub(crate) fn stop(self) {
        drop(self);
    }
}

impl Drop for Forward {
    /// Quitting stops the forwards: the local port must not stay served after Lumen.
    fn drop(&mut self) {
        // With what it started: a wrapper script's `ssh`, a proxy command.
        lumen_common::proc::end_with_descendants(&mut self.child);
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    /// A pipe that shows whether its reader thread still holds it.
    struct Held {
        text: std::io::Cursor<String>,
        _held: Arc<()>,
    }

    impl Read for Held {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.text.read(buf)
        }
    }

    fn flood(lines: usize) -> (Held, Arc<()>) {
        let text = (0..lines).map(|n| format!("{n}\n")).collect();
        let held = Arc::new(());
        let pipe = Held {
            text: std::io::Cursor::new(text),
            _held: Arc::clone(&held),
        };
        (pipe, held)
    }

    #[test]
    fn a_remote_that_outpaces_the_reader_is_held_back_and_loses_no_line() {
        let count = LINE_QUEUE * 8;
        let (pipe, held) = flood(count);
        let lines = line_reader(pipe).expect("reader");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            Arc::strong_count(&held),
            2,
            "the full queue holds the reader"
        );
        let got: Vec<String> = lines.iter().collect();
        assert_eq!(got.len(), count);
        assert!(
            got.iter()
                .enumerate()
                .all(|(n, line)| *line == n.to_string())
        );
    }

    #[test]
    fn dropping_the_lines_ends_a_held_reader() {
        let (pipe, held) = flood(LINE_QUEUE * 8);
        drop(line_reader(pipe).expect("reader"));
        lumen_common::testutil::wait_for("the reader to end", || Arc::strong_count(&held) == 1);
    }
}
