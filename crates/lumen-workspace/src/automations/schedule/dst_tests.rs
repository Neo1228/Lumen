//! Cron across daylight-saving changes, month ends and leap days, against real tz database zones.

use super::cron::Cron;
use crate::automations::zone::Zone;
use crate::automations::zone::civil::{civil_from_days, days_from_civil};
use std::sync::Arc;

/// Unix seconds of a UTC civil time.
fn utc(year: i64, month: u32, day: u32, hour: i64, minute: i64) -> i64 {
    days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60
}

fn cron(zone: &str, fields: &str) -> (Cron, Arc<Zone>) {
    let zone = match Zone::load(zone) {
        Ok(zone) => zone,
        Err(err) => panic!("{zone}: {err}"),
    };
    match Cron::compile(fields, Arc::clone(&zone)) {
        Ok(cron) => (cron, zone),
        Err(err) => panic!("{fields}: {err}"),
    }
}

/// Firings, as unix seconds, in the UTC window `[from, to)`.
fn fires(cron: &Cron, from: i64, to: i64) -> Vec<i64> {
    cron.fires_between(from / 60 - 1, to / 60 - 1)
        .into_iter()
        .map(|minute| minute * 60)
        .collect()
}

/// Local `(year, month, day, hour, minute)` of an instant in `zone`.
fn local(zone: &Zone, unix: i64) -> (i64, u32, u32, i64, i64) {
    let wall = unix + i64::from(zone.offset_at(unix));
    let (year, month, day) = civil_from_days(wall.div_euclid(86_400));
    let seconds = wall.rem_euclid(86_400);
    (year, month, day, seconds / 3_600, seconds % 3_600 / 60)
}

#[test]
fn spring_forward_gap_runs_a_fixed_time_once_right_after_the_gap() {
    let (cron, _) = cron("America/New_York", "30 2 * * *");
    // 2025-03-08 .. 03-10: 02:30 EST, then (02:30 does not exist) 03:00 EDT, then 02:30 EDT.
    let got = fires(&cron, utc(2025, 3, 8, 0, 0), utc(2025, 3, 11, 0, 0));
    assert_eq!(
        got,
        vec![
            utc(2025, 3, 8, 7, 30),  // 02:30 EST
            utc(2025, 3, 9, 7, 0),   // 03:00 EDT: the gap ended, the swallowed slot runs now
            utc(2025, 3, 10, 6, 30), // 02:30 EDT
        ]
    );
}

#[test]
fn fall_back_overlap_runs_a_fixed_time_on_the_first_pass_only() {
    let (cron, _) = cron("America/New_York", "30 1 * * *");
    let got = fires(&cron, utc(2025, 11, 1, 0, 0), utc(2025, 11, 4, 0, 0));
    assert_eq!(
        got,
        vec![
            utc(2025, 11, 1, 5, 30), // 01:30 EDT
            utc(2025, 11, 2, 5, 30), // 01:30 EDT (first pass); 06:30 UTC (01:30 EST) is skipped
            utc(2025, 11, 3, 6, 30), // 01:30 EST
        ]
    );
}

#[test]
fn interval_schedules_keep_their_rhythm_through_both_changes() {
    let (hourly, _) = cron("America/New_York", "0 * * * *");
    // Local day 2025-03-09 has 23 hours, 2025-11-02 has 25.
    let spring = fires(&hourly, utc(2025, 3, 9, 5, 0), utc(2025, 3, 10, 4, 0));
    assert_eq!(spring.len(), 23);
    let fall = fires(&hourly, utc(2025, 11, 2, 4, 0), utc(2025, 11, 3, 5, 0));
    assert_eq!(fall.len(), 25);
    // Every real hour fires exactly once: gaps between fires are always one hour.
    assert!(fall.windows(2).all(|pair| pair[1] - pair[0] == 3_600));
}

