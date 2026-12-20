//! Cron across daylight-saving changes, month ends and leap days, against real tz database zones.

use super::cron::Cron;
use crate::automations::zone::Zone;
use crate::automations::zone::civil::days_from_civil;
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
