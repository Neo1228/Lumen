//! Time zones for schedules: a fixed UTC offset (`+09:00`) or an IANA region (`America/New_York`)
//! read from the system tz database (TZif, RFC 8536) with the POSIX footer for years past the table.
//!
//! Unix hosts read the system database. Windows ships none, so there the copy embedded by
//! `jiff-tzdb` answers for every name `$TZDIR` does not.

pub(super) mod civil;
mod posix;
mod tzif;

use posix::PosixZone;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use tzif::LocalType;

const MAX_ZONE_FILE_BYTES: u64 = 256 * 1024;
const MAX_NAME_LEN: usize = 64;
/// Where the tz database lives, after `$TZDIR`.
#[cfg(windows)]
const SEARCH_DIRS: [&str; 0] = [];
/// Where the tz database lives, after `$TZDIR`.
#[cfg(not(windows))]
const SEARCH_DIRS: [&str; 4] = [
    "/usr/share/zoneinfo",
    "/usr/lib/zoneinfo",
    "/usr/share/lib/zoneinfo",
    "/var/db/timezone/zoneinfo",
];

/// A change of UTC offset: from `at` (a UTC instant) the offset is `after` instead of `before` seconds east.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Transition {
    pub(crate) at: i64,
    pub(crate) before: i32,
    pub(crate) after: i32,
}

impl Transition {
    /// Wall-clock seconds skipped (spring forward), when positive.
    pub(crate) fn gap(&self) -> i64 {
        i64::from(self.after - self.before).max(0)
    }

    /// Wall-clock seconds repeated (fall back), when positive.
    pub(crate) fn overlap(&self) -> i64 {
        i64::from(self.before - self.after).max(0)
    }
}

#[derive(Debug)]
enum Table {
    Fixed(i32),
    Region {
        transitions: Vec<i64>,
        /// Offset in force from `transitions[i]`.
        offsets: Vec<i32>,
        /// Offset before the first transition.
        initial: i32,
        footer: Option<PosixZone>,
    },
}

/// A time zone: how many seconds east of UTC the wall clock is at any instant.
#[derive(Debug)]
pub(crate) struct Zone {
    table: Table,
}

impl Zone {
    pub(crate) fn fixed(offset_seconds: i32) -> Self {
        Self {
            table: Table::Fixed(offset_seconds),
        }
    }

    /// Parse a TZif image (a zone file's bytes).
    pub(crate) fn from_tzif(bytes: &[u8]) -> Result<Self, String> {
        let parsed = tzif::parse(bytes)?;
        let offsets: Vec<i32> = parsed
            .kinds
            .iter()
            .map(|kind| parsed.types[usize::from(*kind)].offset)
            .collect();
        let initial = parsed.types.first().map_or(0, |ty: &LocalType| ty.offset);
        if parsed.transitions.is_empty() && parsed.footer.is_none() {
            return Ok(Self::fixed(initial));
        }
        Ok(Self {
            table: Table::Region {
                transitions: parsed.transitions,
                offsets,
                initial,
                footer: parsed.footer,
            },
        })
    }

    /// Load a region by tz database name, through a process-wide cache.
    pub(crate) fn load(name: &str) -> Result<Arc<Self>, String> {
        static CACHE: Mutex<Option<HashMap<String, Arc<Zone>>>> = Mutex::new(None);
        check_name(name)?;
        let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let cache = cache.get_or_insert_with(HashMap::new);
        if let Some(zone) = cache.get(name) {
            return Ok(Arc::clone(zone));
        }
        let zone = Arc::new(read_zone(name)?);
        cache.insert(name.to_string(), Arc::clone(&zone));
        Ok(zone)
    }

    /// Seconds east of UTC at the instant `unix`.
    pub(crate) fn offset_at(&self, unix: i64) -> i32 {
        match &self.table {
            Table::Fixed(offset) => *offset,
            Table::Region {
                transitions,
                offsets,
                initial,
                footer,
            } => match transitions.partition_point(|at| *at <= unix) {
                0 => match (footer, transitions.is_empty()) {
                    (Some(rule), true) => rule.offset_at(unix),
                    _ => *initial,
                },
                count if count == transitions.len() && footer.is_some() => footer
                    .as_ref()
                    .map_or(offsets[count - 1], |rule| rule.offset_at(unix)),
                count => offsets[count - 1],
            },
        }
    }