#[test]
fn europe_london_changes_on_the_last_sunday() {
    let (cron, _) = cron("Europe/London", "30 1 * * *");
    // 2025-03-30: 01:30 does not exist (01:00 GMT -> 02:00 BST) -> runs at 02:00 BST = 01:00 UTC.
    assert_eq!(
        fires(&cron, utc(2025, 3, 30, 0, 0), utc(2025, 3, 31, 0, 0)),
        vec![utc(2025, 3, 30, 1, 0)]
    );
    // 2025-10-26: 01:30 BST (00:30 UTC) happens first; 01:30 GMT (01:30 UTC) is the repeat.
    assert_eq!(
        fires(&cron, utc(2025, 10, 25, 23, 0), utc(2025, 10, 27, 0, 0)),
        vec![utc(2025, 10, 26, 0, 30)]
    );
}

#[test]
fn seoul_has_no_changes_and_fires_at_the_same_utc_time_all_year() {
    let (cron, _) = cron("Asia/Seoul", "0 9 * * *");
    let got = fires(&cron, utc(2025, 1, 1, 0, 0), utc(2026, 1, 1, 0, 0));
    assert_eq!(got.len(), 365);
    assert!(
        got.iter().all(|at| at.rem_euclid(86_400) == 0),
        "09:00 KST is 00:00 UTC"
    );
}

#[test]
fn lord_howe_shifts_by_thirty_minutes() {
    // Spring: 02:00 +10:30 -> 02:30 +11 on 2025-10-05. 02:15 does not exist: runs at 02:30.
    let (gap, _) = cron("Australia/Lord_Howe", "15 2 * * *");
    assert_eq!(
        fires(&gap, utc(2025, 10, 4, 12, 0), utc(2025, 10, 5, 12, 0)),
        vec![utc(2025, 10, 4, 15, 30)]
    );
    // Autumn: 02:00 +11 -> 01:30 +10:30 on 2025-04-06; 01:45 happens twice, first pass only.
    let (overlap, zone) = cron("Australia/Lord_Howe", "45 1 * * *");
    let got = fires(&overlap, utc(2025, 4, 5, 12, 0), utc(2025, 4, 6, 12, 0));
    assert_eq!(got, vec![utc(2025, 4, 5, 14, 45)]); // 01:45 +11; 01:45 +10:30 (15:15 UTC) is the repeat
    assert_eq!(local(&zone, got[0]), (2025, 4, 6, 1, 45));
    // An every-15-minutes schedule is unaffected by the half-hour shift: one fire per real quarter hour.
    let (quarter, _) = cron("Australia/Lord_Howe", "*/15 * * * *");
    let day = fires(&quarter, utc(2025, 4, 5, 12, 0), utc(2025, 4, 6, 12, 0));
    assert_eq!(day.len(), 96);
}

#[test]
fn a_fixed_time_fires_exactly_once_per_local_day_in_every_zone() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    let zones = [
        "America/New_York",
        "Europe/London",
        "Asia/Seoul",
        "Australia/Lord_Howe",
        "Australia/Sydney",
        "Asia/Kathmandu",
        "America/St_Johns",
    ];
    for zone_name in zones {
        for _case in 0..12 {
            let (hour, minute) = (next(24), next(60));
            let (cron, zone) = cron(zone_name, &format!("{minute} {hour} * * *"));
            let got = fires(&cron, utc(2025, 1, 1, 0, 0), utc(2026, 1, 3, 0, 0));
            let mut days: Vec<(i64, u32, u32)> = got
                .iter()
                .map(|at| {
                    let (year, month, day, ..) = local(&zone, *at);
                    (year, month, day)
                })
                .collect();
            let total = days.len();
            days.dedup();
            assert_eq!(
                days.len(),
                total,
                "{zone_name} {hour}:{minute} fired twice in a local day"
            );
            assert!(
                total >= 363,
                "{zone_name} {hour:02}:{minute:02} fired {total} times over a year"
            );
            // When the slot exists on the wall clock the run is exactly on it; otherwise it is later.
            for at in &got {
                let (.., h, m) = local(&zone, *at);
                assert!(
                    (h, m) == (hour as i64, minute as i64)
                        || (h * 60 + m) > (hour * 60 + minute) as i64,
                    "{zone_name}: fired at {h}:{m}, wanted {hour}:{minute}"
                );
            }
        }
    }
}

