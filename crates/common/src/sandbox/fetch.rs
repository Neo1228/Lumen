//! Downloading the dependencies of a project for the tools that only read it.
//!
//! The package caches of Cargo and Go hold sources that every later build of the person compiles
//! and runs without looking at them again. So a language server, which runs build scripts of the
//! project, must not write them. Instead Lumen runs the package manager's own download as a step
//! for itself. Only there the cache is writable, and there nothing runs that the project chooses:
//!
//! * the environment is a short list of variables, and `PATH` has no folder of the project;
//! * Cargo starts in the root folder, so it reads neither `.cargo/config.toml` nor
//!   `rust-toolchain.toml` of the project or the folders above it, and fetches from git with its
//!   own library, which runs no hook and refuses a submodule that names a command. The one
//!   `git gc --auto` Cargo starts afterwards does nothing: its settings say so;
//! * Go takes no other toolchain, no flags, no version control programs and no settings file;
//!   modules come from a proxy only.
//!
//! A project that needs any of these is not fetched; the person is told the command instead.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use super::tools::{Kind, confined_as};
use super::{Level, RefusedWrite, Tools, refused_writes};
use crate::proc::{CaptureLimits, WaitOutcome};

/// The longest a download may take.
const TIME: Duration = Duration::from_mins(10);

/// The longest the look whether anything is missing may take.
const LOOK: Duration = Duration::from_mins(1);

const LIMITS: CaptureLimits = CaptureLimits {
    timeout: TIME,
    max_bytes: 64 * 1024,
    grace: Duration::from_millis(500),
    timeout_grace: Duration::from_millis(500),
};

/// The modules of Go come from here when the person names no proxy.
const GO_PROXY: &str = "https://proxy.golang.org";

/// All that these programs get of the environment. What they take orders from (`CARGO_*`,
/// `RUSTC*`, `RUSTUP_TOOLCHAIN`, `GO*`, `GIT_*`) is missing on purpose.
const KEPT: [&str; 30] = [
    "ALL_PROXY",
    "APPDATA",
    "COMSPEC",
    "HOME",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "LANG",
    "LC_ALL",
    "LOCALAPPDATA",
    "LOGNAME",
    "NO_PROXY",
    "PATHEXT",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "RUSTUP_HOME",
    "SDKROOT",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "USER",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
    "DEVELOPER_DIR",
    "TZ",
    "XDG_RUNTIME_DIR",
];

/// What a project's dependencies are fetched with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Cargo,
    Go,
}

impl Manager {
    /// The one the server or tool `name` relies on.
    fn of(name: &str) -> Option<Self> {
        let name = name.trim_end_matches(".exe");
        [Self::Cargo, Self::Go]
            .into_iter()
            .find(|manager| manager.serves().contains(&name))
    }

    /// The programs that rely on it. A lock file the person lets one of them write is open to
    /// the download too.
    const fn serves(self) -> &'static [&'static str] {
        match self {
            Self::Cargo => &["cargo", "rust-analyzer"],
            Self::Go => &["gopls"],
        }
    }

    const fn program(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Go => "go",
        }
    }

    /// What a person runs in a terminal instead.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            Self::Cargo => "cargo fetch",
            Self::Go => "go mod download",
        }
    }

    const fn manifest(self) -> &'static str {
        match self {
            Self::Cargo => "Cargo.toml",
            Self::Go => "go.mod",
        }
    }

    /// The files that say what is needed.
    const fn files(self) -> &'static [&'static str] {
        match self {
            Self::Cargo => &["Cargo.toml", "Cargo.lock"],
            Self::Go => &["go.mod", "go.sum", "go.work", "go.work.sum"],
        }
    }
}

/// The dependencies of one folder, as its files name them now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    pub manager: Manager,
    /// The folder of the manifest, inside the workspace.
    pub folder: PathBuf,
    /// The workspace, with links resolved.
    workspace: PathBuf,
    /// Time and size of the files that say what is needed.
    stamp: Vec<(PathBuf, SystemTime, u64)>,
}

impl Fetch {
    /// The same with the files as they are now.
    #[must_use]
    pub fn now(mut self) -> Self {
        let folders = self.folder.ancestors();
        let inside = folders.take_while(|folder| folder.starts_with(&self.workspace));
        self.stamp = inside
            .flat_map(|folder| self.manager.files().iter().map(|name| folder.join(name)))
            .filter_map(|file| {
                let about = std::fs::metadata(&file).ok()?;
                Some((file, about.modified().ok()?, about.len()))
            })
            .collect();
        self
    }
}