    /// The most recent offset change at or before `unix`, if any is known.
    pub(crate) fn transition_at_or_before(&self, unix: i64) -> Option<Transition> {
        let Table::Region {
            transitions,
            offsets,
            initial,
            footer,
        } = &self.table
        else {
            return None;
        };
        let count = transitions.partition_point(|at| *at <= unix);
        if count == transitions.len()
            && let Some(change) = footer
                .as_ref()
                .and_then(|rule| rule.change_at_or_before(unix))
                .filter(|change| transitions.last().is_none_or(|last| change.0 > *last))
        {
            return Some(Transition {
                at: change.0,
                before: change.1,
                after: change.2,
            });
        }
        let index = count.checked_sub(1)?;
        Some(Transition {
            at: transitions[index],
            before: index.checked_sub(1).map_or(*initial, |prev| offsets[prev]),
            after: offsets[index],
        })
    }

    /// The first offset change strictly after `unix`.
    pub(crate) fn next_transition_after(&self, unix: i64) -> Option<i64> {
        let Table::Region {
            transitions,
            footer,
            ..
        } = &self.table
        else {
            return None;
        };
        if let Some(at) = transitions.get(transitions.partition_point(|at| *at <= unix)) {
            return Some(*at);
        }
        footer.as_ref()?.next_change_after(unix)
    }

    /// True when the wall clock at `unix` already showed this reading one transition ago
    /// (the second pass through a repeated hour).
    pub(crate) fn is_repeat(&self, unix: i64) -> bool {
        self.transition_at_or_before(unix)
            .is_some_and(|change| unix - change.at < change.overlap())
    }
}

/// A tz database name is a relative path of `[A-Za-z0-9_+-.]` words: no `..`, no absolute path.
fn check_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name.split('/').all(|word| {
            !word.is_empty()
                && word != "."
                && word != ".."
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_+-.".contains(&byte))
        });
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid time zone name '{name}': expected an IANA name such as Europe/London"
        ))
    }
}

/// `name` from the embedded database; `None` when it has no such zone. Compiled into tests on
/// every host so the data and the parser are checked together.
#[cfg(any(windows, test))]
fn bundled_zone(name: &str) -> Option<Result<Zone, String>> {
    let (_, bytes) = jiff_tzdb::get(name)?;
    Some(Zone::from_tzif(bytes).map_err(|err| format!("time zone '{name}': {err}")))
}

/// The IANA name of the host's time zone, when the system tells it and the zone loads.
pub fn local_zone_name() -> Option<String> {
    static NAME: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        let from_env = std::env::var(lumen_core::env::TZ)
            .ok()
            .map(|value| value.trim_start_matches(':').to_owned());
        from_env
            .into_iter()
            .chain(system_zone_name())
            .find(|name| Zone::load(name).is_ok())
    });
    NAME.clone()
}

/// `Asia/Seoul` from a zone file path such as `/usr/share/zoneinfo/Asia/Seoul`.
#[cfg(any(unix, test))]
fn zone_name_of_path(path: &str) -> Option<&str> {
    path.rsplit_once("zoneinfo/").map(|(_, name)| name)
}

#[cfg(unix)]
fn system_zone_name() -> Option<String> {
    let link = std::fs::read_link("/etc/localtime").ok();
    if let Some(name) = link
        .as_deref()
        .and_then(std::path::Path::to_str)
        .and_then(zone_name_of_path)
    {
        return Some(name.to_owned());
    }
    let named = std::fs::read_to_string("/etc/timezone").ok()?;
    Some(named.trim().to_owned())
}

#[cfg(windows)]
fn system_zone_name() -> Option<String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("tzutil")
        .arg("/g")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    windows_zone(String::from_utf8_lossy(&output.stdout).trim()).map(str::to_owned)
}

#[cfg(not(any(unix, windows)))]
fn system_zone_name() -> Option<String> {
    None
}

