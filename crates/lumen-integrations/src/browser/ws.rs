//! Minimal RFC 6455 client: handshake, masked client frames and message
//! reassembly. Speaks `ws://` and `wss://` (TLS through `native-tls`).

use crate::error::IntegrationsError;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::codec::{base64_encode, random_bytes, sha1};
use crate::error::ResultExt;

const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_HANDSHAKE_BYTES: usize = 32 * 1024;
/// Read timeout for the rest of a frame once its first byte arrived: a timeout must mean
/// "no new frame started", never a half-consumed header.
const FRAME_READ_TIMEOUT: Duration = Duration::from_secs(30);
const OP_CONT: u8 = 0x0;
pub(super) const OP_TEXT: u8 = 0x1;
pub(super) const OP_BINARY: u8 = 0x2;
pub(super) const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// TCP connect timeout for a DevTools websocket.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Socket read timeout while waiting for CDP frames.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Socket write timeout while sending CDP frames.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Default port for `wss://` URLs without an explicit port.
const TLS_PORT: u16 = 443;
/// Default port for `ws://` URLs without an explicit port.
const PLAIN_PORT: u16 = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

/// Error text of a failed read or write.
struct WsFailure {
    message: String,
}

impl WsFailure {
    fn plain(message: String) -> Self {
        Self { message }
    }
}

fn io_failure(context: &str, err: io::Error) -> WsFailure {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            WsFailure::plain(format!("{context}: timed out"))
        }
        _ => WsFailure::plain(format!("{context}: {err}")),
    }
}

fn io_err(context: &str, err: io::Error) -> String {
    io_failure(context, err).message
}

fn unmask(payload: &mut [u8], mask: [u8; 4]) {
    for (byte, key) in payload.iter_mut().zip(mask.iter().cycle()) {
        *byte ^= key;
    }
}

fn build_client_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mask = random_bytes::<4>();
    let mut out = Vec::with_capacity(14 + payload.len());
    out.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | len as u8);
    } else if let Ok(len) = u16::try_from(len) {
        out.push(0x80 | 126);
        out.extend_from_slice(&len.to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    let start = out.len();
    out.extend_from_slice(payload);
    unmask(&mut out[start..], mask);
    out
}

pub(super) fn write_frame<W: Write>(
    writer: &mut W,
    opcode: u8,
    payload: &[u8],
) -> Result<(), IntegrationsError> {
    writer
        .write_all(&build_client_frame(opcode, payload))
        .map_err(|err| io_err("websocket write failed", err))?;
    writer
        .flush()
        .map_err(|err| io_err("websocket flush failed", err))
        .map_err(IntegrationsError::from)
}

/// Send one text message.
pub(super) fn send_text<W: Write>(writer: &mut W, text: &str) -> Result<(), IntegrationsError> {
    write_frame(writer, OP_TEXT, text.as_bytes())
}

fn read_exact_lossy<R: Read, const N: usize>(
    reader: &mut R,
    what: &str,
) -> Result<[u8; N], WsFailure> {
    let mut buf = [0u8; N];
    match reader.read_exact(&mut buf) {
        Ok(_) => Ok(buf),
        Err(err) => Err(io_failure(what, err)),
    }
}

fn read_frame_failure<R: Read>(reader: &mut R) -> Result<Frame, WsFailure> {
    let head: [u8; 2] = read_exact_lossy(reader, "websocket read failed")?;
    let masked = head[1] & 0x80 != 0;
    let len = match head[1] & 0x7f {
        126 => u64::from(u16::from_be_bytes(read_exact_lossy(
            reader,
            "websocket length read failed",
        )?)),
        127 => u64::from_be_bytes(read_exact_lossy(reader, "websocket length read failed")?),
        short => u64::from(short),
    };
    if len > MAX_FRAME_BYTES as u64 {
        return Err(WsFailure::plain(format!(
            "websocket frame too large: {len} bytes"
        )));
    }
    let mask = if masked {
        Some(read_exact_lossy::<_, 4>(
            reader,
            "websocket mask read failed",
        )?)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    reader
        .read_exact(&mut payload)
        .map_err(|err| io_failure("websocket payload read failed", err))?;
    if let Some(mask) = mask {
        unmask(&mut payload, mask);
    }
    Ok(Frame {
        fin: head[0] & 0x80 != 0,
        opcode: head[0] & 0x0f,
        payload,
    })
}

#[cfg(test)]
fn read_frame<R: Read>(reader: &mut R) -> Result<Frame, String> {
    read_frame_failure(reader).map_err(|failure| failure.message)
}

fn read_message_failure<S: Read + Write>(stream: &mut S) -> Result<Vec<u8>, WsFailure> {
    let mut data: Vec<u8> = Vec::new();
    loop {
        let frame = read_frame_failure(stream)?;
        match frame.opcode {
            OP_CONT => {
                if data.len().saturating_add(frame.payload.len()) > MAX_FRAME_BYTES {
                    return Err(WsFailure::plain("websocket message too large".to_owned()));
                }
                data.extend_from_slice(&frame.payload);
            }
            OP_TEXT | OP_BINARY => data = frame.payload,
            OP_PING => {
                write_frame(stream, OP_PONG, &frame.payload)
                    .map_err(|err| WsFailure::plain(err.to_string()))?;
                continue;
            }
            OP_PONG => continue,
            OP_CLOSE => {
                return Err(WsFailure::plain(match frame.payload.get(..2) {
                    Some(code) => format!(
                        "websocket closed by remote (code {})",
                        u16::from_be_bytes([code[0], code[1]])
                    ),
                    None => "websocket closed by remote".to_owned(),
                }));
            }
            other => {
                return Err(WsFailure::plain(format!(
                    "unsupported websocket opcode: {other}"
                )));
            }
        }
        if frame.fin {
            return Ok(data);
        }
    }
}

/// Read the next complete data message, answering pings on the way.
pub(super) fn read_message<S: Read + Write>(stream: &mut S) -> Result<Vec<u8>, IntegrationsError> {
    Ok(read_message_failure(stream).map_err(|failure| failure.message)?)
}

/// A reader that yields `first` and then reads through `inner`.
struct Prefixed<'a, S: Read + Write> {
    first: Option<u8>,
    inner: &'a mut S,
}

impl<S: Read + Write> Read for Prefixed<'_, S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(byte) = self.first.take()
            && let Some(slot) = buf.first_mut()
        {
            *slot = byte;
            return Ok(1);
        }
        self.inner.read(buf)
    }
}