/// How it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// Everything was there, or this project needs nothing.
    Nothing,
    /// The cache has more in it than before.
    Changed,
    /// A file of the project, mostly the lock file, would have to be written for it.
    Refused(Vec<RefusedWrite>),
    /// It is not to be had, or not from here: what the program said.
    Missing(String),
    /// The chosen level has no network.
    NoNetwork,
    /// The person ended it.
    Cancelled,
}

/// Where the caches are, by the person's environment and never by a file of the project.
pub(super) struct Places<'a> {
    pub(super) var: &'a dyn Fn(&str) -> Option<OsString>,
    pub(super) home: PathBuf,
    /// Whether a folder may be used; a test build takes none of the computer's own.
    pub(super) allows: &'a dyn Fn(&Path) -> bool,
}

impl Places<'_> {
    fn folder(&self, name: &str) -> Option<PathBuf> {
        (self.var)(name)
            .map(PathBuf::from)
            .filter(|at| at.is_absolute())
    }

    fn text(&self, name: &str) -> Option<String> {
        let value = (self.var)(name)?.into_string().ok()?;
        (!value.is_empty()).then_some(value)
    }
}

impl Tools {
    /// What the program `serves` needs fetched for the file or folder `near`; nothing when it
    /// runs outside the sandbox, where it fetches for itself.
    #[must_use]
    pub fn fetch_for(&self, serves: &OsStr, near: &Path) -> Option<Fetch> {
        if self.level == Level::Off {
            return None;
        }
        let manager = Manager::of(&Self::name_of(serves))?;
        let workspace = crate::paths::canonicalize(&self.workspace).ok()?;
        let near = crate::paths::canonicalize(near).ok()?;
        let folder = near
            .ancestors()
            .take_while(|folder| folder.starts_with(&workspace))
            .find(|folder| folder.join(manager.manifest()).is_file())?
            .to_path_buf();
        let fetch = Fetch {
            manager,
            folder,
            workspace,
            stamp: Vec::new(),
        };
        Some(fetch.now())
    }

    /// Fetch what is missing. `begins` is called before anything is downloaded, and `stop` is
    /// asked again and again whether to end it.
    pub fn fetch(&self, fetch: &Fetch, begins: &dyn Fn(), stop: &dyn Fn() -> bool) -> Fetched {
        let Some(home) = crate::host::home_dir() else {
            return Fetched::Nothing;
        };
        let places = Places {
            var: &|name| crate::proc::login_env::var_os(name),
            home,
            allows: &crate::host::allows,
        };
        self.fetch_at(fetch, &places, begins, stop)
    }

    pub(super) fn fetch_at(
        &self,
        fetch: &Fetch,
        places: &Places<'_>,
        begins: &dyn Fn(),
        stop: &dyn Fn() -> bool,
    ) -> Fetched {
        let order = match order(fetch, places) {
            Ok(Some(order)) => order,
            Ok(None) => return Fetched::Nothing,
            Err(why) => return Fetched::Missing(why),
        };
        // Most often nothing is missing: then nothing is open and nothing is asked of a network.
        match self.run(fetch, &order, false, stop) {
            Ok(()) => return Fetched::Nothing,
            Err(Fetched::Cancelled) => return Fetched::Cancelled,
            Err(_) if self.level == Level::Offline => return Fetched::NoNetwork,
            Err(_) => {}
        }
        begins();
        match self.run(fetch, &order, true, stop) {
            Ok(()) => Fetched::Changed,
            Err(ended) => ended,
        }
    }

