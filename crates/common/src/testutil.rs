//! Shared test helpers: bounded polling, RAII scratch directories, whole-request reads and
//! hermetic git repositories.
//!
//! Compiled for this crate's own tests and, through the additive `test-support` feature, for
//! every crate that dev-depends on `lumen-common` or `lumen-core` with it. No production build enables it.

pub mod http;
pub mod proxy;
pub mod tls_hello;

use std::io::Write as _;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A `ureq` agent for loopback servers: direct, with the program's TLS setup.
#[must_use]
pub fn http_agent() -> ureq::Agent {
    let builder = ureq::Agent::config_builder();
    crate::net_tls::agent(crate::net_proxy::direct(builder).build())
}

/// Upper bound for every wait in a test. A passing run returns at the first success, so the
/// ceiling only costs time when something is really stuck.
pub const CEILING: Duration = Duration::from_secs(60);

/// The most memory this process has held at once, in bytes.
#[must_use]
pub fn peak_memory() -> u64 {
    #[cfg(target_os = "macos")]
    let peak = nix::sys::resource::getrusage(nix::sys::resource::UsageWho::RUSAGE_SELF)
        .map_or(0, |usage| usage.max_rss().cast_unsigned());
    #[cfg(target_os = "linux")]
    let peak = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status
                .lines()
                .find_map(|line| line.strip_prefix("VmHWM:"))?;
            line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()
        })
        .map_or(0, |kib| kib * 1024);
    #[cfg(windows)]
    let peak = win32job::utils::get_process_memory_info(win32job::utils::get_current_process())
        .map_or(0, |used| used.peak_pagefile_usage as u64);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    let peak = 1;
    assert_ne!(peak, 0, "the memory of this process is unknown");
    peak
}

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

/// Run `git args` in `dir`, isolated from the developer's git configuration, and return its
/// stdout. A `-c` pair at the start of `args` overrides the isolated settings. Fails the test when git fails.
#[allow(
    clippy::must_use_candidate,
    reason = "most callers run git for its effect"
)]
pub fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = crate::proc::command("git");
    // A suite run from a git hook must not reach the repository the hook is for.
    crate::proc::clear_location_env(&mut command);
    let output = command
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@lumen.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        // These win over the settings above.
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output();
    let (ok, stdout, stderr) = match output {
        Ok(out) => (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ),
        Err(err) => (false, String::new(), err.to_string()),
    };
    assert!(ok, "git {args:?} failed in {}: {stderr}", dir.display());
    stdout
}

/// `git init` on branch `main` in `dir`, with the identity and line-ending settings written to
/// the repository so that code under test, which runs its own `git`, sees them too.
pub fn init_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    // Appended to the file rather than set with one `git config` process per key: tests make
    // hundreds of repositories, and starting a process is slow on Windows.
    let config = dir.join(".git").join("config");
    let appended = std::fs::OpenOptions::new()
        .append(true)
        .open(&config)
        .and_then(|mut file| {
            file.write_all(
                b"[user]\n\tname = Test\n\temail = test@lumen.invalid\n\
                  [commit]\n\tgpgsign = false\n[tag]\n\tgpgsign = false\n\
                  [core]\n\tautocrlf = false\n\tfsmonitor = false\n",
            )
        });
    assert!(appended.is_ok(), "{}: {appended:?}", config.display());
}

