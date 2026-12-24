//! Catalogs end to end: a real HTTP server on a loopback port serves a signed index and archives;
//! the client goes through the same fetch, hop-by-hop policy and hash checks the app uses.
//! Only the transport is faked: `LoopbackNet` resolves the made-up test hosts to public-looking
//! addresses (so the SSRF policy runs for real) and connects to the loopback listener instead.

use super::catalog::{
    CatalogSource, Trust, bundled, install_entry, load_catalog, public_key_hex, sha256_hex,
    sign_index,
};
use super::host::{NetClient, NetRequest, NetResponse};
use super::install::GitRunner;
use super::lock;
use super::semver::Version;
use super::zip;
use crate::test_dir::TestDir;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type Routes = Arc<Mutex<BTreeMap<String, (u16, Vec<(String, String)>, Vec<u8>)>>>;

/// A tiny HTTP/1.1 server: serves `routes` by request path and records the paths it saw.
struct Server {
    port: u16,
    routes: Routes,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|err| panic!("bind: {err}"));
        let port = listener.local_addr().map_or(0, |a| a.port());
        let _ = listener.set_nonblocking(true);
        let routes: Routes = Arc::default();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s, st) = (Arc::clone(&routes), Arc::clone(&seen), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !st.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                let path = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_owned();
                if let Ok(mut seen) = s.lock() {
                    seen.push(path.clone());
                }
                let route = r.lock().ok().and_then(|routes| routes.get(&path).cloned());
                let (status, headers, body) =
                    route.unwrap_or((404, Vec::new(), b"missing".to_vec()));
                let mut out = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (name, value) in headers {
                    out.push_str(&format!("{name}: {value}\r\n"));
                }
                out.push_str("\r\n");
                let _ = stream.write_all(out.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self {
            port,
            routes,
            seen,
            stop,
        }
    }

    fn route(&self, path: &str, status: u16, headers: &[(&str, &str)], body: Vec<u8>) {
        if let Ok(mut routes) = self.routes.lock() {
            routes.insert(
                path.to_owned(),
                (
                    status,
                    headers
                        .iter()
                        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                        .collect(),
                    body,
                ),
            );
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Resolves `*.test` to a public address, then talks plain HTTP to the loopback server.
#[derive(Debug)]
struct LoopbackNet {
    port: u16,
    private_hosts: Vec<String>,
}

impl NetClient for LoopbackNet {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        let ip = if self.private_hosts.iter().any(|h| h == host) {
            Ipv4Addr::new(10, 0, 0, 7)
        } else {
            Ipv4Addr::new(93, 184, 216, 34)
        };
        Ok(vec![SocketAddr::new(IpAddr::V4(ip), port)])
    }

    fn fetch_once(&self, request: &NetRequest) -> Result<NetResponse, String> {
        let path = request
            .url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|at| rest[at..].to_owned()))
            .unwrap_or_else(|| "/".into());
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|e| e.to_string())?;
        // One write: `write!` sends pieces, and the server may answer and close between them.
        let head = format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            request.host
        );
        stream
            .write_all(head.as_bytes())
            .map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("no header end")?;
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or("no status")?;
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned()))
            .collect();
        let mut body = raw[split + 4..].to_vec();
        let truncated = body.len() as u64 > request.max_bytes;
        body.truncate(usize::try_from(request.max_bytes).unwrap_or(usize::MAX));
        Ok(NetResponse {
            status,
            headers,
            body,
            truncated,
        })
    }
}

struct NoGit;

impl GitRunner for NoGit {
    fn clone_shallow(&self, _: &str, _: Option<&str>, _: &Path) -> Result<String, String> {
        Err("git is not available in this test".into())
    }
    fn remote_commit(&self, _: &str, _: Option<&str>) -> Result<String, String> {
        Err("git is not available in this test".into())
    }
}

fn plugin_zip(dir: &Path, id: &str, version: &str) -> Vec<u8> {
    let root = dir.join(format!("src-{id}-{version}"));
    assert!(std::fs::create_dir_all(&root).is_ok());
    let manifest = json!({"manifestVersion": 2, "id": id, "name": "Hello", "version": version,
        "execution": "declarative", "engines": {"lumen": ">=0.1.0"}});
    assert!(std::fs::write(root.join("lumen-plugin.json"), manifest.to_string()).is_ok());
    let out = dir.join(format!("{id}-{version}.zip"));
    assert!(zip::create(&root, &["lumen-plugin.json".to_owned()], &out).is_ok());
    std::fs::read(out).unwrap_or_default()
}

struct World {
    dir: TestDir,
    server: Server,
    net: LoopbackNet,
    seed: [u8; 32],
}

fn world(tag: &str) -> World {
    let server = Server::start();
    let net = LoopbackNet {
        port: server.port,
        private_hosts: vec!["intranet.test".into()],
    };
    World {
        dir: TestDir::new(tag),
        server,
        net,
        seed: [9; 32],
    }
}

