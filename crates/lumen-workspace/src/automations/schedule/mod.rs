//! Schedule grammar: presets and 5-field cron expressions evaluated in a time zone, with a missed-run
//! policy. No extra dependency: zones come from the system tz database (`zone`).
//!
//! ```text
//! [TZ=<zone>] [CATCHUP=skip|once|all] <preset | min hour dom mon dow>
//! ```
//! * `TZ=` is a UTC offset (`+09:00`, `±HHMM`, `±HH`, `UTC`, `Z`; `-12:00` to `+14:00`, a constant: no daylight
//!   saving) or an IANA region (`America/New_York`, `Australia/Lord_Howe`) that follows its daylight-saving
//!   changes. The default is UTC. How cron fields behave across a change: see [`cron`].
//! * `CATCHUP=` says what to do with runs missed while the app was closed or busy: `skip` (default) runs a
//!   missed slot only while it is at most `MISSED_RUN_GRACE_MINUTES` late, `once` runs one catch-up for
//!   everything missed in the last `MAX_CATCH_UP_MINUTES`, `all` runs every missed slot (at most
//!   `MAX_CATCH_UP_RUNS`, oldest dropped first).

use crate::error::WorkspaceError;
mod cron;
mod due;
mod fields;

use super::zone::Zone;
use fields::{parse_hh_mm, parse_two_digits, validate_cron};
use std::fmt::Write as _;
use std::sync::Arc;

pub(super) use due::pending_runs;
pub use due::{CatchUp, catch_up_of, due_automations_since, next_run_after};
#[cfg(test)]
pub(crate) use due::{due_automations, is_due};

/// Longest offset east / west of UTC a schedule may name, in minutes (`+14:00` / `-12:00`).
const MAX_OFFSET_EAST_MINUTES: i32 = 14 * 60;
const MAX_OFFSET_WEST_MINUTES: i32 = 12 * 60;

/// Where a schedule reads its wall clock.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ZoneSpec {
    Utc,
    /// Minutes east of UTC, never zero.
    Offset(i32),
    Region(String),
}

/// A validated schedule: zone, catch-up policy and the canonical 5 cron fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Spec {
    zone: ZoneSpec,
    pub(super) catch_up: CatchUp,
    cron: String,
}

impl Spec {
    pub(super) fn parse(schedule: &str) -> Result<Self, WorkspaceError> {
        let mut rest = schedule.trim_start();
        let (mut zone, mut catch_up) = (None, None);
        while let Some((key, value, after)) = take_directive(rest) {
            match key.to_ascii_lowercase().as_str() {
                "tz" if zone.is_none() => zone = Some(parse_zone(value)?),
                "catchup" if catch_up.is_none() => catch_up = Some(CatchUp::parse(value)?),
                other => {
                    return Err(format!("directive {other}= given twice in '{schedule}'").into());
                }
            }
            rest = after;
        }
        Ok(Self {
            zone: zone.unwrap_or(ZoneSpec::Utc),
            catch_up: catch_up.unwrap_or_default(),
            cron: parse_utc_schedule(rest)?,
        })
    }

    /// Canonical text: `TZ=` and `CATCHUP=` only when not the default, then the 5 fields.
    pub(super) fn canonical(&self) -> String {
        let mut out = String::new();
        match &self.zone {
            ZoneSpec::Utc => {}
            ZoneSpec::Offset(minutes) => {
                let _ = write!(out, "TZ={} ", format_offset(*minutes));
            }
            ZoneSpec::Region(name) => {
                let _ = write!(out, "TZ={name} ");
            }
        }
        if self.catch_up != CatchUp::default() {
            let _ = write!(out, "CATCHUP={} ", self.catch_up.as_str());
        }
        out.push_str(&self.cron);
        out
    }

    fn compile(&self) -> Result<cron::Cron, WorkspaceError> {
        let zone = match &self.zone {
            ZoneSpec::Utc => Arc::new(Zone::fixed(0)),
            ZoneSpec::Offset(minutes) => Arc::new(Zone::fixed(minutes * 60)),
            ZoneSpec::Region(name) => Zone::load(name)?,
        };
        cron::Cron::compile(&self.cron, zone)
    }
}

/// `KEY=value rest` -> `(KEY, value, rest)` when the first word is a `TZ=` / `CATCHUP=` directive.
fn take_directive(text: &str) -> Option<(&str, &str, &str)> {
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    let (key, value) = word.split_once('=')?;
    ["tz", "catchup"]
        .iter()
        .any(|known| key.eq_ignore_ascii_case(known))
        .then(|| (key, value, rest.trim_start()))
}