    fn run(
        &self,
        fetch: &Fetch,
        order: &Order,
        download: bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Fetched> {
        let missing = |why: String| Fetched::Missing(why);
        let mut command = order.command(download);
        // Lock files the person lets the server write, and nothing else of the project.
        let granted =
            |tool: &&str| crate::trust::granted_writes(&self.data_dir, &self.workspace, tool);
        let mut outputs: Vec<PathBuf> = fetch
            .manager
            .serves()
            .iter()
            .flat_map(granted)
            .filter(|path| path.file_name().is_some_and(|name| fetch.names(name)))
            .filter(|path| super::may_open(&fetch.workspace, path) && path.exists())
            .collect();
        if download {
            order.make_caches().map_err(missing)?;
            outputs.extend(order.caches.iter().cloned());
        }
        let level = if download { self.level } else { Level::Offline };
        let kind = Kind::Reads {
            outputs,
            private: super::tools::CACHES.to_vec(),
            cwd: Some(order.cwd.clone()),
        };
        let (mut confined, mut hold) =
            confined_as(&command, &self.workspace, level, &self.data_dir, kind).map_err(missing)?;
        hold.complete(&mut confined);
        command = confined;
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child =
            crate::proc::spawn_group(&mut command).map_err(|err| missing(err.to_string()))?;
        let limit = if download { TIME } else { LOOK };
        let started = Instant::now();
        let mut stopped = false;
        let captured = crate::proc::capture_until(&mut child, LIMITS, &mut || {
            stopped = stop();
            stopped || started.elapsed() > limit
        });
        drop(hold);
        if stopped {
            return Err(Fetched::Cancelled);
        }
        let said = String::from_utf8_lossy(&captured.stderr).into_owned();
        match captured.outcome {
            WaitOutcome::Exited(status) if status.success() => Ok(()),
            WaitOutcome::TimedOut => Err(missing(format!(
                "`{}` did not end within {} minutes",
                fetch.manager.command(),
                limit.as_secs() / 60
            ))),
            _ => {
                let refused = refused_writes(&said, &self.workspace);
                if refused.is_empty() {
                    Err(missing(said))
                } else {
                    Err(Fetched::Refused(refused))
                }
            }
        }
    }
}

impl Fetch {
    fn names(&self, name: &OsStr) -> bool {
        self.manager.files().iter().any(|file| name == *file)
    }
}

/// The command and what it may write.
struct Order {
    manager: Manager,
    program: PathBuf,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    cwd: PathBuf,
    /// Folders, and files, that are writable while it downloads.
    caches: Vec<PathBuf>,
    /// Those of them that are files.
    files: Vec<PathBuf>,
}

impl Order {
    fn command(&self, download: bool) -> Command {
        let mut command = crate::proc::command(&self.program);
        command.args(&self.args).current_dir(&self.cwd);
        for (name, _) in crate::proc::login_env::vars_os() {
            command.env_remove(name);
        }
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        if !download {
            match self.manager {
                Manager::Cargo => command.arg("--offline"),
                Manager::Go => command.env("GOPROXY", "off"),
            };
        }
        command
    }

