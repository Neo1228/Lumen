//! Bounded HTTP/1.1 request reading and parsing.
//!
//! Every limit is explicit: request line, header block, header count and body size are capped,
//! and the whole request must arrive within one total deadline (slowloris).

use std::io::Read;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::HttpError;

const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_REQUEST_LINE_BYTES: usize = 4096;
const MAX_HEADERS: usize = 64;
const MAX_HEADER_NAME_BYTES: usize = 64;
const MAX_METHOD_BYTES: usize = 8;
const READ_CHUNK_BYTES: usize = 2048;

/// Total time a client gets to send a full request; per-read timeouts alone let a trickle hold a slot.
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Head,
    Post,
    Delete,
    Options,
    /// Any other well-formed method token (`PUT`, `PATCH`, ...).
    Other,
}

impl Method {
    fn parse(token: &str) -> Self {
        match token {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "DELETE" => Self::Delete,
            "OPTIONS" => Self::Options,
            _ => Self::Other,
        }
    }

    /// Wire name, as used in `Allow` headers.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
            Self::Other => "",
        }
    }
}

/// The request headers the server acts on; every other header is validated and dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Header {
    Host,
    Origin,
    Authorization,
    Cookie,
    ContentType,
    Accept,
    IfNoneMatch,
    /// `Range: bytes=...` for static assets.
    Range,
    /// `If-Range`: honour `Range` only while the validator still matches.
    IfRange,
    /// SSE resume point (`EventSource` sets it on reconnect).
    LastEventId,
    /// The scheme a reverse proxy saw (`https` when TLS ends at the proxy).
    ForwardedProto,
    /// `Sec-Fetch-Mode`: `navigate` for page loads, `cors`/`same-origin` for script requests.
    SecFetchMode,
    /// GitHub webhook signature (`sha256=<hex>`).
    XHubSignature256,
    /// GitHub webhook event name.
    XGithubEvent,
    /// GitHub webhook delivery id.
    XGithubDelivery,
    /// Linear webhook signature (hex HMAC-SHA256).
    LinearSignature,
    /// Linear webhook signature alternative header.
    XLinearSignature,
    /// Linear webhook delivery id.
    XLinearDelivery,
    /// Who `tailscale serve` says is calling. Serve removes a caller's own copy.
    TailscaleUserLogin,
    /// Set by `tailscaled` on a request that arrived from the internet through Funnel.
    TailscaleFunnelRequest,
    /// The address a reverse proxy saw.
    ForwardedFor,
    /// The host name a reverse proxy saw.
    ForwardedHost,
}

const KNOWN_HEADERS: [(&str, Header); 22] = [
    ("host", Header::Host),
    ("origin", Header::Origin),
    ("authorization", Header::Authorization),
    ("cookie", Header::Cookie),
    ("content-type", Header::ContentType),
    ("accept", Header::Accept),
    ("if-none-match", Header::IfNoneMatch),
    ("range", Header::Range),
    ("if-range", Header::IfRange),
    ("last-event-id", Header::LastEventId),
    ("x-forwarded-proto", Header::ForwardedProto),
    ("sec-fetch-mode", Header::SecFetchMode),
    ("x-hub-signature-256", Header::XHubSignature256),
    ("x-github-event", Header::XGithubEvent),
    ("x-github-delivery", Header::XGithubDelivery),
    ("linear-signature", Header::LinearSignature),
    ("x-linear-signature", Header::XLinearSignature),
    ("linear-delivery", Header::XLinearDelivery),
    ("tailscale-user-login", Header::TailscaleUserLogin),
    ("tailscale-funnel-request", Header::TailscaleFunnelRequest),
    ("x-forwarded-for", Header::ForwardedFor),
    ("x-forwarded-host", Header::ForwardedHost),
];

fn classify(name: &str) -> Option<Header> {
    KNOWN_HEADERS
        .iter()
        .find(|(known, _)| name.eq_ignore_ascii_case(known))
        .map(|(_, header)| *header)
}

#[derive(Debug, Default)]
pub(crate) struct Headers(Vec<(Header, String)>);

impl Headers {
    /// First value of `header` (trimmed).
    pub(crate) fn first(&self, header: Header) -> Option<&str> {
        self.all(header).next()
    }

    /// Every value of `header`, in arrival order.
    pub(crate) fn all(&self, header: Header) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(move |(name, _)| *name == header)
            .map(|(_, value)| value.as_str())
    }

    #[cfg(test)]
    pub(crate) fn with(mut self, header: Header, value: &str) -> Self {
        self.0.push((header, value.to_owned()));
        self
    }
}

