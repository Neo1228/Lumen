//! A loopback listener that records the first TLS message a client sends (the `ClientHello`)
//! and then closes the connection.

use std::io::Read;
use std::net::{TcpListener, TcpStream};

use super::CEILING;

/// Code point of TLS 1.3 in the `supported_versions` extension.
pub const TLS13: u16 = 0x0304;
/// Code point of TLS 1.2.
pub const TLS12: u16 = 0x0303;

/// What a client offered in its first message.
#[derive(Debug, Default)]
pub struct ClientHello {
    /// The fixed version field (TLS 1.2 for every TLS 1.3 client).
    pub legacy_version: u16,
    /// The `supported_versions` extension; empty when the client did not send it.
    pub versions: Vec<u16>,
    pub cipher_suites: Vec<u16>,
    /// Key exchange groups, in order of preference.
    pub groups: Vec<u16>,
    /// Groups for which a key share was already sent.
    pub key_shares: Vec<u16>,
}

impl ClientHello {
    #[must_use]
    pub fn offers(&self, version: u16) -> bool {
        self.versions.contains(&version)
    }
}

/// Listen on loopback, let `connect` dial the port, and return what arrived first.
/// The connection is closed after the message, so `connect` sees a failed handshake.
///
/// # Errors
///
/// When the listener cannot start, nothing connects, or the bytes are not a `ClientHello`.
pub fn capture_client_hello(connect: impl FnOnce(u16)) -> Result<ClientHello, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().map_err(|err| err.to_string())?;
        read_client_hello(&mut stream)
    });
    connect(port);
    // Unblocks `accept` when the client never dialled; an empty connection is not a hello.
    drop(TcpStream::connect(("127.0.0.1", port)));
    server
        .join()
        .unwrap_or_else(|_| Err("listener thread died".into()))
}

/// Read handshake records from `stream` until the first message is complete, and parse it.
///
/// # Errors
///
/// When the stream ends early or holds something other than a `ClientHello`.
pub fn read_client_hello(stream: &mut TcpStream) -> Result<ClientHello, String> {
    stream
        .set_read_timeout(Some(CEILING))
        .map_err(|err| err.to_string())?;
    let mut message = Vec::new();
    loop {
        let mut header = [0u8; 5];
        stream
            .read_exact(&mut header)
            .map_err(|err| format!("no TLS record: {err}"))?;
        if header[0] != 22 {
            return Err(format!("not a handshake record: {header:?}"));
        }
        let mut body = vec![0u8; usize::from(u16::from_be_bytes([header[3], header[4]]))];
        stream
            .read_exact(&mut body)
            .map_err(|err| format!("short TLS record: {err}"))?;
        message.extend_from_slice(&body);
        let Some(&[kind, a, b, c]) = message.first_chunk::<4>() else {
            continue;
        };
        if kind != 1 {
            return Err("first handshake message is not a ClientHello".into());
        }
        let length = u32::from_be_bytes([0, a, b, c]) as usize;
        if let Some(hello) = message.get(4..4 + length) {
            return parse(hello).ok_or_else(|| "truncated ClientHello".into());
        }
    }
}

/// Bytes not yet parsed.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(count)?;
        self.0 = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<usize> {
        self.take(1).map(|b| usize::from(b[0]))
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    /// A vector with a two byte length.
    fn block(&mut self) -> Option<Cursor<'a>> {
        let length = usize::from(self.u16()?);
        self.take(length).map(Cursor)
    }
}

fn words(bytes: &[u8]) -> Vec<u16> {
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs.iter().map(|b| u16::from_be_bytes(*b)).collect()
}

fn parse(body: &[u8]) -> Option<ClientHello> {
    let mut rest = Cursor(body);
    let mut hello = ClientHello {
        legacy_version: rest.u16()?,
        ..ClientHello::default()
    };
    rest.take(32)?;
    let session = rest.u8()?;
    rest.take(session)?;
    hello.cipher_suites = words(rest.block()?.0);
    let compression = rest.u8()?;
    rest.take(compression)?;
    let mut extensions = rest.block()?;
    while !extensions.0.is_empty() {
        let kind = extensions.u16()?;
        let mut data = extensions.block()?;
        match kind {
            10 => hello.groups = words(data.block()?.0),
            43 => {
                let length = data.u8()?;
                hello.versions = words(data.take(length)?);
            }
            51 => {
                let mut shares = data.block()?;
                while !shares.0.is_empty() {
                    hello.key_shares.push(shares.u16()?);
                    shares.block()?;
                }
            }
            _ => {}
        }
    }
    Some(hello)
}
