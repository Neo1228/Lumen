//! The client half: used by the `lumen` CLI and the MCP server to talk to a running app.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::endpoint::{self, Endpoint, Stream};
use super::protocol::{MAX_LINE, Request, Response, RpcError};
use super::token::TokenStore;
use crate::error::{PlatformError, Result};

/// How long a call waits for its answer: longer than the server gives the app to produce one, so
/// a client never reports failure for a call that may still run.
const CALL_TIMEOUT: Duration = super::server::REPLY_TIMEOUT.saturating_add(Duration::from_secs(5));

const _: () = assert!(CALL_TIMEOUT.as_secs() > super::server::REPLY_TIMEOUT.as_secs());

/// Environment variable carrying a token for tools that must not read the master token file.
pub(crate) const TOKEN_ENV: &str = "LUMEN_IPC_TOKEN";

/// A connection to the running app.
#[derive(Debug)]
pub struct Client {
    reader: BufReader<Stream>,
    writer: Stream,
    token: String,
    next_id: u64,
    events: Vec<Value>,
}

impl Client {
    /// Connect to the app using `data_dir` with the token from `LUMEN_IPC_TOKEN`, else the master
    /// token file. Fails when no app is listening.
    pub fn connect(data_dir: &Path) -> Result<Self> {
        // Probe the endpoint metadata first: a missing endpoint means no app, whatever token
        // files an earlier run left behind. Only then read the token.
        if Endpoint::read(data_dir).is_none() {
            return Err(PlatformError::Io(
                "Lumen is not running (no control endpoint found)".to_owned(),
            ));
        }
        let token = match lumen_common::proc::login_env::var(TOKEN_ENV) {
            Ok(token) if !token.trim().is_empty() => token.trim().to_owned(),
            _ => std::fs::read_to_string(endpoint::runtime_dir(data_dir).join("token"))
                .map_err(|_| {
                    PlatformError::Denied(
                        "Lumen is not running for this data directory (no control token found)"
                            .to_owned(),
                    )
                })?
                .trim()
                .to_owned(),
        };
        Self::connect_with(data_dir, &token)
    }

    /// Connect presenting `token`.
    pub fn connect_with(data_dir: &Path, token: &str) -> Result<Self> {
        let endpoint = Endpoint::read(data_dir).ok_or_else(|| {
            PlatformError::Io("Lumen is not running (no control endpoint found)".to_owned())
        })?;
        let stream = endpoint.connect(Duration::from_secs(2)).map_err(|_| {
            PlatformError::Io(
                "Lumen is not running (the control endpoint did not answer)".to_owned(),
            )
        })?;
        stream.set_timeouts(Some(CALL_TIMEOUT))?;
        let writer = stream.try_clone()?;
        Ok(Self {
            reader: BufReader::new(stream),
            writer,
            token: token.to_owned(),
            next_id: 1,
            events: Vec::new(),
        })
    }

    /// True when an app answers `ping` for this data directory.
    #[must_use]
    pub fn is_running(data_dir: &Path) -> bool {
        Self::connect(data_dir).is_ok_and(|mut client| client.call("ping", json!({})).is_ok())
    }

    /// Call `method` and return its result. Error answers become [`PlatformError`]: unauthorized
    /// and forbidden are [`PlatformError::Denied`], the rest [`PlatformError::Protocol`].
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        match self.exchange(method, params)? {
            Ok(result) => Ok(result),
            Err(error) => {
                let text = format!("{}: {}", error.code, error.message);
                Err(match error.code.as_str() {
                    "unauthorized" | "forbidden" => PlatformError::Denied(text),
                    _ => PlatformError::Protocol(text),
                })
            }
        }
    }

    /// Send `method` and read its answer: the outer error is the connection's, the inner one is
    /// the app's, with its stable machine code.
    pub fn exchange(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<std::result::Result<Value, RpcError>> {
        let id = self.next_id;
        self.next_id += 1;
        let request = Request {
            id: json!(id),
            method: method.to_owned(),
            params,
            token: self.token.clone(),
        };
        let mut line = serde_json::to_string(&request)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.writer.flush()?;
        loop {
            let mut buf = Vec::new();
            let read = (&mut self.reader)
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', &mut buf)?;
            if read == 0 {
                return Err(PlatformError::Io("Lumen closed the connection".to_owned()));
            }
            let value: Value = serde_json::from_slice(&buf)?;
            if value.get("ok").is_none() && value.get("event").is_some() {
                // A pushed event on the connection; keep it for the caller and keep waiting for
                // the response to this request.
                self.events.push(value);
                if self.events.len() > 256 {
                    self.events.remove(0);
                }
                continue;
            }
            let response: Response = serde_json::from_value(value)?;
            if response.ok {
                return Ok(Ok(response.result.unwrap_or(Value::Null)));
            }
            return Ok(Err(response
                .error
                .unwrap_or_else(|| RpcError::new("internal", "no error detail"))));
        }
    }

    /// Subscribe this connection to push events; an empty list subscribes to every topic.
    pub fn subscribe(&mut self, topics: &[&str]) -> Result<Value> {
        self.call("events.subscribe", json!({ "topics": topics }))
    }

    /// Take the events pushed since the last call.
    #[must_use]
    pub fn take_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.events)
    }

    /// Wait up to `timeout` for the next pushed event. `Ok(None)` on timeout.
    pub fn recv_event(&mut self, timeout: Duration) -> Result<Option<Value>> {
        if let Some(event) = self.events.first().cloned() {
            self.events.remove(0);
            return Ok(Some(event));
        }
        self.reader.get_ref().set_timeouts(Some(timeout))?;
        let mut buf = Vec::new();
        let read = (&mut self.reader)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut buf);
        self.reader.get_ref().set_timeouts(Some(CALL_TIMEOUT))?;
        let read = match read {
            Ok(read) => read,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(None);
            }
            Err(err) => return Err(err.into()),
        };
        if read == 0 {
            return Err(PlatformError::Io("Lumen closed the connection".to_owned()));
        }
        let value: Value = serde_json::from_slice(&buf)?;
        if value.get("event").is_some() {
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }
}

/// The master token of the app using `data_dir`, for `lumen ipc token`.
pub fn master_token(data_dir: &Path) -> Result<String> {
    TokenStore::new(&endpoint::runtime_dir(data_dir)).master()
}