#[derive(Debug)]
pub(crate) struct Request {
    pub method: Method,
    pub target: String,
    pub headers: Headers,
    pub body: Vec<u8>,
}

/// Parsed request head: everything before the body.
struct Head {
    method: Method,
    target: String,
    headers: Headers,
    framing: Framing,
}

/// How the request body is delimited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Framing {
    /// `Content-Length` bytes (zero when absent).
    Length(usize),
    /// `Transfer-Encoding: chunked`.
    Chunked,
}

fn timeout() -> HttpError {
    HttpError::new(408, "request timeout")
}

/// A blocking stream whose socket read timeout can be updated between reads.
pub(crate) trait HttpIo: Read {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()>;
}

impl HttpIo for TcpStream {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        TcpStream::set_read_timeout(self, timeout)
    }
}

/// Read one chunk, never waiting past `deadline` in total.
fn read_before<S: HttpIo>(
    stream: &mut S,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<usize, HttpError> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(timeout());
        }
        let _ = stream.set_read_timeout(Some(remaining));
        match stream.read(buf) {
            Ok(read) => return Ok(read),
            // A signal: a read with a time limit is not taken up again by the system.
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(timeout());
            }
            Err(_) => return Err(HttpError::bad_request("read failed")),
        }
    }
}

pub(crate) fn read_request<S: HttpIo>(stream: &mut S) -> Result<Request, HttpError> {
    read_request_within(stream, REQUEST_DEADLINE)
}

pub(crate) fn read_request_within<S: HttpIo>(
    stream: &mut S,
    total: Duration,
) -> Result<Request, HttpError> {
    let deadline = Instant::now() + total;
    let mut buf: Vec<u8> = Vec::with_capacity(READ_CHUNK_BYTES);
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let mut scanned = 0usize;
    let header_end = loop {
        let read = read_before(stream, &mut chunk, deadline)?;
        if read == 0 {
            return Err(HttpError::bad_request("empty request"));
        }
        buf.extend_from_slice(&chunk[..read]);
        // Only look at bytes that could complete a terminator started in the previous chunk.
        if let Some(pos) = find_head_end(&buf, scanned.saturating_sub(3)) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(HttpError::new(431, "headers too large"));
        }
        scanned = buf.len();
    };
    if header_end > MAX_HEADER_BYTES {
        return Err(HttpError::new(431, "headers too large"));
    }
    let head_bytes = buf
        .get(..header_end.saturating_sub(4))
        .ok_or_else(|| HttpError::bad_request("malformed request"))?;
    let head = parse_head(head_bytes)?;
    // Bytes after the header block already read are the start of the body; anything past
    // the body (pipelined data) is dropped because every response closes the connection.
    let mut body = buf.split_off(header_end);
    match head.framing {
        Framing::Length(length) => {
            if length > MAX_BODY_BYTES {
                return Err(HttpError::new(413, "body too large"));
            }
            body.truncate(length);
            body.reserve(length - body.len());
            while body.len() < length {
                let want = (length - body.len()).min(chunk.len());
                let read = read_before(stream, &mut chunk[..want], deadline)?;
                if read == 0 {
                    return Err(HttpError::bad_request("incomplete body"));
                }
                body.extend_from_slice(&chunk[..read]);
            }
        }
        Framing::Chunked => {
            body = loop {
                if let Some((decoded, _used)) = decode_chunked(&body)? {
                    break decoded;
                }
                let read = read_before(stream, &mut chunk, deadline)?;
                if read == 0 {
                    return Err(HttpError::bad_request("incomplete body"));
                }
                body.extend_from_slice(&chunk[..read]);
            };
        }
    }

    Ok(Request {
        method: head.method,
        target: head.target,
        headers: head.headers,
        body,
    })
}

/// Offset just past the first `\r\n\r\n` at or after `from`.
fn find_head_end(buf: &[u8], from: usize) -> Option<usize> {
    buf.get(from..)?
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|pos| from + pos + 4)
}

