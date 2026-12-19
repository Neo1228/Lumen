//! Public websocket endpoints built on the in-house RFC 6455 code: a client for services that
//! speak JSON over a socket (chat gateways) and the server side of the handshake for hermetic
//! fakes that drive the client over real TCP.

use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

use super::ws::{
    OP_CLOSE, OP_TEXT, WsStream, accept_key, connect, read_http_head, read_message,
    read_message_timeout, send_text, write_frame,
};
use crate::error::IntegrationsError;

/// Longest handshake head a fake server accepts.
const SERVER_HEAD_CAP: usize = 16 * 1024;
/// Longest a fake server waits for the rest of a message once its first byte arrived.
const SERVER_MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);

/// Close code carried by a "websocket closed by remote (code N)" error text.
#[must_use]
pub fn close_code(error: &str) -> Option<u16> {
    let tail = error.split("closed by remote (code ").nth(1)?;
    tail.split(')').next()?.trim().parse().ok()
}

/// A connected `ws://` or `wss://` client.
#[derive(Debug)]
pub struct WsClient {
    stream: WsStream,
}

impl WsClient {
    /// Connect and finish the upgrade handshake.
    ///
    /// # Errors
    /// Fails when the URL is malformed, the host is unreachable, TLS fails or the server does not upgrade.
    pub fn connect(url: &str) -> Result<Self, IntegrationsError> {
        Ok(Self {
            stream: connect(url, 80)?,
        })
    }

    /// Send one text message.
    ///
    /// # Errors
    /// Fails when the socket write fails.
    pub fn send_text(&mut self, text: &str) -> Result<(), IntegrationsError> {
        send_text(&mut self.stream, text)
    }

    /// Wait up to `slice` for the next text message. `Ok(None)` means nothing arrived in time;
    /// a close from the peer is an error whose text [`close_code`] can decode.
    ///
    /// # Errors
    /// Fails when the connection closed, the frame was malformed or the payload was not UTF-8.
    pub fn recv_timeout(&mut self, slice: Duration) -> Result<Option<String>, IntegrationsError> {
        let Some(bytes) = read_message_timeout(&mut self.stream, slice)? else {
            return Ok(None);
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| IntegrationsError::Protocol("websocket text was not UTF-8".to_owned()))
    }

    /// Send a close frame with `code` (best effort).
    pub fn close(&mut self, code: u16) {
        let _ = write_frame(&mut self.stream, OP_CLOSE, &code.to_be_bytes());
    }
}

/// The server side of one accepted websocket, for fakes of chat gateways.
#[derive(Debug)]
pub struct WsServerConn {
    stream: TcpStream,
}