fn parse_zone(zone: &str) -> Result<ZoneSpec, WorkspaceError> {
    if zone.eq_ignore_ascii_case("utc") || zone.eq_ignore_ascii_case("z") {
        return Ok(ZoneSpec::Utc);
    }
    if zone.starts_with(['+', '-']) {
        return Ok(match parse_offset(zone)? {
            0 => ZoneSpec::Utc,
            minutes => ZoneSpec::Offset(minutes),
        });
    }
    if zone.is_empty() {
        return Err(WorkspaceError::Message(
            "empty time zone: expected TZ=+09:00 or TZ=Europe/London".to_string(),
        ));
    }
    Zone::load(zone)?;
    Ok(ZoneSpec::Region(zone.to_string()))
}

/// `±HH`, `±HHMM` or `±HH:MM` as minutes east of UTC.
fn parse_offset(zone: &str) -> Result<i32, WorkspaceError> {
    let invalid = || format!("invalid timezone offset '{zone}': expected TZ=+HH:MM (UTC offset)");
    let (sign, digits) = match zone.as_bytes().first() {
        Some(b'+') => (1, &zone[1..]),
        Some(b'-') => (-1, &zone[1..]),
        _ => return Err(WorkspaceError::Message(invalid())),
    };
    let (hours, minutes) = match digits.len() {
        2 => (digits, "00"),
        4 if digits.bytes().all(|byte| byte.is_ascii_digit()) => (&digits[..2], &digits[2..]),
        5 if digits.as_bytes()[2] == b':' => (&digits[..2], &digits[3..]),
        _ => return Err(WorkspaceError::Message(invalid())),
    };
    let hours = parse_two_digits(hours, 99, "offset hour").map_err(|_invalid| invalid())?;
    let minutes = parse_two_digits(minutes, 59, "offset minute").map_err(|_invalid| invalid())?;
    let total = sign * (hours * 60 + minutes) as i32;
    if !(-MAX_OFFSET_WEST_MINUTES..=MAX_OFFSET_EAST_MINUTES).contains(&total) {
        return Err(format!("timezone offset '{zone}' out of range -12:00 to +14:00").into());
    }
    Ok(total)
}

fn format_offset(minutes: i32) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let magnitude = minutes.unsigned_abs();
    format!("{sign}{:02}:{:02}", magnitude / 60, magnitude % 60)
}

/// Validate a schedule and return its canonical form (see the module docs for the grammar).
///
/// Supported presets: `@hourly`, `@daily`, `@weekdays`, `@weekends`,
/// `daily@HH:MM`, `weekdays@HH:MM`, `weekends@HH:MM`, `hourly@MM`, plus
/// 5-field cron expressions (`min hour dom mon dow`) with `*`, `*/n`,
/// `a-b`, `a-b/n`, comma lists, and single values.
pub(crate) fn parse_schedule(schedule: &str) -> Result<String, WorkspaceError> {
    let spec = Spec::parse(schedule)?;
    spec.compile()?;
    Ok(spec.canonical())
}

fn parse_utc_schedule(schedule: &str) -> Result<String, WorkspaceError> {
    let trimmed = schedule.trim();
    if trimmed.is_empty() {
        return Err(WorkspaceError::Message(
            "schedule cannot be empty".to_string(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "@hourly" => return Ok("0 * * * *".to_string()),
        "@daily" => return Ok("0 0 * * *".to_string()),
        "@weekdays" => return Ok("0 0 * * 1-5".to_string()),
        "@weekends" => return Ok("0 0 * * 0,6".to_string()),
        _ => {}
    }
    if let Some(rest) = lower.strip_prefix("daily@") {
        let (hour, minute) = parse_hh_mm(rest)?;
        return Ok(format!("{minute} {hour} * * *"));
    }
    if let Some(rest) = lower.strip_prefix("weekdays@") {
        let (hour, minute) = parse_hh_mm(rest)?;
        return Ok(format!("{minute} {hour} * * 1-5"));
    }
    if let Some(rest) = lower.strip_prefix("weekends@") {
        let (hour, minute) = parse_hh_mm(rest)?;
        return Ok(format!("{minute} {hour} * * 0,6"));
    }
    if let Some(rest) = lower.strip_prefix("hourly@") {
        let minute = parse_two_digits(rest, 59, "minute")?;
        return Ok(format!("{minute} * * * *"));
    }
    validate_cron(trimmed)
}

#[cfg(test)]
mod catchup_tests;
#[cfg(test)]
mod dst_tests;
#[cfg(test)]
mod tests;
