//! Time zones for schedules: a fixed UTC offset (`+09:00`) or an IANA region (`America/New_York`)
//! read from the system tz database (TZif, RFC 8536) with the POSIX footer for years past the table.
//!
//! Unix hosts read the system database. Windows ships none, so there the copy embedded by
//! `jiff-tzdb` answers for every name `$TZDIR` does not.

pub(super) mod civil;
mod posix;
mod tzif;
#[cfg(any(windows, test))]
mod windows;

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

    /// The zone of a TZif image with daylight saving left out: at every instant the standard
    /// offset then in force.
    #[cfg(any(windows, test))]
    fn standard_time(bytes: &[u8]) -> Result<Self, String> {
        let parsed = tzif::parse(bytes)?;
        let initial = parsed.types.first().map_or(0, |ty| ty.offset);
        let (mut transitions, mut offsets, mut current) = (Vec::new(), Vec::new(), initial);
        for (at, kind) in parsed.transitions.iter().zip(&parsed.kinds) {
            let ty = parsed.types[usize::from(*kind)];
            if !ty.daylight && ty.offset != current {
                current = ty.offset;
                transitions.push(*at);
                offsets.push(current);
            }
        }
        Ok(Self {
            table: Table::Region {
                transitions,
                offsets,
                initial,
                footer: parsed.footer.map(PosixZone::without_daylight),
            },
        })
    }

    /// Whether the region still changes its clocks every year.
    #[cfg(any(windows, test))]
    fn has_daylight_rule(&self) -> bool {
        matches!(&self.table, Table::Region { footer: Some(rule), .. } if rule.has_daylight())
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
#[cfg(test)]
fn bundled_zone(name: &str) -> Option<Result<Zone, String>> {
    let (_, bytes) = jiff_tzdb::get(name)?;
    Some(Zone::from_tzif(bytes).map_err(|err| format!("time zone '{name}': {err}")))
}

/// The IANA name of the host's time zone, when the system tells it and the zone loads; a fixed
/// offset (`-08:00`) on Windows with daylight saving turned off.
pub fn local_zone_name() -> Option<String> {
    static NAME: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        lumen_common::proc::login_env::var(lumen_core::env::TZ)
            .ok()
            .map(|value| value.trim_start_matches(':').to_owned())
            .filter(|name| Zone::load(name).is_ok())
            // A Windows computer with daylight saving off is named by its offset.
            .or_else(|| {
                system_zone_name()
                    .filter(|name| name.starts_with(['+', '-']) || Zone::load(name).is_ok())
            })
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
    let now = i64::try_from(lumen_core::timeutil::now_secs()).unwrap_or(i64::MAX);
    windows_zone_name(&windows_zone_id()?, now)
}

/// The Windows id of the system's zone, as `tzutil` prints it.
#[cfg(windows)]
fn windows_zone_id() -> Option<String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = lumen_common::proc::command("tzutil")
        .arg("/g")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(not(any(unix, windows)))]
fn system_zone_name() -> Option<String> {
    None
}

/// `tzutil /g` adds this to the id when the user turned automatic daylight saving off.
#[cfg(any(windows, test))]
const DAYLIGHT_OFF: &str = "_dstoff";

/// The IANA region of a Windows time zone id (the CLDR default territory), and whether daylight
/// saving is turned off for it.
#[cfg(any(windows, test))]
fn windows_zone(id: &str) -> Option<(&'static str, bool)> {
    let (id, daylight_off) = id
        .strip_suffix(DAYLIGHT_OFF)
        .map_or((id, false), |id| (id, true));
    windows::ZONES
        .iter()
        .find(|(windows, _)| *windows == id)
        .map(|(_, iana)| (*iana, daylight_off))
}

/// The clock of a Windows computer set to `id`: the region's rules, past years included, or
/// standard time all year when daylight saving is turned off.
#[cfg(any(windows, test))]
fn windows_clock(id: &str) -> Option<Arc<Zone>> {
    let (region, daylight_off) = windows_zone(id)?;
    if daylight_off {
        let bytes = zone_bytes(region).ok()?;
        Zone::standard_time(&bytes).ok().map(Arc::new)
    } else {
        Zone::load(region).ok()
    }
}

/// The schedule zone for the Windows id: the IANA region, or the fixed offset (`-08:00`) when
/// daylight saving is turned off in a region that has it.
#[cfg(any(windows, test))]
fn windows_zone_name(id: &str, now: i64) -> Option<String> {
    let (region, daylight_off) = windows_zone(id)?;
    if daylight_off && Zone::load(region).ok()?.has_daylight_rule() {
        let minutes = windows_clock(id)?.offset_at(now) / 60;
        let sign = if minutes < 0 { '-' } else { '+' };
        let minutes = minutes.unsigned_abs();
        return Some(format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60));
    }
    Some(region.to_owned())
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) =
        lumen_common::proc::login_env::var_os(lumen_core::env::TZDIR).filter(|dir| !dir.is_empty())
    {
        dirs.push(PathBuf::from(dir));
    }
    dirs.extend(SEARCH_DIRS.iter().map(PathBuf::from));
    dirs
}

fn read_zone(name: &str) -> Result<Zone, String> {
    Zone::from_tzif(&zone_bytes(name)?).map_err(|err| format!("time zone '{name}': {err}"))
}