/// Whether `pid` names a live process (`kill -0`; zombies count as alive).
#[cfg(unix)]
#[must_use]
pub fn is_pid_alive(pid: u32) -> bool {
    use std::process::Stdio;
    if pid == 0 || i32::try_from(pid).is_err() {
        return false;
    }
    crate::proc::command("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Directory under the system temp dir, removed when the last clone of its guard drops (also on
/// panic). The last guard of all also removes the folders product code made for this process
/// ([`crate::scratch`]).
#[derive(Clone, Debug)]
pub struct TestDir {
    path: PathBuf,
    _owned: Arc<Owned>,
}

/// What the clones of a [`TestDir`] remove together.
#[derive(Debug)]
struct Owned {
    path: PathBuf,
    _folders: crate::scratch::ProcessFolders,
}

impl Drop for Owned {
    fn drop(&mut self) {
        // A thread of the test that still writes can make one removal fail.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.path).is_ok() || !self.path.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

static LIVE: Mutex<Vec<Weak<Owned>>> = Mutex::new(Vec::new());

/// The live [`TestDir`] that `path` lies in. Code under test that keeps writing until it is
/// dropped holds this, so that the folder is removed after it, whatever order the test drops in.
#[must_use]
pub fn holding(path: &Path) -> Option<TestDir> {
    let live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    live.iter().filter_map(Weak::upgrade).find_map(|owned| {
        let inside = path.starts_with(&owned.path)
            || crate::paths::canonicalize(&owned.path).is_ok_and(|real| path.starts_with(real));
        inside.then(|| TestDir {
            path: owned.path.clone(),
            _owned: owned,
        })
    })
}

impl Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

/// A `sh` command that waits for `condition` (a `test` expression such as `[ -f release ]`), for
/// stand-in programs. It gives up, failing the script, once the folder it runs in is gone or
/// after twice [`CEILING`], so a test that dies without releasing it leaves nothing behind.
#[must_use]
pub fn sh_wait_until(condition: &str) -> String {
    let polls = CEILING.as_secs() * 2 * 20;
    format!(
        "polls=0; until {condition}; do [ -d \"$PWD\" ] && [ $((polls=polls+1)) -le {polls} ] \
         || exit 1; sleep 0.05; done"
    )
}

impl TestDir {
    /// Take over an existing directory.
    fn own(path: PathBuf) -> Self {
        // A store that breaks in it is this test's, not that of another test's state.
        crate::store_file::claim_data_folder(&path);
        let owned = Arc::new(Owned {
            path: path.clone(),
            _folders: crate::scratch::ProcessFolders::hold(),
        });
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        live.retain(|other| other.strong_count() > 0);
        live.push(Arc::downgrade(&owned));
        Self {
            path,
            _owned: owned,
        }
    }

    /// The directory, for call sites that want an explicit `&Path`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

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
        Self::own(dir)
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
        if let Ok(path) = crate::paths::canonicalize(&self.path) {
            crate::store_file::claim_data_folder(&path);
            self.path = path;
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
/// It lies in the temp dir. On Unix it lies in `/tmp` instead when that path is too long or inside
/// a repository, whose branch and changes a workspace in it would show.
#[must_use]
pub fn short_temp_dir() -> TestDir {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut base = std::env::temp_dir();
    let in_repository = || base.ancestors().any(|dir| dir.join(".git").exists());
    if cfg!(unix) && (base.as_os_str().len() > 46 || in_repository()) {
        base = PathBuf::from("/tmp");
    }
    let dir = base.join(format!("hlts-{}-{sequence}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        std::fs::create_dir_all(&dir).is_ok(),
        "create short temp dir {}",
        dir.display()
    );
    TestDir::own(dir)
}

/// Write `body` to `path` and make it executable.
#[cfg(unix)]
pub fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let written = std::fs::write(path, body)
        .and_then(|()| std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)));
    assert!(
        written.is_ok(),
        "write script {}: {written:?}",
        path.display()
    );
}

pub use crate::base64::encode as base64;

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

/// For a test that needs variables in the process environment: runs `test` of `module` (pass
/// `module_path!()`) again with `env` added. True in the parent, once that child passed; false in
/// the child, which then does the work.
///
/// # Panics
/// The child cannot be run, or its test fails.
#[must_use]
#[allow(clippy::expect_used, reason = "a failed expect is a failed test")]
pub fn rerun_with_env(module: &str, test: &str, env: &[(&str, &std::ffi::OsStr)]) -> bool {
    const RERUN: &str = "LUMEN_TEST_RERUN";
    if crate::proc::login_env::var_os(RERUN).is_some() {
        return false;
    }
    // A test at the root of an integration test binary has no module in front of its name.
    let name = module.split_once("::").map_or_else(
        || test.to_owned(),
        |(_, module)| format!("{module}::{test}"),
    );
    let mut child = crate::proc::command(std::env::current_exe().expect("test binary"));
    child
        .args([name.as_str(), "--exact"])
        .env(RERUN, "1")
        .envs(env.iter().copied());
    let out = child.output().expect("run the test binary");
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && report.contains("1 passed"),
        "{report}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    true
}

/// Check that a store that lives at `path` tells its own writes from those of others while a tool
/// call runs. `store` makes it save something new each time it is called.
///
/// # Panics
/// When a write of the store is taken for a change, or hides one that was there before it.
pub fn assert_store_hides_no_change(path: &Path, mut store: impl FnMut()) {
    use crate::guarded::{Content, Watched};
    store();
    let watched = Watched::new(path);
    let first = watched.known();
    store();
    let own = Content::of(path);
    assert_ne!(first, own, "the store saved nothing new");
    assert_eq!(watched.changed(), None, "its own write");
    let planted = [own.bytes.as_deref().unwrap_or_default(), b"\n"].concat();
    assert!(std::fs::write(path, planted).is_ok());
    store();
    assert!(watched.changed().is_some(), "a change below its own write");
    assert_eq!(watched.known(), own);
}
