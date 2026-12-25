//! Loopback HTTP servers for tests. [`Fake`] is scriptable: routes match on method and a path substring, replies
//! are served in order (the last one repeats), and every request is recorded. `{BASE}` in a reply body
//! becomes the server's own base URL. [`serve_replies`] plays canned replies in order.

#![allow(
    clippy::expect_used,
    reason = "test support: a server that cannot start must fail the test"
)]

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{CEILING, read_http_request};

/// One scripted response.
#[derive(Clone, Debug)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Resp {
    #[must_use]
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
        }
    }

    #[must_use]
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// A route: `method` plus a substring of the request target.
#[derive(Debug)]
pub struct Route {
    method: &'static str,
    needle: String,
    replies: Vec<Resp>,
    next: usize,
}

impl Route {
    #[must_use]
    pub fn new(method: &'static str, needle: &str, replies: Vec<Resp>) -> Self {
        Self {
            method,
            needle: needle.into(),
            replies,
            next: 0,
        }
    }
}

/// A request the server saw.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// The running server; dropping it stops the accept loop.
#[derive(Debug)]
pub struct Fake {
    pub base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fake {
    #[must_use]
    pub fn start(routes: Vec<Route>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let addr = listener.local_addr().expect("fake server addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let routes = Arc::new(Mutex::new(routes));
        let thread = {
            let (seen, stop) = (Arc::clone(&seen), Arc::clone(&stop));
            let base = format!("http://{addr}");
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    serve(stream, &base, &routes, &seen);
                }
            })
        };
        Self {
            base: format!("http://{addr}"),
            seen,
            stop,
            thread: Some(thread),
        }
    }

    #[must_use]
    pub fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(stream: TcpStream, base: &str, routes: &Mutex<Vec<Route>>, seen: &Mutex<Vec<Seen>>) {
    let mut stream = stream;
    let request = read_http_request(&mut stream);
    let (head, body) = split_http_request(&request);
    let mut lines = head.lines();
    let mut parts = lines.next().unwrap_or_default().split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();
    if method.is_empty() {
        return;
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let record = Seen {
        method: method.clone(),
        target: target.clone(),
        headers,
        body: String::from_utf8_lossy(body).into_owned(),
    };
    if let Ok(mut seen) = seen.lock() {
        seen.push(record);
    }
    let reply = routes.lock().ok().and_then(|mut routes| {
        let route = routes
            .iter_mut()
            .find(|r| r.method == method && target.contains(&r.needle))?;
        let index = route.next.min(route.replies.len().saturating_sub(1));
        route.next += 1;
        route.replies.get(index).cloned()
    });
    let mut reply = reply.unwrap_or_else(|| Resp::json(599, r#"{"message":"no route"}"#));
    reply.body = reply.body.replace("{BASE}", base);
    let mut out = format!("HTTP/1.1 {} X\r\n", reply.status);
    for (name, value) in &reply.headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        reply.body.len(),
        reply.body
    ));
    let _ = stream.write_all(out.as_bytes());
}

/// Split a request read by [`read_http_request`] into its head (without the blank line) and body.
#[must_use]
pub fn split_http_request(request: &[u8]) -> (String, &[u8]) {
    let end = request.windows(4).position(|w| w == b"\r\n\r\n");
    let (head, body) = match end {
        Some(end) => (&request[..end], &request[end + 4..]),
        None => (request, &[][..]),
    };
    (String::from_utf8_lossy(head).into_owned(), body)
}

/// A complete `HTTP/1.1` reply that closes the connection. `status` is the status line after the
/// version (`200 OK`); `headers` are sent after `Content-Type`.
#[must_use]
pub fn http_reply(
    status: &str,
    content_type: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> String {
    let extra: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Answer one connection per reply, in order, then stop. `on_request` gets each whole request
/// before its reply is written. Returns the base URL.
#[must_use]
pub fn serve_replies(
    replies: Vec<String>,
    mut on_request: impl FnMut(Vec<u8>) + Send + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
    let addr = listener.local_addr().expect("fake server addr");
    std::thread::spawn(move || {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let _ = stream.set_read_timeout(Some(CEILING));
            on_request(read_http_request(&mut stream));
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{addr}")
}