/// The IANA region of a Windows time zone id (the CLDR default territory).
#[cfg(any(windows, test))]
fn windows_zone(id: &str) -> Option<&'static str> {
    const ZONES: &[(&str, &str)] = &[
        ("AUS Central Standard Time", "Australia/Darwin"),
        ("AUS Eastern Standard Time", "Australia/Sydney"),
        ("Alaskan Standard Time", "America/Anchorage"),
        ("Arab Standard Time", "Asia/Riyadh"),
        ("Arabian Standard Time", "Asia/Dubai"),
        ("Argentina Standard Time", "America/Buenos_Aires"),
        ("Atlantic Standard Time", "America/Halifax"),
        ("Cen. Australia Standard Time", "Australia/Adelaide"),
        ("Central America Standard Time", "America/Guatemala"),
        ("Central Europe Standard Time", "Europe/Budapest"),
        ("Central European Standard Time", "Europe/Warsaw"),
        ("Central Standard Time", "America/Chicago"),
        ("Central Standard Time (Mexico)", "America/Mexico_City"),
        ("China Standard Time", "Asia/Shanghai"),
        ("E. Australia Standard Time", "Australia/Brisbane"),
        ("E. Europe Standard Time", "Europe/Chisinau"),
        ("E. South America Standard Time", "America/Sao_Paulo"),
        ("Eastern Standard Time", "America/New_York"),
        ("Egypt Standard Time", "Africa/Cairo"),
        ("FLE Standard Time", "Europe/Kiev"),
        ("GMT Standard Time", "Europe/London"),
        ("GTB Standard Time", "Europe/Bucharest"),
        ("Greenwich Standard Time", "Atlantic/Reykjavik"),
        ("Hawaiian Standard Time", "Pacific/Honolulu"),
        ("India Standard Time", "Asia/Calcutta"),
        ("Iran Standard Time", "Asia/Tehran"),
        ("Israel Standard Time", "Asia/Jerusalem"),
        ("Korea Standard Time", "Asia/Seoul"),
        ("Mountain Standard Time", "America/Denver"),
        ("New Zealand Standard Time", "Pacific/Auckland"),
        ("Pacific SA Standard Time", "America/Santiago"),
        ("Pacific Standard Time", "America/Los_Angeles"),
        ("Romance Standard Time", "Europe/Paris"),
        ("Russian Standard Time", "Europe/Moscow"),
        ("SA Pacific Standard Time", "America/Bogota"),
        ("SE Asia Standard Time", "Asia/Bangkok"),
        ("Singapore Standard Time", "Asia/Singapore"),
        ("South Africa Standard Time", "Africa/Johannesburg"),
        ("Taipei Standard Time", "Asia/Taipei"),
        ("Tokyo Standard Time", "Asia/Tokyo"),
        ("Turkey Standard Time", "Europe/Istanbul"),
        ("US Mountain Standard Time", "America/Phoenix"),
        ("UTC", "UTC"),
        ("W. Australia Standard Time", "Australia/Perth"),
        ("W. Central Africa Standard Time", "Africa/Lagos"),
        ("W. Europe Standard Time", "Europe/Berlin"),
        ("West Asia Standard Time", "Asia/Tashkent"),
    ];
    ZONES
        .iter()
        .find(|(windows, _)| *windows == id)
        .map(|(_, iana)| *iana)
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os(lumen_core::env::TZDIR).filter(|dir| !dir.is_empty()) {
        dirs.push(PathBuf::from(dir));
    }
    dirs.extend(SEARCH_DIRS.iter().map(PathBuf::from));
    dirs
}

fn read_zone(name: &str) -> Result<Zone, String> {
    let dirs = search_dirs();
    for dir in &dirs {
        let path = dir.join(name);
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut bytes = Vec::new();
        file.take(MAX_ZONE_FILE_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|err| format!("cannot read time zone '{name}': {err}"))?;
        return Zone::from_tzif(&bytes).map_err(|err| format!("time zone '{name}': {err}"));
    }
    #[cfg(windows)]
    if let Some(zone) = bundled_zone(name) {
        return zone;
    }
    let mut searched: Vec<String> = dirs.iter().map(|dir| dir.display().to_string()).collect();
    if cfg!(windows) {
        searched.push("the built-in database".to_string());
    }
    let searched = searched.join(", ");
    Err(format!(
        "unknown time zone '{name}' (not found in the tz database: {searched}); \
         use a UTC offset such as TZ=+09:00 if the host has none"
    ))
}

#[cfg(test)]
mod tests;