/// Parse the request line and headers (the bytes before the blank line).
fn parse_head(head_bytes: &[u8]) -> Result<Head, HttpError> {
    let head = std::str::from_utf8(head_bytes)
        .map_err(|_invalid| HttpError::bad_request("invalid header encoding"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpError::bad_request("missing request line"))?;
    if request_line.len() > MAX_REQUEST_LINE_BYTES {
        return Err(HttpError::bad_request("request line too long"));
    }
    let (method, target) = parse_request_line(request_line)?;
    let (headers, framing) = parse_headers(lines)?;
    Ok(Head {
        method,
        target: target.to_owned(),
        headers,
        framing,
    })
}

fn parse_request_line(line: &str) -> Result<(Method, &str), HttpError> {
    let mut parts = line.split(' ');
    let method = parts
        .next()
        .ok_or_else(|| HttpError::bad_request("missing method"))?;
    let target = parts
        .next()
        .ok_or_else(|| HttpError::bad_request("missing target"))?;
    let version = parts
        .next()
        .ok_or_else(|| HttpError::bad_request("missing version"))?;
    if parts.next().is_some()
        || method.is_empty()
        || target.is_empty()
        || !version.starts_with("HTTP/")
    {
        return Err(HttpError::bad_request("malformed request line"));
    }
    if method.len() > MAX_METHOD_BYTES || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(HttpError::bad_request("invalid method"));
    }
    if target.len() > MAX_REQUEST_LINE_BYTES {
        return Err(HttpError::bad_request("target too long"));
    }
    Ok((Method::parse(method), target))
}

/// Validate every header line, keep the ones the server uses, and resolve the body framing.
///
/// `Content-Length` together with `Transfer-Encoding` is refused (request smuggling), as is any
/// transfer coding other than a single `chunked`.
fn parse_headers<'a>(
    lines: impl Iterator<Item = &'a str>,
) -> Result<(Headers, Framing), HttpError> {
    let mut kept = Vec::new();
    let mut count = 0usize;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| HttpError::bad_request("malformed header"))?;
        if name.is_empty()
            || name.len() > MAX_HEADER_NAME_BYTES
            || name
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err(HttpError::bad_request("invalid header name"));
        }
        if count >= MAX_HEADERS {
            return Err(HttpError::new(431, "too many headers"));
        }
        count += 1;
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(HttpError::bad_request("duplicate content-length"));
            }
            content_length = Some(
                value
                    .parse::<usize>()
                    .map_err(|_invalid| HttpError::bad_request("invalid content-length"))?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if chunked || !value.eq_ignore_ascii_case("chunked") {
                return Err(HttpError::bad_request("unsupported transfer-encoding"));
            }
            chunked = true;
        } else if let Some(header) = classify(name) {
            kept.push((header, value.to_owned()));
        }
    }
    let framing = match (chunked, content_length) {
        (true, Some(_)) => {
            return Err(HttpError::bad_request(
                "content-length with transfer-encoding",
            ));
        }
        (true, None) => Framing::Chunked,
        (false, length) => Framing::Length(length.unwrap_or(0)),
    };
    Ok((Headers(kept), framing))
}

/// Longest chunk-size line (hex size plus extensions) and trailer line accepted.
const MAX_CHUNK_LINE_BYTES: usize = 256;
/// Most raw bytes (framing, extensions, trailers) a chunked body may spend beyond its payload.
const MAX_CHUNK_OVERHEAD_BYTES: usize = 8 * 1024;

/// One CRLF-terminated line starting at `at`: its text (without CRLF) and the offset past it.
/// `Ok(None)` while the line has not fully arrived.
fn chunk_line(raw: &[u8], at: usize) -> Result<Option<(&[u8], usize)>, HttpError> {
    let rest = raw.get(at..).unwrap_or_default();
    let window = &rest[..rest.len().min(MAX_CHUNK_LINE_BYTES + 2)];
    match window.windows(2).position(|pair| pair == b"\r\n") {
        Some(end) if end <= MAX_CHUNK_LINE_BYTES => Ok(Some((&rest[..end], at + end + 2))),
        Some(_) => Err(HttpError::bad_request("chunk line too long")),
        None if rest.len() > MAX_CHUNK_LINE_BYTES => {
            Err(HttpError::bad_request("chunk line too long"))
        }
        None => Ok(None),
    }
}

