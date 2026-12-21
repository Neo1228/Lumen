//! Test support, compiled for this crate's tests and (feature `test-support`) for dependants:
//! archive builders and a tiny scriptable HTTP server that stands in for a release host.

#![allow(clippy::expect_used, clippy::cast_possible_truncation)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder};

/// One entry of a test archive: `(path, body or link target, kind, mode)`.
pub struct Entry<'a>(pub &'a str, pub &'a [u8], pub u8, pub u32);

fn octal_field(value: u64, width: usize) -> Vec<u8> {
    let mut text = format!("{value:0width$o}", width = width - 1).into_bytes();
    text.push(0);
    text
}

/// A `.tar.gz` holding `entries` (kind `b'0'` file, `b'5'` dir, `b'2'` symlink).
pub fn tar_gz(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut tar = Vec::new();
    for Entry(name, body, kind, mode) in entries {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(&octal_field(u64::from(*mode), 8));
        let size = if *kind == b'0' { body.len() as u64 } else { 0 };
        header[124..136].copy_from_slice(&octal_field(size, 12));
        header[156] = *kind;
        if *kind == b'2' {
            header[157..157 + body.len()].copy_from_slice(body);
        }
        header[257..263].copy_from_slice(b"ustar\0");
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        tar.extend_from_slice(&header);
        if *kind == b'0' {
            tar.extend_from_slice(body);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
    }
    tar.extend_from_slice(&[0u8; 1024]);
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    let _ = gz.write_all(&tar);
    gz.finish().unwrap_or_default()
}

/// A `.zip` with `(name, body, deflate)` entries.
pub fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, body, deflate) in entries {
        let offset = out.len() as u32;
        let data = if *deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
            let _ = enc.write_all(body);
            enc.finish().unwrap_or_default()
        } else {
            body.to_vec()
        };
        let method: u16 = if *deflate { 8 } else { 0 };
        let mut local = vec![0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0];
        local.extend_from_slice(&method.to_le_bytes());
        local.extend_from_slice(&[0; 8]);
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(body.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&[0, 0]);
        local.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&local);
        out.extend_from_slice(&data);
        let mut entry = vec![0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0];
        entry.extend_from_slice(&method.to_le_bytes());
        entry.extend_from_slice(&[0; 8]);
        entry.extend_from_slice(&(data.len() as u32).to_le_bytes());
        entry.extend_from_slice(&(body.len() as u32).to_le_bytes());
        entry.extend_from_slice(&(name.len() as u16).to_le_bytes());
        entry.extend_from_slice(&[0; 8]);
        entry.extend_from_slice(&(0o100_755u32 << 16).to_le_bytes());
        entry.extend_from_slice(&offset.to_le_bytes());
        entry.extend_from_slice(name.as_bytes());
        central.extend_from_slice(&entry);
    }
    let dir_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&dir_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// What the fake server answers for one path.
#[derive(Clone, Debug)]
pub enum Route {
    /// 200 with a body; honours `Range: bytes=N-`.
    Body(Vec<u8>),
    /// Redirect with the given status to a URL.
    Redirect(u16, String),
    /// A bare status line.
    Status(u16),
    /// Announces the whole body but closes after `cut` bytes on the first request only.
    CutOnce(Vec<u8>, usize),
}

/// A request the fake server saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub path: String,
    pub range: Option<String>,
    pub body: String,
}

/// A loopback HTTP/1.1 server with scripted routes, for hermetic tests. Stops on drop.
pub struct FakeServer {
    addr: SocketAddr,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeServer {
    /// Bind a loopback port and start serving.
    #[must_use]
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("addr");
        let routes: Arc<Mutex<HashMap<String, Route>>> = Arc::default();
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s, st) = (routes.clone(), seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !st.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (r, s) = (r.clone(), s.clone());
                        std::thread::spawn(move || serve(stream, &r, &s));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        });
        Self {
            addr,
            routes,
            seen,
            stop,
        }
    }

    /// Serve `route` at `path`.
    pub fn set(&self, path: &str, route: Route) {
        lock(&self.routes).insert(path.to_owned(), route);
    }

    /// Serve `text` at `path`.
    pub fn text(&self, path: &str, text: &str) {
        self.set(path, Route::Body(text.as_bytes().to_vec()));
    }

    /// Absolute URL of `path`.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// The `host:port` the server listens on.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Requests seen so far, oldest first.
    #[must_use]
    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn serve(mut stream: TcpStream, routes: &Mutex<HashMap<String, Route>>, seen: &Mutex<Vec<Seen>>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..header_end]).into_owned();
    let mut lines = head.lines();
    let request = lines.next().unwrap_or("");
    let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let mut range = None;
    let mut length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "range" => range = Some(value.trim().to_owned()),
                "content-length" => length = value.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    while data.len() < header_end + length {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    }
    let body = String::from_utf8_lossy(&data[header_end.min(data.len())..]).into_owned();
    lock(seen).push(Seen {
        path: path.clone(),
        range: range.clone(),
        body,
    });
    let route = {
        let mut routes = lock(routes);
        let route = routes.get(&path).cloned();
        if let Some(Route::CutOnce(bytes, _)) = &route {
            routes.insert(path.clone(), Route::Body(bytes.clone()));
        }
        route
    };
    let _ = match route {
        None => stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        Some(Route::Status(code)) => stream.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()),
        Some(Route::Redirect(code, to)) => stream.write_all(format!("HTTP/1.1 {code} Moved\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()),
        Some(Route::CutOnce(bytes, cut)) => {
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
            stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&bytes[..cut.min(bytes.len())]))
        }
        Some(Route::Body(bytes)) => {
            let start = range
                .as_deref()
                .and_then(|r| r.strip_prefix("bytes="))
                .and_then(|r| r.split('-').next())
                .and_then(|n| n.parse::<usize>().ok());
            match start {
                Some(start) if start >= bytes.len() => stream.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                Some(start) => {
                    let part = &bytes[start..];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len() - 1,
                        bytes.len(),
                        part.len()
                    );
                    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(part))
                }
                None => {
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
                    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&bytes))
                }
            }
        }
    };
    let _ = stream.flush();
}