    /// Only what is there can be opened on every system.
    fn make_caches(&self) -> Result<(), String> {
        for path in &self.caches {
            let made = if self.files.contains(path) {
                let mut options = std::fs::OpenOptions::new();
                options.append(true).create(true).open(path).map(drop)
            } else {
                std::fs::create_dir_all(path)
            };
            made.map_err(|err| format!("cannot create {}: {err}", path.display()))?;
        }
        Ok(())
    }
}

/// How to fetch for `fetch`; `None` when the package manager is not installed.
fn order(fetch: &Fetch, places: &Places<'_>) -> Result<Option<Order>, String> {
    let workspace = fetch.workspace.as_path();
    let path = clean_path(places, workspace);
    let Some(program) = crate::proc::find_on_path(fetch.manager.program(), &path) else {
        return Ok(None);
    };
    let mut env: Vec<(OsString, OsString)> = KEPT
        .iter()
        .flat_map(|name| [(*name).to_owned(), name.to_lowercase()])
        .filter_map(|name| Some((OsString::from(&name), (places.var)(&name)?)))
        .collect();
    env.push(("PATH".into(), path));
    let order = match fetch.manager {
        Manager::Cargo => cargo(fetch, places, program, env)?,
        Manager::Go => go(fetch, places, program, env)?,
    };
    Ok(Some(order))
}

/// `PATH` without relative folders and without those of the project.
fn clean_path(places: &Places<'_>, workspace: &Path) -> OsString {
    let path = (places.var)("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path)
        .filter(|folder| folder.is_absolute() && !super::resolved(folder).starts_with(workspace));
    std::env::join_paths(folders).unwrap_or_default()
}

fn cargo(
    fetch: &Fetch,
    places: &Places<'_>,
    program: PathBuf,
    mut env: Vec<(OsString, OsString)>,
) -> Result<Order, String> {
    let home = places.folder("CARGO_HOME");
    let home = cache(
        home.unwrap_or_else(|| places.home.join(".cargo")),
        fetch,
        places,
    )?;
    env.push(("CARGO_HOME".into(), home.clone().into()));
    let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
    for (name, value) in [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", nothing),
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "gc.auto"),
        ("GIT_CONFIG_VALUE_0", "0"),
        ("GIT_CONFIG_KEY_1", "core.hooksPath"),
        ("GIT_CONFIG_VALUE_1", nothing),
    ] {
        env.push((name.into(), value.into()));
    }
    let manifest = fetch.folder.join(Manager::Cargo.manifest());
    let mut args: Vec<OsString> = vec!["fetch".into(), "--manifest-path".into()];
    args.push(manifest.into());
    args.extend(["--color", "never", "--config"].map(OsString::from));
    args.push("net.git-fetch-with-cli=false".into());
    let files = [".package-cache", ".package-cache-mutate"].map(|name| home.join(name));
    let folders = ["registry", "git"].map(|name| super::resolved(&home.join(name)));
    Ok(Order {
        manager: Manager::Cargo,
        program,
        args,
        env,
        // Cargo and rustup read configuration from the folder they start in and all above it.
        cwd: home.ancestors().last().unwrap_or(&home).to_path_buf(),
        caches: folders.into_iter().chain(files.clone()).collect(),
        files: files.to_vec(),
    })
}

fn go(
    fetch: &Fetch,
    places: &Places<'_>,
    program: PathBuf,
    mut env: Vec<(OsString, OsString)>,
) -> Result<Order, String> {
    let settings = go_settings(places);
    let value = |name: &str| {
        let stored = || settings.iter().find(|(key, _)| key == name);
        places.text(name).or_else(|| Some(stored()?.1.clone()))
    };
    let paths = value("GOPATH").unwrap_or_default();
    let first = std::env::split_paths(&paths).next();
    let first = first.filter(|path| path.is_absolute());
    let root = cache(
        first.unwrap_or_else(|| places.home.join("go")),
        fetch,
        places,
    )?;
    let modules = value("GOMODCACHE").map(PathBuf::from);
    let modules = cache(
        modules.unwrap_or_else(|| root.join("pkg/mod")),
        fetch,
        places,
    )?;
    // Without a proxy Go starts git and others, with the configuration they find.
    let proxies = value("GOPROXY").unwrap_or_else(|| GO_PROXY.to_owned());
    let proxies: Vec<&str> = proxies
        .split([',', '|'])
        .map(str::trim)
        .filter(|proxy| !matches!(*proxy, "" | "direct" | "off"))
        .collect();
    if proxies.is_empty() {
        return Err("GOPROXY names no proxy".into());
    }
    let inside = fetch.folder.ancestors();
    let work = inside
        .take_while(|folder| folder.starts_with(&fetch.workspace))
        .map(|folder| folder.join("go.work"))
        .find(|file| file.is_file());
    let sums = root.join("pkg/sumdb");
    for (name, value) in [
        ("GOENV", OsString::from("off")),
        ("GOTOOLCHAIN", "local".into()),
        ("GOVCS", "*:off".into()),
        ("GOAUTH", "off".into()),
        ("GOPROXY", proxies.join(",").into()),
        ("GOPATH", root.into()),
        ("GOMODCACHE", modules.clone().into()),
        (
            "GOWORK",
            work.map_or_else(|| "off".into(), PathBuf::into_os_string),
        ),
    ] {
        env.push((name.into(), value));
    }
    // So that the name of a private module is not asked of a public proxy.
    for name in ["GOPRIVATE", "GONOPROXY"] {
        if let Some(value) = value(name) {
            env.push((name.into(), value.into()));
        }
    }
    Ok(Order {
        manager: Manager::Go,
        program,
        args: vec!["mod".into(), "download".into()],
        env,
        cwd: fetch.folder.clone(),
        caches: vec![modules, sums],
        files: Vec::new(),
    })
}

/// What `go env -w` stored for the person.
fn go_settings(places: &Places<'_>) -> Vec<(String, String)> {
    let base = if cfg!(target_os = "macos") {
        Some(places.home.join("Library/Application Support"))
    } else if cfg!(windows) {
        places.folder("APPDATA")
    } else {
        places
            .folder("XDG_CONFIG_HOME")
            .or_else(|| Some(places.home.join(".config")))
    };
    let named = places.folder("GOENV");
    let file = named.or_else(|| Some(base?.join("go/env")));
    let text = file.filter(|file| (places.allows)(file));
    let text = text.and_then(|file| std::fs::read_to_string(file).ok());
    let text = text.unwrap_or_default();
    let pairs = text.lines().filter_map(|line| line.trim().split_once('='));
    pairs
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// `folder` as a cache to open: a folder of its own, not the home folder and not around or inside
/// the project.
fn cache(folder: PathBuf, fetch: &Fetch, places: &Places<'_>) -> Result<PathBuf, String> {
    let real = super::resolved(&folder);
    let holds = |path: &Path| path.starts_with(&real);
    let near = holds(&fetch.workspace) || real.starts_with(&fetch.workspace);
    if near || holds(&super::resolved(&places.home)) || !(places.allows)(&real) {
        return Err(format!(
            "the package cache {} is no folder of its own",
            folder.display()
        ));
    }
    Ok(real)
}
