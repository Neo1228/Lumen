//! Proleptic Gregorian calendar arithmetic on day numbers (days since 1970-01-01).

pub(crate) const fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub(crate) fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub(crate) use lumen_common::civil::{civil_from_days, days_from_civil};

/// 0 = Sunday.
pub(crate) const fn weekday_of(days_since_epoch: i64) -> u32 {
    (days_since_epoch + 4).rem_euclid(7) as u32
}