impl World {
    fn publish(&self, index: &Value) {
        let signed = sign_index(index, self.seed).unwrap_or_default();
        self.server
            .route("/index.json", 200, &[], signed.to_string().into_bytes());
    }

    fn source(&self, pinned: bool) -> CatalogSource {
        CatalogSource {
            name: "Test".into(),
            location: "https://catalog.test/index.json".into(),
            key: pinned.then(|| public_key_hex(self.seed)),
        }
    }
}

fn index(zip_bytes: &[u8], url: &str) -> Value {
    json!({"catalogVersion": 1, "id": "t", "name": "Test catalog", "plugins": [{
        "id": "hello", "name": "Hello", "version": "1.0.0", "description": "Says hi",
        "source": {"kind": "archive", "url": url, "sha256": sha256_hex(zip_bytes)}
    }]})
}

fn lumen() -> Version {
    Version::new(0, 1, 0)
}

#[test]
fn a_pinned_key_rejects_an_unsigned_or_forged_index() {
    let w = world("catalog-forged");
    let bytes = plugin_zip(&w.dir, "hello", "1.0.0");
    w.server.route(
        "/index.json",
        200,
        &[],
        index(&bytes, "https://dl.test/hello.zip")
            .to_string()
            .into_bytes(),
    );
    assert!(
        load_catalog(&w.net, &w.source(true)).is_err(),
        "unsigned but a key is pinned"
    );
    assert_eq!(
        load_catalog(&w.net, &w.source(false)).map(|c| c.trust),
        Ok(Trust::Unsigned)
    );
    let forged =
        sign_index(&index(&bytes, "https://dl.test/hello.zip"), [1; 32]).unwrap_or_default();
    w.server
        .route("/index.json", 200, &[], forged.to_string().into_bytes());
    assert!(
        load_catalog(&w.net, &w.source(true)).is_err(),
        "signed by another key"
    );
}

#[test]
fn redirects_are_followed_but_every_hop_is_vetted() {
    let w = world("catalog-redirect");
    let bytes = plugin_zip(&w.dir, "hello", "1.0.0");
    w.server.route("/hello.zip", 200, &[], bytes.clone());
    w.server.route(
        "/moved.zip",
        302,
        &[("Location", "https://dl.test/hello.zip")],
        Vec::new(),
    );
    w.publish(&index(&bytes, "https://dl.test/moved.zip"));
    let data = w.dir.join("data");
    let Ok(catalog) = load_catalog(&w.net, &w.source(true)) else {
        panic!("load")
    };
    assert!(install_entry(&data, &w.net, &NoGit, &lumen(), &catalog, "hello").is_ok());
    // A hop to plain http, or to a host that resolves to a private address, is refused.
    for (to, why) in [
        ("http://dl.test/hello.zip", "http"),
        ("https://intranet.test/hello.zip", "private"),
    ] {
        w.server
            .route("/moved.zip", 302, &[("Location", to)], Vec::new());
        let data = w.dir.join(format!("data-{why}"));
        let err = install_entry(&data, &w.net, &NoGit, &lumen(), &catalog, "hello");
        assert!(err.is_err(), "{why}");
        assert!(lock::load(&data).is_empty(), "{why}");
    }
    assert!(
        !w.server.seen().iter().any(|p| p == "/intranet"),
        "no request reached the private host"
    );
}

/// Installing what ships with Lumen touches neither the network nor git.
#[derive(Debug)]
struct Offline;

impl NetClient for Offline {
    fn resolve(&self, _: &str, _: u16) -> Result<Vec<SocketAddr>, String> {
        Err("offline".to_owned())
    }

    fn fetch_once(&self, _: &NetRequest) -> Result<NetResponse, String> {
        Err("offline".to_owned())
    }
}

impl GitRunner for Offline {
    fn clone_shallow(&self, _: &str, _: Option<&str>, _: &Path) -> Result<String, String> {
        Err("offline".to_owned())
    }

    fn remote_commit(&self, _: &str, _: Option<&str>) -> Result<String, String> {
        Err("offline".to_owned())
    }
}

#[test]
fn every_bundled_plugin_installs_offline_and_validates() {
    let dir = TestDir::new("bundled");
    let catalog = bundled();
    assert_eq!(catalog.entries.len(), 2);
    assert_eq!(catalog.trust.label(), "bundled");
    for entry in &catalog.entries {
        let done = install_entry(
            &dir,
            &Offline,
            &Offline,
            &Version::new(0, 1, 0),
            &catalog,
            &entry.id,
        );
        assert!(done.is_ok(), "{}: {:?}", entry.id, done.err());
        assert!(dir.join("plugins").join(&entry.id).is_dir());
    }
    let left: Vec<String> = std::fs::read_dir(dir.join("plugins"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| item.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
