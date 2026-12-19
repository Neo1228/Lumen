//! Locale-aware numbers, dates and relative times without external crates.

use super::{Arg, Language};

/// Group the digits of a non-negative decimal integer string (`1234567` -> `1,234,567`).
fn group_digits(digits: &str) -> String {
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A signed integer in the language's grouping convention.
pub fn format_number(language: Language, value: i64) -> String {
    let raw = value.unsigned_abs().to_string();
    let grouped = match language {
        Language::En | Language::Ko => group_digits(&raw),
    };
    if value < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// A decimal with `decimals` fraction digits and a grouped integer part.
pub fn format_float(language: Language, value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let fixed = format!("{value:.decimals$}");
    let (sign, rest) = match fixed.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", fixed.as_str()),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (rest, None),
    };
    let whole_grouped = match language {
        Language::En | Language::Ko => group_digits(whole),
    };
    match fraction {
        Some(fraction) => format!("{sign}{whole_grouped}.{fraction}"),
        None => format!("{sign}{whole_grouped}"),
    }
}

/// Civil date from days since 1970-01-01 (proleptic Gregorian calendar).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = u64::try_from(z - era * 146_097).unwrap_or(0);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (year + i64::from(month <= 2), month, day)
}

fn split_unix(unix_secs: i64) -> (i64, u32, u32, u32, u32) {
    let days = unix_secs.div_euclid(86_400);
    let rem = unix_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = u32::try_from(rem / 3_600).unwrap_or(0);
    let minute = u32::try_from((rem % 3_600) / 60).unwrap_or(0);
    (year, month, day, hour, minute)
}

const EN_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A calendar date in the language's convention (UTC).
pub fn format_date(language: Language, unix_secs: i64) -> String {
    let (year, month, day, _, _) = split_unix(unix_secs);
    match language {
        Language::En => {
            let name = EN_MONTHS
                .get(usize::try_from(month.saturating_sub(1)).unwrap_or(0))
                .copied()
                .unwrap_or("");
            format!("{name} {day}, {year}")
        }
        Language::Ko => format!("{year}년 {month}월 {day}일"),
    }
}

/// A date and 24-hour time in the language's convention (UTC).
pub fn format_datetime(language: Language, unix_secs: i64) -> String {
    let (_, _, _, hour, minute) = split_unix(unix_secs);
    match language {
        Language::En => format!(
            "{} · {hour:02}:{minute:02}",
            format_date(language, unix_secs)
        ),
        Language::Ko => format!("{} {hour:02}:{minute:02}", format_date(language, unix_secs)),
    }
}

/// A clock time as 24-hour `HH:MM` (UTC).
pub fn format_time(unix_secs: i64) -> String {
    let (_, _, _, hour, minute) = split_unix(unix_secs);
    format!("{hour:02}:{minute:02}")
}

fn clock_12h(language: Language, hour: u32, minute: u32) -> String {
    let hour12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    match language {
        Language::En => format!(
            "{hour12}:{minute:02} {}",
            if hour < 12 { "AM" } else { "PM" }
        ),
        Language::Ko => format!(
            "{} {hour12}:{minute:02}",
            if hour < 12 { "오전" } else { "오후" }
        ),
    }
}

/// The time under a chat message: today's clock time, `Yesterday <time>` for the day before,
/// else the short date with the time (the year too when it is not the current one). `then_local`
/// and `now_local` are Unix seconds already shifted into the viewer's time zone.
pub fn message_time(language: Language, then_local: i64, now_local: i64) -> String {
    let (year, month, day, hour, minute) = split_unix(then_local);
    let clock = clock_12h(language, hour, minute);
    let today = now_local.div_euclid(86_400);
    let then_day = then_local.div_euclid(86_400);
    if then_day == today {
        return clock;
    }
    if then_day == today - 1 {
        return super::text_args(language, "time.yesterday_at", &[("time", Arg::Str(&clock))]);
    }
    let (now_year, ..) = split_unix(now_local);
    match language {
        Language::En => {
            let name = EN_MONTHS
                .get(usize::try_from(month.saturating_sub(1)).unwrap_or(0))
                .copied()
                .unwrap_or("");
            if year == now_year {
                format!("{name} {day}, {clock}")
            } else {
                format!("{name} {day}, {year}, {clock}")
            }
        }
        Language::Ko => {
            if year == now_year {
                format!("{month}월 {day}일 {clock}")
            } else {
                format!("{year}년 {month}월 {day}일 {clock}")
            }
        }
    }
}

/// A relative time between `then_secs` and `now_secs` in the largest fitting unit.
pub fn relative_time(language: Language, then_secs: i64, now_secs: i64) -> String {
    let delta = now_secs.saturating_sub(then_secs);
    let future = delta < 0;
    let seconds = delta.unsigned_abs();
    let pick = |id: &str, n: i64| super::text_args(language, id, &[("n", Arg::I64(n))]);
    if seconds < 45 {
        if future {
            return pick("time.in_moments", 0);
        }
        return super::text(language, "time.just_now");
    }
    let (id_minutes, id_hours, id_days, id_months, id_years) = if future {
        (
            "time.in_minutes",
            "time.in_hours",
            "time.in_days",
            "time.in_months",
            "time.in_years",
        )
    } else {
        (
            "time.minutes_ago",
            "time.hours_ago",
            "time.days_ago",
            "time.months_ago",
            "time.years_ago",
        )
    };
    let n_i64 = |divisor: u64| -> i64 { i64::try_from(seconds / divisor).unwrap_or(i64::MAX) };
    if seconds < 90 {
        pick(id_minutes, 1)
    } else if seconds < 45 * 60 {
        pick(id_minutes, n_i64(60).max(2))
    } else if seconds < 90 * 60 {
        pick(id_hours, 1)
    } else if seconds < 22 * 3_600 {
        pick(id_hours, n_i64(3_600).max(2))
    } else if seconds < 36 * 3_600 {
        pick(id_days, 1)
    } else if seconds < 30 * 86_400 {
        pick(id_days, n_i64(86_400).max(2))
    } else if seconds < 365 * 86_400 {
        pick(id_months, n_i64(30 * 86_400).max(1))
    } else if seconds < 2 * 365 * 86_400 {
        pick(id_years, 1)
    } else {
        pick(id_years, n_i64(365 * 86_400).max(2))
    }
}