impl<S: Read + Write> Write for Prefixed<'_, S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Read a message, reporting `Ok(None)` only when the poll slice expired before any byte of a
/// new frame arrived. Once a frame has started, the rest of the message is read under the full
/// frame timeout, so a slice boundary never leaves half a frame consumed.
pub(super) fn read_message_timeout(
    stream: &mut WsStream,
    slice: Duration,
) -> Result<Option<Vec<u8>>, IntegrationsError> {
    stream.set_read_timeout(Some(slice))?;
    let mut first = [0u8; 1];
    loop {
        match stream.read(&mut first) {
            Ok(0) => return Err("websocket read failed: connection closed".to_owned().into()),
            Ok(_) => break,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(None);
            }
            Err(err) => return Err(format!("websocket read failed: {err}").into()),
        }
    }
    stream.set_read_timeout(Some(FRAME_READ_TIMEOUT))?;
    let result = {
        let mut prefixed = Prefixed {
            first: Some(first[0]),
            inner: stream,
        };
        read_message_failure(&mut prefixed)
    };
    let restore = stream.set_read_timeout(Some(slice));
    let message = match result {
        Ok(data) => Ok(Some(data)),
        Err(failure) => Err(IntegrationsError::Message(failure.message)),
    };
    restore?;
    message
}