#[test]
fn quarter_hour_schedules_fire_every_real_quarter_hour() {
    for zone_name in [
        "America/New_York",
        "Europe/London",
        "Australia/Lord_Howe",
        "Asia/Kathmandu",
    ] {
        let (cron, _) = cron(zone_name, "*/15 * * * *");
        let got = fires(&cron, utc(2025, 1, 1, 0, 0), utc(2026, 1, 1, 0, 0));
        assert_eq!(got.len(), 365 * 96, "{zone_name}");
        assert!(
            got.windows(2).all(|pair| pair[1] - pair[0] == 900),
            "{zone_name}"
        );
    }
}

#[test]
fn next_after_agrees_with_a_scan_of_the_same_window() {
    let (cron, _) = cron("America/New_York", "30 2 8-14 3,11 0");
    for start in (utc(2025, 1, 1, 0, 0)..utc(2026, 12, 31, 0, 0)).step_by(86_400 * 11 + 3_600) {
        let minute = start / 60;
        let scanned = cron
            .fires_between(minute, minute + 400 * 1_440)
            .first()
            .copied();
        assert_eq!(
            cron.next_after(minute, 400 * 1_440),
            scanned,
            "from {start}"
        );
    }
}

#[test]
fn month_ends_and_leap_days() {
    let (cron31, _) = cron("UTC", "0 0 31 * *");
    let year = fires(&cron31, utc(2025, 1, 1, 0, 0), utc(2026, 1, 1, 0, 0));
    assert_eq!(year.len(), 7, "Jan Mar May Jul Aug Oct Dec");
    let (cron30, _) = cron("UTC", "0 0 30 * *");
    assert_eq!(
        fires(&cron30, utc(2025, 1, 1, 0, 0), utc(2026, 1, 1, 0, 0)).len(),
        11,
        "every month but February"
    );
    let (leap, _) = cron("UTC", "0 0 29 2 *");
    let leap_years = |from: i64, to: i64| -> Vec<i64> {
        fires(&leap, utc(from, 1, 1, 0, 0), utc(to, 1, 1, 0, 0))
            .into_iter()
            .map(|at| civil_from_days(at.div_euclid(86_400)).0)
            .collect()
    };
    assert_eq!(leap_years(2023, 2034), vec![2024, 2028, 2032]);
    assert_eq!(
        leap_years(2095, 2105),
        vec![2096, 2104],
        "2100 is not a leap year"
    );
    // The first leap day after 2096-03-01 is 2104, found by next_after across the 2100 gap.
    let next = leap.next_after(utc(2096, 3, 1, 0, 0) / 60, 9 * 366 * 1_440);
    assert_eq!(next, Some(utc(2104, 2, 29, 0, 0) / 60));
}

#[test]
fn a_day_of_month_and_weekday_both_restricted_fire_on_either() {
    // Standard cron: `0 0 13 * 5` fires on every 13th and on every Friday.
    let (friday, _) = cron("UTC", "0 0 13 * 5");
    let got = fires(&friday, utc(2025, 6, 1, 0, 0), utc(2025, 7, 1, 0, 0));
    assert_eq!(
        got.len(),
        4,
        "Fridays 6, 13, 20, 27; the 13th is one of them and fires once"
    );
    let (both, _) = cron("UTC", "0 0 13 * 4");
    // Thursdays 5, 12, 19, 26 plus the 13th.
    assert_eq!(
        fires(&both, utc(2025, 6, 1, 0, 0), utc(2025, 7, 1, 0, 0)).len(),
        5
    );
}