impl WsServerConn {
    /// Read the upgrade request from `stream` and answer `101 Switching Protocols`.
    ///
    /// # Errors
    /// Fails when the request is not a websocket upgrade or the answer cannot be written.
    pub fn accept(mut stream: TcpStream) -> Result<Self, IntegrationsError> {
        let head = read_http_head(&mut stream, SERVER_HEAD_CAP)?;
        let key = head
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.trim().eq_ignore_ascii_case("sec-websocket-key"))
            .map(|(_, value)| value.trim().to_owned())
            .ok_or_else(|| IntegrationsError::Protocol("missing Sec-WebSocket-Key".to_owned()))?;
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept_key(&key)
        );
        stream
            .write_all(response.as_bytes())
            .and_then(|()| stream.flush())
            .map_err(|err| IntegrationsError::Io(format!("websocket accept failed: {err}")))?;
        Ok(Self { stream })
    }

    /// One unmasked server frame.
    fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode];
        let len = payload.len();
        if len < 126 {
            out.push(len as u8);
        } else if let Ok(len) = u16::try_from(len) {
            out.push(126);
            out.extend_from_slice(&len.to_be_bytes());
        } else {
            out.push(127);
            out.extend_from_slice(&(len as u64).to_be_bytes());
        }
        out.extend_from_slice(payload);
        out
    }

    fn write(&mut self, opcode: u8, payload: &[u8]) -> Result<(), IntegrationsError> {
        self.stream
            .write_all(&Self::frame(opcode, payload))
            .and_then(|()| self.stream.flush())
            .map_err(|err| IntegrationsError::Io(format!("websocket write failed: {err}")))
    }

    /// Send one unmasked text message.
    ///
    /// # Errors
    /// Fails when the socket write fails.
    pub fn send_text(&mut self, text: &str) -> Result<(), IntegrationsError> {
        self.write(OP_TEXT, text.as_bytes())
    }

    /// Send a close frame with `code`.
    ///
    /// # Errors
    /// Fails when the socket write fails.
    pub fn send_close(&mut self, code: u16) -> Result<(), IntegrationsError> {
        self.write(OP_CLOSE, &code.to_be_bytes())
    }

    /// Wait up to `slice` for a client text message; `Ok(None)` when none started in time.
    ///
    /// # Errors
    /// Fails when the client closed the socket or sent a malformed frame.
    pub fn recv_timeout(&mut self, slice: Duration) -> Result<Option<String>, IntegrationsError> {
        self.stream
            .set_read_timeout(Some(slice))
            .map_err(|err| IntegrationsError::Io(err.to_string()))?;
        let mut first = [0u8; 1];
        match self.stream.peek(&mut first) {
            Ok(0) => {
                return Err(IntegrationsError::Io(
                    "websocket closed by client".to_owned(),
                ));
            }
            Ok(_) => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(None);
            }
            Err(err) => return Err(IntegrationsError::Io(err.to_string())),
        }
        self.stream
            .set_read_timeout(Some(SERVER_MESSAGE_TIMEOUT))
            .map_err(|err| IntegrationsError::Io(err.to_string()))?;
        let bytes = read_message(&mut self.stream)?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| IntegrationsError::Protocol("websocket text was not UTF-8".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn client_and_server_talk_over_loopback() -> Result<(), String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let server = std::thread::spawn(move || -> Result<(), String> {
            let (stream, _) = listener.accept().map_err(|e| e.to_string())?;
            let mut conn = WsServerConn::accept(stream).map_err(|e| e.to_string())?;
            conn.send_text("hello").map_err(|e| e.to_string())?;
            let got = conn
                .recv_timeout(Duration::from_secs(5))
                .map_err(|e| e.to_string())?;
            assert_eq!(got.as_deref(), Some("ping"));
            conn.send_close(4004).map_err(|e| e.to_string())
        });
        let mut client =
            WsClient::connect(&format!("ws://127.0.0.1:{port}/x")).map_err(|e| e.to_string())?;
        let first = client
            .recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        assert_eq!(first.as_deref(), Some("hello"));
        client.send_text("ping").map_err(|e| e.to_string())?;
        let err = client
            .recv_timeout(Duration::from_secs(5))
            .err()
            .ok_or("expected close")?;
        assert_eq!(close_code(&err.to_string()), Some(4004));
        server.join().map_err(|_| "server panicked".to_owned())?
    }

    #[test]
    fn idle_socket_times_out_without_error() -> Result<(), String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let server = std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                if let Ok(mut conn) = WsServerConn::accept(stream) {
                    let _ = conn.recv_timeout(Duration::from_millis(600));
                }
            }
        });
        let mut client =
            WsClient::connect(&format!("ws://127.0.0.1:{port}/")).map_err(|e| e.to_string())?;
        let got = client
            .recv_timeout(Duration::from_millis(80))
            .map_err(|e| e.to_string())?;
        assert_eq!(got, None);
        server.join().map_err(|_| "panic".to_owned())
    }

    #[test]
    fn close_code_parses_only_tagged_text() {
        assert_eq!(
            close_code("websocket closed by remote (code 1000)"),
            Some(1000)
        );
        assert_eq!(close_code("websocket closed by remote"), None);
    }
}
