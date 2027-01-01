//! The stored choice: `command-sandbox.json` in the data folder.

use std::io::{ErrorKind, Write as _};
use std::path::Path;

use super::Level;

const FILE: &str = "command-sandbox.json";

/// What the user chose for the command sandbox.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub level: Level,
    /// Agent commands run inside the sandbox unasked, and a person is asked to let one out.
    pub ask_only_to_leave: bool,
    /// Hosts a command at [`Level::Offline`] still reaches, through Lumen's proxy.
    pub allowed_hosts: Vec<String>,
}

/// The choice stored for `data_dir`. No file means everything off; a file that cannot be read
/// or understood means [`Level::Offline`] and nothing else, so damage never loosens anything.
#[must_use]
pub fn load_options(data_dir: &Path) -> Options {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(options) = scoped::current() {
        return options;
    }
    read(data_dir)
}

/// Whether a choice was ever stored for `data_dir`.
#[must_use]
pub fn has_choice(data_dir: &Path) -> bool {
    data_dir.join(FILE).exists()
}

/// The level of [`load_options`].
#[must_use]
pub fn load_level(data_dir: &Path) -> Level {
    load_options(data_dir).level
}

fn read(data_dir: &Path) -> Options {
    let damaged = Options {
        level: Level::Offline,
        ..Options::default()
    };
    let text = match std::fs::read_to_string(data_dir.join(FILE)) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Options::default(),
        Err(_) => return damaged,
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return damaged;
    };
    let Some(level) = value["level"].as_str().and_then(Level::parse) else {
        return damaged;
    };
    let hosts = value["hosts"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|host| host.as_str().and_then(host_entry))
                .collect()
        })
        .unwrap_or_default();
    Options {
        level,
        ask_only_to_leave: value["ask"].as_str() == Some("leave"),
        allowed_hosts: hosts,
    }
}

/// Store `level` for `data_dir`, keeping the rest of the choice.
///
/// # Errors
///
/// The file cannot be written.
pub fn save_level(data_dir: &Path, level: Level) -> Result<(), String> {
    save_options(
        data_dir,
        &Options {
            level,
            ..read(data_dir)
        },
    )
}

/// Store `options` for `data_dir`, replacing the file in one step.
///
/// # Errors
///
/// The file cannot be written.
pub fn save_options(data_dir: &Path, options: &Options) -> Result<(), String> {
    let mut value = serde_json::json!({"level": options.level.id()});
    if options.ask_only_to_leave {
        value["ask"] = "leave".into();
    }
    if !options.allowed_hosts.is_empty() {
        value["hosts"] = options.allowed_hosts.clone().into();
    }
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        let staged = data_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        let mut file = std::fs::File::create(&staged)?;
        file.write_all(format!("{value}\n").as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&staged, data_dir.join(FILE))
    };
    write().map_err(|err| format!("cannot save the command sandbox level: {err}"))
}

/// The hosts of a list written with commas or spaces.
///
/// # Errors
///
/// The first entry that is not a host name, address or `*.domain`, each with or without a port.
pub fn parse_hosts(text: &str) -> Result<Vec<String>, String> {
    let mut hosts = Vec::new();
    for word in text.split([',', ' ', '\t', '\n']).filter(|w| !w.is_empty()) {
        let host = host_entry(word).ok_or_else(|| word.to_owned())?;
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    Ok(hosts)
}

/// An entry of the list as its host and the port it names. An IPv6 address with a port stands
/// in brackets.
pub(super) fn split_entry(entry: &str) -> Option<(&str, Option<u16>)> {
    if entry.parse::<std::net::IpAddr>().is_ok() {
        return Some((entry, None));
    }
    let (host, port) = match entry.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once("]:")?;
            host.parse::<std::net::Ipv6Addr>().ok()?;
            (host, Some(port))
        }
        None => match entry.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (entry, None),
        },
    };
    match port {
        // Digits only: a number may also be read with a sign.
        Some(port) if !port.chars().all(|c| c.is_ascii_digit()) => None,
        Some(port) => Some((host, Some(port.parse().ok().filter(|port| *port != 0)?))),
        None => Some((host, None)),
    }
}

fn host_entry(word: &str) -> Option<String> {
    let word = word.to_ascii_lowercase();
    let (host, port) = split_entry(&word)?;
    let host = host_name(host)?;
    Some(match port {
        Some(port) if host.contains(':') => format!("[{host}]:{port}"),
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

fn host_name(word: &str) -> Option<String> {
    let host = word.trim_end_matches('.').to_owned();
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Some(host);
    }
    let (wildcard, name) = host
        .strip_prefix("*.")
        .map_or((false, host.as_str()), |name| (true, name));
    let labels = name.split('.').all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    });
    // `*.com` would open most of the network.
    (labels && !(wildcard && !name.contains('.'))).then_some(host)
}

#[cfg(any(test, feature = "test-support"))]
mod scoped {
    use std::cell::RefCell;

    use super::{Level, Options};

    thread_local! {
        static OPTIONS: RefCell<Option<Options>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Options> {
        OPTIONS.with_borrow(Clone::clone)
    }

    /// Restores the previous choice of this thread when dropped.
    #[must_use = "the level applies only while the guard lives"]
    #[derive(Debug)]
    pub struct ScopedLevel(Option<Options>);

    /// Make [`super::load_options`] return `options` on this thread.
    pub fn scoped_options(options: Options) -> ScopedLevel {
        ScopedLevel(OPTIONS.replace(Some(options)))
    }

    /// [`scoped_options`] with nothing but `level` chosen.
    pub fn scoped_level(level: Level) -> ScopedLevel {
        scoped_options(Options {
            level,
            ..Options::default()
        })
    }

    impl Drop for ScopedLevel {
        fn drop(&mut self) {
            OPTIONS.set(self.0.take());
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use scoped::{ScopedLevel, scoped_level, scoped_options};