/// Read an HTTP head (through the blank line) byte by byte so no frame bytes
/// that follow the handshake are consumed.
pub(super) fn read_http_head<R: Read>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<String, IntegrationsError> {
    let mut out: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    while !out.ends_with(b"\r\n\r\n") {
        if out.len() >= max_bytes {
            return Err(IntegrationsError::Message(
                "HTTP handshake response too large".to_owned(),
            ));
        }
        match reader.read(&mut byte) {
            Ok(0) => {
                return Err(IntegrationsError::Message(
                    "connection closed during HTTP handshake".to_owned(),
                ));
            }
            Ok(_) => out.push(byte[0]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => {
                return Err(IntegrationsError::Message(io_err(
                    "HTTP handshake read failed",
                    err,
                )));
            }
        }
    }
    Ok(String::from_utf8(out).map_err(|_| "HTTP handshake was not valid UTF-8".to_owned())?)
}

/// `Sec-WebSocket-Accept` value the server must answer for `key`.
pub(super) fn accept_key(key: &str) -> String {
    base64_encode(&sha1(format!("{key}{GUID}").as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WsUrl {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl WsUrl {
    fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default = if self.tls { TLS_PORT } else { PLAIN_PORT };
        if self.port == default {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

/// Parse a `ws://` or `wss://` URL into TLS flag, host, port and request path.
fn parse_url(ws_url: &str, default_port: u16) -> Result<WsUrl, IntegrationsError> {
    let (tls, rest) = if let Some(rest) = ws_url.strip_prefix("wss://") {
        (true, rest)
    } else if let Some(rest) = ws_url.strip_prefix("ws://") {
        (false, rest)
    } else {
        return Err(format!("unsupported websocket url: {ws_url}").into());
    };
    let (authority, path) = match rest.split_once('/') {
        Some((authority, tail)) => (authority, format!("/{tail}")),
        None => (rest, "/".to_owned()),
    };
    let unsafe_char = |ch: char| ch.is_control() || ch.is_whitespace();
    if authority.is_empty()
        || authority.contains(unsafe_char)
        || authority.contains('@')
        || path.contains(unsafe_char)
    {
        return Err(format!("invalid websocket url: {ws_url}").into());
    }
    let (host, port_text) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((host, tail)) = after_bracket.split_once(']') else {
            return Err(format!("invalid websocket url: {ws_url}").into());
        };
        if host.is_empty() {
            return Err(format!("invalid websocket url: {ws_url}").into());
        }
        let port_text = match tail.strip_prefix(':') {
            Some(port) => Some(port),
            None if tail.is_empty() => None,
            None => return Err(format!("invalid websocket url: {ws_url}").into()),
        };
        (host.to_owned(), port_text)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') || host.is_empty() {
            return Err(format!("invalid websocket url: {ws_url}").into());
        }
        (host.to_owned(), Some(port))
    } else {
        (authority.to_owned(), None)
    };
    if host.is_empty() || host.contains(unsafe_char) {
        return Err(format!("invalid websocket url: {ws_url}").into());
    }
    let default = if tls { TLS_PORT } else { default_port };
    let port = match port_text {
        Some(port_text) => port_text
            .parse::<u16>()
            .map_err(|_| format!("invalid websocket port in {ws_url}"))?,
        None => default,
    };
    Ok(WsUrl {
        tls,
        host,
        port,
        path,
    })
}

/// Plain TCP or TLS socket carrying the websocket.
#[derive(Debug)]
pub(super) struct WsStream {
    inner: StreamKind,
}

#[derive(Debug)]
enum StreamKind {
    Plain(TcpStream),
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl WsStream {
    pub(super) fn set_read_timeout(
        &self,
        timeout: Option<Duration>,
    ) -> Result<(), IntegrationsError> {
        let result = match &self.inner {
            StreamKind::Plain(stream) => stream.set_read_timeout(timeout),
            StreamKind::Tls(stream) => stream.get_ref().set_read_timeout(timeout),
        };
        Ok(result
            .ctx("failed to set websocket read timeout")
            .map_err(String::from)?)
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> Result<(), IntegrationsError> {
        let result = match &self.inner {
            StreamKind::Plain(stream) => stream.set_write_timeout(timeout),
            StreamKind::Tls(stream) => stream.get_ref().set_write_timeout(timeout),
        };
        Ok(result
            .ctx("failed to set websocket write timeout")
            .map_err(String::from)?)
    }
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.inner {
            StreamKind::Plain(stream) => stream.read(buf),
            StreamKind::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.inner {
            StreamKind::Plain(stream) => stream.write(buf),
            StreamKind::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.inner {
            StreamKind::Plain(stream) => stream.flush(),
            StreamKind::Tls(stream) => stream.flush(),
        }
    }
}

fn connect_tcp(host: &str, port: u16) -> Result<TcpStream, IntegrationsError> {
    let addr = if host == "localhost" {
        SocketAddr::from(([127, 0, 0, 1], port))
    } else if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        SocketAddr::new(ip, port)
    } else {
        (host, port)
            .to_socket_addrs()
            .ctx(format_args!("failed to resolve CDP websocket host {host}"))?
            .next()
            .ok_or_else(|| format!("CDP websocket host {host} resolved to no address"))?
    };
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .ctx(format_args!("failed to connect to CDP websocket at {addr}"))?;
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .ctx("failed to set websocket read timeout")?;
    stream
        .set_write_timeout(Some(WRITE_TIMEOUT))
        .ctx("failed to set websocket write timeout")?;
    Ok(stream)
}

fn handshake<S: Read + Write>(
    stream: &mut S,
    path: &str,
    host_header: &str,
) -> Result<(), IntegrationsError> {
    let key = base64_encode(&random_bytes::<16>());
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|err| io_err("websocket handshake write failed", err))?;
    stream
        .flush()
        .map_err(|err| io_err("websocket handshake flush failed", err))?;
    let response = read_http_head(stream, MAX_HANDSHAKE_BYTES)?;
    let mut lines = response.split("\r\n");
    let status = lines.next().unwrap_or_default();
    if !status.contains(" 101") {
        return Err(format!("websocket handshake failed: {status}").into());
    }
    let accept = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("sec-websocket-accept"))
        .map(|(_, value)| value.trim())
        .last();
    match accept {
        Some(value) if value == accept_key(&key) => Ok(()),
        Some(value) => Err(format!("invalid Sec-WebSocket-Accept header: {value}").into()),
        None => Err(IntegrationsError::Message(
            "missing Sec-WebSocket-Accept header".to_owned(),
        )),
    }
}

/// Connect to a `ws://` or `wss://` endpoint and finish the upgrade.
pub(super) fn connect(ws_url: &str, default_port: u16) -> Result<WsStream, IntegrationsError> {
    let parsed = parse_url(ws_url, default_port)?;
    let mut tcp = connect_tcp(&parsed.host, parsed.port)?;
    let mut stream = if parsed.tls {
        let connector = native_tls::TlsConnector::builder()
            .build()
            .ctx("failed to initialise TLS for websocket")?;
        let tls = connector
            .connect(&parsed.host, tcp)
            .ctx(format_args!("TLS handshake with {} failed", parsed.host))?;
        WsStream {
            inner: StreamKind::Tls(Box::new(tls)),
        }
    } else {
        let _ = &mut tcp;
        WsStream {
            inner: StreamKind::Plain(tcp),
        }
    };
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    handshake(&mut stream, &parsed.path, &parsed.host_header())?;
    Ok(stream)
}

#[cfg(test)]
pub(super) mod test_support {
    //! In-memory stream and server-side frame helpers for websocket tests.

    use super::*;

    pub(in crate::browser) fn server_text_frame(payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x81];
        if payload.len() < 126 {
            out.push(payload.len() as u8);
        } else if let Ok(len) = u16::try_from(payload.len()) {
            out.push(126);
            out.extend_from_slice(&len.to_be_bytes());
        } else {
            out.push(127);
            out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        out.extend_from_slice(payload);
        out
    }

    /// Client reading its own output: parse one frame, return it and its size.
    pub(super) fn parse_frame(buf: &[u8]) -> Result<(Frame, usize), String> {
        let mut cursor = io::Cursor::new(buf);
        let frame = read_frame(&mut cursor)?;
        Ok((frame, cursor.position() as usize))
    }

    pub(in crate::browser) fn read_client_frame<R: Read>(
        reader: &mut R,
    ) -> Result<(u8, Vec<u8>), String> {
        let frame = read_frame(reader)?;
        Ok((frame.opcode, frame.payload))
    }

    pub(super) struct MemStream {
        pub input: Vec<u8>,
        pub position: usize,
        pub output: Vec<u8>,
    }

    impl MemStream {
        pub(super) fn new(input: Vec<u8>) -> Self {
            Self {
                input,
                position: 0,
                output: Vec::new(),
            }
        }
    }

    impl Read for MemStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let rest = &self.input[self.position.min(self.input.len())..];
            let count = rest.len().min(buf.len());
            buf[..count].copy_from_slice(&rest[..count]);
            self.position += count;
            Ok(count)
        }
    }

    impl Write for MemStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    #[test]
    fn accept_key_matches_rfc_vector() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn client_frame_codec_masks_and_roundtrips() -> Result<(), String> {
        let payload = b"hello cdp";
        let frame = build_client_frame(OP_TEXT, payload);
        assert_eq!(frame[0], 0x81);
        assert_ne!(frame[1] & 0x80, 0, "client frames must be masked");
        assert_eq!(usize::from(frame[1] & 0x7f), payload.len());
        let (parsed, consumed) = parse_frame(&frame)?;
        assert_eq!(consumed, frame.len());
        assert!(parsed.fin);
        assert_eq!(parsed.opcode, OP_TEXT);
        assert_eq!(parsed.payload.as_slice(), payload.as_slice());

        let big = vec![b'x'; 300];
        let big_frame = build_client_frame(OP_BINARY, &big);
        assert_eq!(big_frame[1] & 0x7f, 126);
        let (big_parsed, big_consumed) = parse_frame(&big_frame)?;
        assert_eq!(big_consumed, big_frame.len());
        assert_eq!(big_parsed.opcode, OP_BINARY);
        assert_eq!(big_parsed.payload, big);
        Ok(())
    }

    #[test]
    fn client_frame_uses_64_bit_length_past_u16() -> Result<(), String> {
        let big = vec![7u8; 70_000];
        let frame = build_client_frame(OP_BINARY, &big);
        assert_eq!(frame[1] & 0x7f, 127);
        assert_eq!(parse_frame(&frame)?.0.payload, big);
        // 125 and 126 bytes straddle the short/16-bit boundary.
        assert_eq!(build_client_frame(OP_TEXT, &[0; 125])[1] & 0x7f, 125);
        assert_eq!(build_client_frame(OP_TEXT, &[0; 126])[1] & 0x7f, 126);
        Ok(())
    }

    #[test]
    fn read_message_handles_fragmentation_and_ping() -> Result<(), String> {
        let mut input = Vec::new();
        // ping with "pp"
        input.extend_from_slice(&[0x89, 2]);
        input.extend_from_slice(b"pp");
        // fragmented text: fin=false "hel", continuation fin=true "lo"
        input.extend_from_slice(&[0x01, 3]);
        input.extend_from_slice(b"hel");
        input.extend_from_slice(&[0x80, 2]);
        input.extend_from_slice(b"lo");
        let mut stream = MemStream::new(input);
        let message = read_message(&mut stream)?;
        assert_eq!(message.as_slice(), b"hello");
        assert!(!stream.output.is_empty());
        let (pong, _) = parse_frame(&stream.output)?;
        assert_eq!(pong.opcode, OP_PONG);
        assert_eq!(pong.payload.as_slice(), b"pp");
        assert_ne!(stream.output[1] & 0x80, 0, "pong must be masked");
        Ok(())
    }

    #[test]
    fn read_message_rejects_close_and_reads_large_server_frame() -> Result<(), String> {
        let mut close_stream = MemStream::new(vec![0x88, 0]);
        assert!(read_message(&mut close_stream).is_err());

        let payload = vec![b'a'; 70_000];
        let mut stream = MemStream::new(server_text_frame(&payload));
        let message = read_message(&mut stream)?;
        assert_eq!(message.len(), 70_000);
        Ok(())
    }

    #[test]
    fn read_message_rejects_unknown_opcodes_oversize_and_truncated_input() {
        let err = read_message(&mut MemStream::new(vec![0x83, 0])).err();
        assert_eq!(
            err.as_ref().map(|err| err.to_string()).as_deref(),
            Some("unsupported websocket opcode: 3")
        );
        // Declared 2^40-byte frame is refused before any allocation.
        let mut huge = vec![0x81, 127];
        huge.extend_from_slice(&(1u64 << 40).to_be_bytes());
        let err = read_message(&mut MemStream::new(huge))
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.starts_with("websocket frame too large"), "{err}");
        // EOF mid-payload is an error, not a short message.
        let err = read_message(&mut MemStream::new(vec![0x81, 5, b'a'])).err();
        assert!(
            err.is_some_and(|err| err.to_string().starts_with("websocket payload read failed"))
        );
        // A new data frame while a fragmented message is open restarts it.
        let restart = vec![0x01, 1, b'a', 0x81, 1, b'b'];
        assert_eq!(
            read_message(&mut MemStream::new(restart)).ok(),
            Some(b"b".to_vec())
        );
    }

    fn loopback_stream(server: impl FnOnce(TcpStream) + Send + 'static) -> WsStream {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            server(stream);
        });
        let tcp = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback");
        tcp.set_read_timeout(Some(Duration::from_millis(20)))
            .expect("timeout");
        WsStream {
            inner: StreamKind::Plain(tcp),
        }
    }

    #[test]
    fn a_slice_timeout_never_leaves_half_a_frame_consumed() {
        let frame = server_text_frame(br#"{"ok":true}"#);
        let head = frame[..1].to_vec();
        let rest = frame[1..].to_vec();
        let mut stream = loopback_stream(move |mut socket| {
            let _ = socket.write_all(&head);
            let _ = socket.flush();
            std::thread::sleep(Duration::from_millis(60));
            let _ = socket.write_all(&rest);
            let _ = socket.flush();
        });
        let message = read_message_timeout(&mut stream, Duration::from_millis(20))
            .expect("read")
            .expect("a started frame is completed, not dropped");
        assert_eq!(message.as_slice(), br#"{"ok":true}"#);
    }

    #[test]
    fn a_slice_timeout_with_no_bytes_returns_none_and_keeps_the_stream_in_step() {
        let frame = server_text_frame(b"after");
        let mut stream = loopback_stream(move |mut socket| {
            std::thread::sleep(Duration::from_millis(40));
            let _ = socket.write_all(&frame);
            let _ = socket.flush();
        });
        assert!(
            read_message_timeout(&mut stream, Duration::from_millis(20))
                .expect("first read")
                .is_none()
        );
        let message = read_message_timeout(&mut stream, Duration::from_secs(1))
            .expect("second read")
            .expect("frame arrives");
        assert_eq!(message, b"after");
    }

    #[test]
    fn read_http_head_stops_at_blank_line_without_overreading() -> Result<(), String> {
        let mut stream = MemStream::new(b"HTTP/1.1 101 X\r\nA: b\r\n\r\n\x81\x00".to_vec());
        let head = read_http_head(&mut stream, 1024)?;
        assert!(head.ends_with("\r\n\r\n"));
        assert_eq!(&stream.input[stream.position..], b"\x81\x00");
        assert!(read_http_head(&mut MemStream::new(b"abc".to_vec()), 1024).is_err());
        let err = read_http_head(&mut MemStream::new(vec![b'a'; 64]), 8).err();
        assert_eq!(
            err.as_ref().map(|err| err.to_string()).as_deref(),
            Some("HTTP handshake response too large")
        );
        Ok(())
    }

    #[test]
    fn parse_url_extracts_scheme_host_port_and_path() {
        assert_eq!(
            parse_url("ws://127.0.0.1:9222/devtools/page/AB", 1),
            Ok(WsUrl {
                tls: false,
                host: "127.0.0.1".to_owned(),
                port: 9222,
                path: "/devtools/page/AB".to_owned(),
            })
        );
        assert_eq!(
            parse_url("ws://localhost", 4000),
            Ok(WsUrl {
                tls: false,
                host: "localhost".to_owned(),
                port: 4000,
                path: "/".to_owned(),
            })
        );
        assert_eq!(
            parse_url("ws://h:80/a?b=c", 1),
            Ok(WsUrl {
                tls: false,
                host: "h".to_owned(),
                port: 80,
                path: "/a?b=c".to_owned(),
            })
        );
        assert_eq!(
            parse_url("wss://remote.internal:8443/devtools/browser/1", 1),
            Ok(WsUrl {
                tls: true,
                host: "remote.internal".to_owned(),
                port: 8443,
                path: "/devtools/browser/1".to_owned(),
            })
        );
        // wss defaults to 443, independent of the plain fallback port.
        assert_eq!(
            parse_url("wss://remote.internal/devtools/page/1", 9222),
            Ok(WsUrl {
                tls: true,
                host: "remote.internal".to_owned(),
                port: 443,
                path: "/devtools/page/1".to_owned(),
            })
        );
        assert_eq!(
            parse_url("wss://[::1]:9222/devtools/page/1", 1),
            Ok(WsUrl {
                tls: true,
                host: "::1".to_owned(),
                port: 9222,
                path: "/devtools/page/1".to_owned(),
            })
        );
        let host_header = |url: &str| parse_url(url, 1).map(|parsed| parsed.host_header());
        assert_eq!(
            host_header("wss://remote.internal/x").as_deref(),
            Ok("remote.internal")
        );
        assert_eq!(
            host_header("wss://remote.internal:8443/x").as_deref(),
            Ok("remote.internal:8443")
        );
        assert_eq!(host_header("wss://[::1]/x").as_deref(), Ok("[::1]"));
        for bad in [
            "http://127.0.0.1:1/x",
            "ws:///x",
            "ws://h:notaport/x",
            "ws://h:70000/x",
            "ws://h:1/a b",
            "ws://h:1/a\nb",
            "wss://",
            "wss://@host/x",
            "wss://[::1/x",
            "wss://h:1:2/x",
        ] {
            assert!(parse_url(bad, 1).is_err(), "{bad:?}");
        }
    }
}