/// The TZif image of `name`.
fn zone_bytes(name: &str) -> Result<Vec<u8>, String> {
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
        return Ok(bytes);
    }
    // Windows has no system database. Tests take the same path on every host: CLDR names some
    // regions by old aliases (`Asia/Katmandu`) that newer Linux systems ship only in an extra
    // package (`tzdata-legacy` on Ubuntu 24.04).
    #[cfg(any(windows, test))]
    if let Some((_, bytes)) = jiff_tzdb::get(name) {
        return Ok(bytes.to_vec());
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

/// The computer's own time zone, for reading its clock.
#[derive(Clone, Debug)]
pub struct LocalZone(Arc<Zone>);

impl LocalZone {
    /// The zone the system is set to now: `$TZ`, else the system setting. The system is read
    /// again on every call, so a change of zone is seen. On Windows this runs `tzutil`: call it
    /// off the UI thread.
    #[must_use]
    pub fn system() -> Option<Self> {
        match lumen_common::proc::login_env::var(lumen_core::env::TZ) {
            Ok(value) => Self::from_tz(&value),
            Err(_) => system_zone(),
        }
    }

    /// The zone a `$TZ` value names: a region, a zone file's path or a POSIX rule. Empty is UTC.
    #[must_use]
    pub fn from_tz(value: &str) -> Option<Self> {
        let value = value.trim().trim_start_matches(':');
        if value.is_empty() {
            return Some(Self(Arc::new(Zone::fixed(0))));
        }
        if std::path::Path::new(value).is_absolute() {
            return Self::from_file(std::path::Path::new(value));
        }
        if let Ok(zone) = Zone::load(value) {
            return Some(Self(zone));
        }
        let rule = PosixZone::parse(value).ok()?;
        Some(Self(Arc::new(Zone {
            table: Table::Region {
                transitions: Vec::new(),
                offsets: Vec::new(),
                initial: rule.std_offset,
                footer: Some(rule),
            },
        })))
    }

    /// The zone of a TZif image (a zone file's bytes).
    #[must_use]
    pub fn from_tzif(bytes: &[u8]) -> Option<Self> {
        Zone::from_tzif(bytes).ok().map(|zone| Self(Arc::new(zone)))
    }

    fn from_file(path: &std::path::Path) -> Option<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_ZONE_FILE_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
        Self::from_tzif(&bytes)
    }

    /// Seconds east of UTC at the instant `unix`.
    #[must_use]
    pub fn offset_seconds_at(&self, unix: i64) -> i32 {
        self.0.offset_at(unix)
    }
}

#[cfg(unix)]
fn system_zone() -> Option<LocalZone> {
    LocalZone::from_file(std::path::Path::new("/etc/localtime"))
}

#[cfg(windows)]
fn system_zone() -> Option<LocalZone> {
    windows_zone_id()
        .and_then(|id| windows_clock(&id))
        .map(LocalZone)
        .or_else(registry_zone)
}

/// Windows zones with no region here: the offset the system applies now, which Windows rewrites
/// itself when daylight saving or the zone changes. Past dates in such a zone can be an hour off.
#[cfg(windows)]
fn registry_zone() -> Option<LocalZone> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = lumen_common::proc::command("reg")
        .args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation",
            "/v",
            "ActiveTimeBias",
        ])
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let minutes = active_offset_minutes(&String::from_utf8_lossy(&output.stdout))?;
    Some(LocalZone(Arc::new(Zone::fixed(minutes * 60))))
}

/// Minutes east of UTC from `reg query` output: `ActiveTimeBias REG_DWORD 0xfffffde4`, where the
/// value is the signed number of minutes to add to local time to get UTC
/// (<https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/ns-timezoneapi-time_zone_information>).
#[cfg(any(windows, test))]
fn active_offset_minutes(output: &str) -> Option<i32> {
    let line = output
        .lines()
        .find(|line| line.contains("ActiveTimeBias"))?;
    let hex = line.split_whitespace().last()?.strip_prefix("0x")?;
    let bias = u32::from_str_radix(hex, 16).ok()?.cast_signed();
    (bias.unsigned_abs() <= 24 * 60).then_some(-bias)
}

#[cfg(not(any(unix, windows)))]
fn system_zone() -> Option<LocalZone> {
    None
}

#[cfg(test)]
mod local_zone_tests {
    use super::*;

    #[test]
    fn reads_the_windows_active_bias() {
        let output =
            "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\r\n    ActiveTimeBias    REG_DWORD    0xfffffde4\r\n";
        assert_eq!(active_offset_minutes(output), Some(540));
        assert_eq!(
            active_offset_minutes("ActiveTimeBias REG_DWORD 0x12c"),
            Some(-300)
        );
        assert_eq!(active_offset_minutes("ERROR: not found"), None);
    }

    // 2026-01-15 and 2026-07-15, 12:00 UTC.
    const JANUARY: i64 = 1_768_478_400;
    const JULY: i64 = 1_784_116_800;

    #[test]
    fn a_slim_zone_uses_its_footer_and_a_tz_value_names_a_zone() {
        // One change long past, to summer time, then only the rule (what `zic -b slim` writes).
        let slim = tzif::build_v2(
            &[(1_173_596_400, -14_400)],
            -18_000,
            "EST5EDT,M3.2.0,M11.1.0",
        );
        let zone = LocalZone::from_tzif(&slim).expect("zone");
        assert_eq!(zone.offset_seconds_at(JANUARY), -18_000);
        assert_eq!(zone.offset_seconds_at(JULY), -14_400);

        let rule = LocalZone::from_tz("CET-1CEST,M3.5.0,M10.5.0/3").expect("rule");
        assert_eq!(rule.offset_seconds_at(JANUARY), 3_600);
        assert_eq!(rule.offset_seconds_at(JULY), 7_200);
        assert_eq!(
            LocalZone::from_tz("").expect("utc").offset_seconds_at(JULY),
            0
        );
        assert!(LocalZone::from_tz("+09:00").is_none());
    }
}

#[cfg(test)]
mod tests;
