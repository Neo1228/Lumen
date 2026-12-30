//! Proleptic Gregorian calendar arithmetic on day numbers (days since 1970-01-01), after Howard
//! Hinnant's `days_from_civil` and `civil_from_days`.

/// Days since 1970-01-01 of a civil date.
#[must_use]
pub const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month_index = ((month + 9) % 12) as i64;
    let doy = (153 * month_index + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil `(year, month, day)` of a day number.
#[must_use]
pub const fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year_estimate = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 {
        year_estimate + 1
    } else {
        year_estimate
    };
    (year, month as u32, day as u32)
}

/// Whether `year` has a 29 February.
#[must_use]
pub const fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Days in `month` (1-12) of `year`.
#[must_use]
pub const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Weekday of a day number, 0 = Sunday.
#[must_use]
pub const fn weekday_of(days_since_epoch: i64) -> u32 {
    (days_since_epoch + 4).rem_euclid(7) as u32
}

/// Unix seconds of an ISO-8601 / RFC 3339 timestamp such as `2026-12-19T10:00:00Z`,
/// `2026-12-19 19:00+09:00` or one with a fraction. A missing zone means UTC, missing minutes or
/// seconds mean zero. `None` for anything else, or for a field out of range.
#[must_use]
pub fn parse_iso8601(text: &str) -> Option<i64> {
    let (date, rest) = text.trim().split_once(['T', ' '])?;
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: u32 = date.next()?.parse().ok()?;
    let day: u32 = date.next()?.parse().ok()?;
    let (clock, offset) = match rest.find(['Z', 'z', '+', '-']) {
        Some(at) if rest[at..].starts_with(['Z', 'z']) => (&rest[..at], 0),
        Some(at) => {
            let sign = if rest[at..].starts_with('-') { -1 } else { 1 };
            let digits: String = rest[at + 1..]
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            let hours: i64 = digits.get(..2)?.parse().ok()?;
            let minutes: i64 = digits.get(2..4).unwrap_or("00").parse().ok()?;
            (&rest[..at], sign * (hours * 3600 + minutes * 60))
        }
        None => (rest, 0),
    };
    let mut clock = clock.split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next().unwrap_or("0").parse().ok()?;
    let second: i64 = clock
        .next()
        .and_then(|text| text.split('.').next())
        .unwrap_or("0")
        .parse()
        .ok()?;
    let in_range = (0..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..=23).contains(&hour)
        && (0..=59).contains(&minute)
        && (0..=60).contains(&second);
    in_range.then(|| {
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates_round_trip() {
        for (days, date) in [
            (0, (1970, 1, 1)),
            (-1, (1969, 12, 31)),
            (11_016, (2000, 2, 29)),
            (20_816, (2026, 12, 29)),
        ] {
            assert_eq!(civil_from_days(days), date);
            assert_eq!(days_from_civil(date.0, date.1, date.2), days);
        }
    }

    /// Release feeds, forge task pages and rate-limit reset headers.
    #[test]
    fn iso8601_table() {
        for (input, expected) in [
            ("1970-01-01T00:00:00Z", Some(0)),
            ("2000-03-01T00:00:01.5Z", Some(951_868_801)),
            ("2026-12-19T14:05:00Z", Some(1_797_689_100)),
            (" 2026-12-19 14:05:00.250Z ", Some(1_797_689_100)),
            ("2026-12-19T23:05:00+09:00", Some(1_797_689_100)),
            ("2026-12-19T09:05:00-05:00", Some(1_797_689_100)),
            ("2026-12-19T23:05+0900", Some(1_797_689_100)),
            ("2026-12-19T14:05:00", Some(1_797_689_100)),
            ("1969-12-31T23:59:59Z", Some(-1)),
            ("2026-13-01T00:00:00Z", None),
            ("2026-12-19T24:00:00Z", None),
            ("999999999999-01-01T00:00:00Z", None),
            ("garbage", None),
            ("", None),
        ] {
            assert_eq!(parse_iso8601(input), expected, "{input}");
        }
    }

    #[test]
    fn month_lengths_and_weekdays() {
        for (year, month, days) in [
            (2024, 2, 29),
            (2026, 2, 28),
            (1900, 2, 28),
            (2000, 2, 29),
            (2026, 4, 30),
            (2026, 12, 31),
        ] {
            assert_eq!(days_in_month(year, month), days, "{year}-{month}");
        }
        // 1970-01-01 was a Thursday, the day before it a Wednesday.
        assert_eq!((weekday_of(0), weekday_of(-1), weekday_of(3)), (4, 3, 0));
    }
}
