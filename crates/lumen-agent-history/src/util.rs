//! Parsing and file helpers shared by scanners.

use std::fs;
use std::io::Read;
use std::path::Path;

use serde_json::Value;

/// Read at most `cap` bytes from the head of `path`.
pub(crate) fn read_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Collapse whitespace, drop control characters and cap the title.
pub(crate) fn title_text(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (index, ch) in collapsed.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// A useful first-prompt title: skip empty and harness-injected angle-bracket envelopes.
pub(crate) fn prompt_title(text: &str, max_chars: usize) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') || trimmed.starts_with('/') {
        return None;
    }
    Some(title_text(trimmed, max_chars))
}

/// String field of an object.
pub(crate) fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// First string among several candidate keys.
pub(crate) fn str_any<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| str_of(value, key))
}

/// Integer field, accepting numeric strings and floats.
pub(crate) fn u64_of(value: &Value, key: &str) -> Option<u64> {
    let raw = value.get(key)?;
    if let Some(number) = raw.as_u64() {
        return Some(number);
    }
    if let Some(number) = raw.as_f64() {
        return (number >= 0.0).then_some(number as u64);
    }
    raw.as_str().and_then(|text| text.trim().parse().ok())
}

/// Nested field lookup (`a.b`).
pub(crate) fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

/// Text of a message content value: plain string, or array of text blocks.
pub(crate) fn content_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                let kind = item.get("type").and_then(Value::as_str).unwrap_or("text");
                if kind == "text" || kind == "input_text" || kind == "output_text" {
                    item.get("text").and_then(Value::as_str).map(str::to_owned)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(map) => map
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// Parse an RFC 3339 timestamp to Unix seconds. Accepts `Z`, fractional seconds and offsets.
pub(crate) fn parse_iso_secs(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.len() < 19 {
        return None;
    }
    let date = &text[..10];
    let time = &text[11..19];
    let (year, month, day) = parse_date(date)?;
    let (hour, minute, second) = parse_time(time)?;
    let mut secs = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    let rest = &text[19..];
    let rest = rest.split('.').next().unwrap_or("");
    if rest.starts_with('+') || rest.starts_with('-') {
        let sign = if rest.starts_with('-') { -1_i64 } else { 1_i64 };
        let digits: String = rest[1..].chars().filter(char::is_ascii_digit).collect();
        if digits.len() >= 4 {
            let hours = digits[..2].parse::<i64>().ok()?;
            let minutes = digits[2..4].parse::<i64>().ok()?;
            secs -= sign * (hours * 3_600 + minutes * 60);
        }
    }
    u64::try_from(secs).ok()
}

/// Parse a millisecond Unix epoch into seconds.
pub(crate) fn millis_to_secs(value: u64) -> u64 {
    if value > 100_000_000_000 {
        value / 1_000
    } else {
        value
    }
}

fn parse_date(date: &str) -> Option<(i64, i64, i64)> {
    let mut parts = date.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    (1..=12).contains(&month).then_some(())?;
    (1..=31).contains(&day).then_some(())?;
    Some((year, month, day))
}

fn parse_time(time: &str) -> Option<(i64, i64, i64)> {
    let mut parts = time.split(':');
    let hour = parts.next()?.parse().ok()?;
    let minute = parts.next()?.parse().ok()?;
    let second = parts.next()?.parse().ok()?;
    Some((hour, minute, second))
}

/// Days since 1970-01-01 from a civil date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Iterate valid JSON object lines of a byte buffer, bounded by `max_lines`.
pub(crate) fn json_lines(bytes: &[u8]) -> impl Iterator<Item = Value> + '_ {
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
}

/// `YYYY-MM-DD` UTC date for Unix seconds.
pub(crate) fn utc_date(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}
