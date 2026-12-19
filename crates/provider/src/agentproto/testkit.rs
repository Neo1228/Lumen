//! In-process fake agents for hermetic protocol tests.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::agentproto::Wire;
use crate::types::{
    ApprovalDecision, ApprovalHook, ApprovalRequest, ChatEvent, ChatMessage, ChatRequest, Effort,
    HarnessMode, Role,
};

pub(crate) struct PipeWriter(Sender<Vec<u8>>);

impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) struct PipeReader {
    rx: Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    pos: usize,
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.chunk.len() {
            match self.rx.recv() {
                Ok(chunk) => {
                    self.chunk = chunk;
                    self.pos = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let take = (self.chunk.len() - self.pos).min(out.len());
        out[..take].copy_from_slice(&self.chunk[self.pos..self.pos + take]);
        self.pos += take;
        Ok(take)
    }
}

pub(crate) fn pipe() -> (PipeWriter, PipeReader) {
    let (tx, rx) = mpsc::channel();
    (
        PipeWriter(tx),
        PipeReader {
            rx,
            chunk: Vec::new(),
            pos: 0,
        },
    )
}

/// The agent side of a connection.
pub(crate) struct FakeAgent {
    reader: BufReader<PipeReader>,
    writer: PipeWriter,
}

impl FakeAgent {
    /// Next JSON message from the client; `None` once the client hung up.
    pub(crate) fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        loop {
            line.clear();
            if self.reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if let Ok(value) = serde_json::from_str::<Value>(line.trim()) {
                return Some(value);
            }
        }
    }

    pub(crate) fn send(&mut self, value: Value) {
        let mut line = value.to_string();
        line.push('\n');
        let _ = self.writer.write_all(line.as_bytes());
    }

    /// Write raw text (noise lines, partial JSON).
    pub(crate) fn raw(&mut self, text: &str) {
        let _ = self.writer.write_all(text.as_bytes());
    }

    /// Read until a message whose `type` is `kind` arrives (Claude stream-json framing).
    pub(crate) fn expect_method_type(&mut self, kind: &str) -> Value {
        loop {
            let Some(message) = self.read() else {
                panic!("client hung up while waiting for a {kind} message");
            };
            if message.get("type").and_then(Value::as_str) == Some(kind) {
                return message;
            }
        }
    }

    /// Read until a message with `method` arrives, returning it (other traffic is dropped).
    pub(crate) fn expect_method(&mut self, method: &str) -> Value {
        loop {
            let Some(message) = self.read() else {
                panic!("client hung up while waiting for {method}");
            };
            if message.get("method").and_then(Value::as_str) == Some(method) {
                return message;
            }
        }
    }
}

/// A client [`Wire`] plus a handle that runs `script` on a thread as the fake agent.
pub(crate) fn connect(script: impl FnOnce(FakeAgent) + Send + 'static) -> Wire {
    let (client_out, agent_in) = pipe();
    let (agent_out, client_in) = pipe();
    std::thread::spawn(move || {
        script(FakeAgent {
            reader: BufReader::new(agent_in),
            writer: agent_out,
        });
    });
    Wire::from_streams(client_in, client_out)
}

pub(crate) fn request(mode: HarnessMode, approval: Option<ApprovalHook>) -> ChatRequest {
    ChatRequest {
        provider: "acp-test".to_string(),
        model: "default".to_string(),
        effort: Effort::Medium,
        mode,
        cwd: PathBuf::from(std::env::temp_dir()),
        system: String::new(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "hello agent".to_string(),
            images: Vec::new(),
        }],
        cancel: Arc::new(AtomicBool::new(false)),
        approval,
        agent_session: None,
        mcp_servers: Vec::new(),
    }
}

/// Hook that records every request and answers with `decide`.
pub(crate) fn recording_hook(
    decide: impl Fn(&ApprovalRequest) -> ApprovalDecision + Send + Sync + 'static,
) -> (ApprovalHook, Arc<Mutex<Vec<ApprovalRequest>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let hook: ApprovalHook = Arc::new(move |request| {
        let decision = decide(&request);
        if let Ok(mut list) = sink.lock() {
            list.push(request);
        }
        decision
    });
    (hook, seen)
}

pub(crate) fn collect(events: &mut Vec<ChatEvent>) -> impl FnMut(ChatEvent) + '_ {
    move |event| events.push(event)
}

pub(crate) fn deltas(events: &[ChatEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Delta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}