/// Decode a chunked body from `raw` (bytes after the header block).
///
/// Returns the payload and how many raw bytes it used, or `Ok(None)` when more bytes are needed.
/// Chunk extensions and trailers are validated for size and dropped. The decoded payload is
/// capped at [`MAX_BODY_BYTES`].
fn decode_chunked(raw: &[u8]) -> Result<Option<(Vec<u8>, usize)>, HttpError> {
    if raw.len() > MAX_BODY_BYTES + MAX_CHUNK_OVERHEAD_BYTES {
        return Err(HttpError::new(413, "body too large"));
    }
    let mut body = Vec::new();
    let mut at = 0usize;
    loop {
        let Some((line, next)) = chunk_line(raw, at)? else {
            return Ok(None);
        };
        let size_text = line.split(|byte| *byte == b';').next().unwrap_or_default();
        let size_text = std::str::from_utf8(size_text)
            .map_err(|_invalid| HttpError::bad_request("invalid chunk size"))?;
        if size_text.is_empty()
            || size_text.len() > 8
            || !size_text.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(HttpError::bad_request("invalid chunk size"));
        }
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_invalid| HttpError::bad_request("invalid chunk size"))?;
        at = next;
        if size == 0 {
            // Trailer section: header-like lines up to an empty line.
            loop {
                let Some((trailer, after)) = chunk_line(raw, at)? else {
                    return Ok(None);
                };
                at = after;
                if trailer.is_empty() {
                    return Ok(Some((body, at)));
                }
            }
        }
        if body.len() + size > MAX_BODY_BYTES {
            return Err(HttpError::new(413, "body too large"));
        }
        let end = at + size;
        let Some(data) = raw.get(at..end) else {
            return Ok(None);
        };
        match raw.get(end..end + 2) {
            Some(b"\r\n") => {}
            Some(_) => return Err(HttpError::bad_request("malformed chunk")),
            None => return Ok(None),
        }
        body.extend_from_slice(data);
        at = end + 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> Result<Head, HttpError> {
        parse_head(text.as_bytes())
    }

    fn err(text: &str) -> Option<(u16, String)> {
        head(text).err().map(|e| (e.status, e.message.into_owned()))
    }

    #[test]
    fn parses_method_target_and_known_headers() -> Result<(), HttpError> {
        let parsed = head(
            "POST /api/reply?x=1 HTTP/1.1\r\nHost: a:1\r\nCONTENT-TYPE:  application/json \r\nUser-Agent: curl\r\nContent-Length: 12",
        )?;
        assert_eq!(parsed.method, Method::Post);
        assert_eq!(parsed.target, "/api/reply?x=1");
        assert_eq!(parsed.framing, Framing::Length(12));
        assert_eq!(parsed.headers.first(Header::Host), Some("a:1"));
        assert_eq!(
            parsed.headers.first(Header::ContentType),
            Some("application/json")
        );
        assert_eq!(parsed.headers.0.len(), 2, "unknown headers are dropped");
        Ok(())
    }

    #[test]
    fn rejects_malformed_request_lines() {
        for bad in [
            "GET /",
            "GET / HTTP/1.1 extra",
            "get / HTTP/1.1",
            "GET / FTP/1.0",
            "TOOLONGMETHOD / HTTP/1.1",
            " / HTTP/1.1",
        ] {
            assert_eq!(err(bad).map(|e| e.0), Some(400), "{bad}");
        }
        let long = format!("GET /{} HTTP/1.1", "a".repeat(MAX_REQUEST_LINE_BYTES));
        assert_eq!(err(&long), Some((400, "request line too long".into())));
    }

    #[test]
    fn rejects_bad_headers() {
        assert_eq!(
            err("GET / HTTP/1.1\r\nno colon"),
            Some((400, "malformed header".into()))
        );
        assert_eq!(
            err("GET / HTTP/1.1\r\n: v"),
            Some((400, "invalid header name".into()))
        );
        assert_eq!(
            err("GET / HTTP/1.1\r\nBad Name: v"),
            Some((400, "invalid header name".into()))
        );
        let long_name = format!(
            "GET / HTTP/1.1\r\n{}: v",
            "n".repeat(MAX_HEADER_NAME_BYTES + 1)
        );
        assert_eq!(err(&long_name), Some((400, "invalid header name".into())));
    }

    #[test]
    fn caps_header_count() {
        let mut text = String::from("GET / HTTP/1.1");
        for i in 0..MAX_HEADERS {
            text.push_str(&format!("\r\nX-{i}: v"));
        }
        assert!(head(&text).is_ok(), "exactly the limit is accepted");
        text.push_str("\r\nX-extra: v");
        assert_eq!(err(&text), Some((431, "too many headers".into())));
    }

    #[test]
    fn content_length_is_strict() {
        assert_eq!(
            err("POST / HTTP/1.1\r\nContent-Length: 1\r\ncontent-length: 1"),
            Some((400, "duplicate content-length".into()))
        );
        assert_eq!(
            err("POST / HTTP/1.1\r\nContent-Length: -1"),
            Some((400, "invalid content-length".into()))
        );
        assert_eq!(
            err("POST / HTTP/1.1\r\nContent-Length: 1e3"),
            Some((400, "invalid content-length".into()))
        );
    }

    #[test]
    fn transfer_encoding_is_chunked_only_and_never_with_a_length() -> Result<(), HttpError> {
        assert_eq!(
            head("POST / HTTP/1.1\r\nTransfer-Encoding: Chunked")?.framing,
            Framing::Chunked
        );
        for (text, why) in [
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: gzip, chunked",
                "unsupported transfer-encoding",
            ),
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
                "unsupported transfer-encoding",
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: 4\r\nTransfer-Encoding: chunked",
                "content-length with transfer-encoding",
            ),
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 4",
                "content-length with transfer-encoding",
            ),
        ] {
            assert_eq!(err(text), Some((400, why.into())), "{text}");
        }
        Ok(())
    }

    #[test]
    fn chunked_bodies_decode_across_extensions_and_trailers() -> Result<(), HttpError> {
        let raw = b"5;ext=1\r\nhello\r\n1\r\n \r\nA\r\nworld!!!!!\r\n0\r\nX-Trailer: v\r\n\r\n";
        let (body, used) = decode_chunked(raw)?.ok_or(HttpError::bad_request("incomplete"))?;
        assert_eq!(body, b"hello world!!!!!");
        assert_eq!(used, raw.len());
        // Every proper prefix is "need more", never an error and never a short body.
        for cut in 0..raw.len() {
            assert_eq!(decode_chunked(&raw[..cut])?, None, "prefix {cut}");
        }
        Ok(())
    }

    #[test]
    fn malformed_and_oversized_chunked_bodies_are_rejected() {
        let status = |raw: &[u8]| decode_chunked(raw).err().map(|e| e.status);
        assert_eq!(status(b"zz\r\nab\r\n0\r\n\r\n"), Some(400));
        assert_eq!(status(b"\r\n"), Some(400));
        assert_eq!(status(b"-1\r\n"), Some(400));
        assert_eq!(status(b"2\r\nabX\r\n0\r\n\r\n"), Some(400));
        assert_eq!(
            status(&b"f".repeat(300)),
            Some(400),
            "unterminated size line"
        );
        assert_eq!(
            status(b"ffffffffff\r\n"),
            Some(400),
            "size wider than 8 digits"
        );
        assert_eq!(
            status(format!("{:x}\r\n", MAX_BODY_BYTES + 1).as_bytes()),
            Some(413),
            "declared size over the body cap"
        );
        let many = b"1\r\na\r\n".repeat(MAX_BODY_BYTES + 1);
        assert_eq!(status(&many), Some(413), "total over the body cap");
    }

    #[test]
    fn head_terminator_is_found_across_chunk_boundaries() {
        let text = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nbody";
        assert_eq!(find_head_end(text, 0), Some(text.len() - 4));
        // Terminator split 2+2 across two reads: the resume offset must still see it.
        let first = b"GET / HTTP/1.1\r\n\r";
        let mut joined = first.to_vec();
        assert_eq!(find_head_end(&joined, 0), None);
        joined.extend_from_slice(b"\n");
        assert_eq!(
            find_head_end(&joined, first.len().saturating_sub(3)),
            Some(joined.len())
        );
        assert_eq!(find_head_end(b"abc", 10), None);
    }

    #[test]
    fn randomized_requests_and_chunks_never_panic() {
        let mut state = 0xfeed_face_dead_beef_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let alphabet = b"GET POST HEAD / HTTP/1.1\r\nHost: x Content-Length: 12 Transfer-Encoding: chunked Connection: close\x00\xff";
        let started = Instant::now();
        for _ in 0..2_000 {
            let len = (next() % 160) as usize;
            let raw: Vec<u8> = (0..len).map(|_| (next() & 0xff) as u8).collect();
            let _ = parse_head(&raw);
            let _ = decode_chunked(&raw);
            let text: Vec<u8> = (0..len)
                .map(|_| alphabet[(next() as usize) % alphabet.len()])
                .collect();
            let _ = parse_head(&text);
            let _ = decode_chunked(&text);
            // Valid chunk framing with random sizes and extensions.
            let body = format!(
                "{:x};ext={}\r\n{}\r\n0\r\n\r\n",
                (next() % 40) as usize,
                next() % 5,
                "a".repeat((next() % 40) as usize)
            );
            let _ = decode_chunked(body.as_bytes());
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "HTTP parser took {:?}",
            started.elapsed()
        );
    }
}
