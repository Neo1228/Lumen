//! Shared test helpers: bounded polling and RAII scratch directories.
//!
//! Compiled for this crate's own tests and, through the additive `test-support` feature, for
//! every crate that dev-depends on `lumen-core` with it. No production build enables it.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Upper bound for every wait in a test. A passing run returns at the first success, so the
/// ceiling only costs time when something is really stuck.
pub const CEILING: Duration = Duration::from_secs(60);

/// Poll `cond` every 5 ms and return at the first success; fail with `what` after [`CEILING`].
pub fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let end = Instant::now() + CEILING;
    while !cond() {
        assert!(
            Instant::now() < end,
            "timed out after {CEILING:?} waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether `pid` names a live process (`kill -0`; zombies count as alive).
#[cfg(unix)]
pub fn is_pid_alive(pid: u32) -> bool {
    use std::process::{Command, Stdio};
    if pid == 0 || i32::try_from(pid).is_err() {
        return false;
    }
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Directory under the system temp dir, removed when the guard drops (also on panic).
#[derive(Debug)]
pub struct TestDir(PathBuf);

impl Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TestDir {
    /// Fresh empty directory `<prefix>-<label>-<pid>-<n>` under the system temp dir.
    #[must_use]
    pub fn with_prefix(prefix: &str, label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{label}-{}-{sequence}-{stamp}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            std::fs::create_dir_all(&dir).is_ok(),
            "create temp dir {}",
            dir.display()
        );
        Self(dir)
    }

    /// Fresh empty directory under the system temp dir.
    #[must_use]
    pub fn new(label: &str) -> Self {
        Self::with_prefix("lumen-test", label)
    }

    /// Resolve symlinks (macOS `TMPDIR` is `/var/...` -> `/private/var/...`) so a workspace
    /// root comparison sees one spelling. The guard still removes the directory.
    #[must_use]
    pub fn canonical(mut self) -> Self {
        if let Ok(path) = lumen_common::paths::canonicalize(&self.0) {
            self.0 = path;
        }
        self
    }
}

/// Fresh empty directory under the system temp dir, removed on drop.
#[must_use]
pub fn temp_dir(label: &str) -> TestDir {
    TestDir::new(label)
}

/// Like [`temp_dir`] with a short path: a unix socket path must stay under 104 bytes on macOS.
#[must_use]
pub fn short_temp_dir() -> TestDir {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = Path::new("/tmp").join(format!("hlts-{}-{sequence}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        std::fs::create_dir_all(&dir).is_ok(),
        "create short temp dir {}",
        dir.display()
    );
    TestDir(dir)
}

/// Read one whole HTTP request: the head, then the `Content-Length` body bytes.
///
/// A fake server must consume all of it before answering and closing. Closing
/// with unread bytes resets the connection on Windows (error 10054), and a
/// client still writing sees a broken pipe. Stops early at EOF or a read error
/// and returns what arrived.
#[must_use]
pub fn read_http_request(stream: &mut impl std::io::Read) -> Vec<u8> {
    let mut request = Vec::new();
    let mut chunk = [0_u8; 4096];
    while !is_whole_http_request(&request) {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    request
}

fn is_whole_http_request(request: &[u8]) -> bool {
    let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let length = String::from_utf8_lossy(&request[..end])
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    request.len() >= end + 4 + length
}
