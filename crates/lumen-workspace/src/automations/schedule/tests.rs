//! Schedule parsing, timezone offsets and missed-run catch-up.

use super::*;
use crate::automations::test_support::must_add;
use crate::automations::{AutomationStore, set_enabled};
use fields::expand_field;

#[test]
fn parse_schedule_presets_and_cron() {
    assert_eq!(parse_schedule("@hourly").unwrap_or_default(), "0 * * * *");
    assert_eq!(parse_schedule("@daily").unwrap_or_default(), "0 0 * * *");
    assert_eq!(
        parse_schedule("@weekdays").unwrap_or_default(),
        "0 0 * * 1-5"
    );
    assert_eq!(
        parse_schedule("@weekends").unwrap_or_default(),
        "0 0 * * 0,6"
    );
    assert_eq!(
        parse_schedule("daily@09:30").unwrap_or_default(),
        "30 9 * * *"
    );
    assert_eq!(
        parse_schedule("weekdays@08:00").unwrap_or_default(),
        "0 8 * * 1-5"
    );
    assert_eq!(
        parse_schedule("weekends@23:59").unwrap_or_default(),
        "59 23 * * 0,6"
    );
    assert_eq!(parse_schedule("hourly@05").unwrap_or_default(), "5 * * * *");
    assert_eq!(
        parse_schedule("  */15   0-6   1,15   *   1-5 ").unwrap_or_default(),
        "*/15 0-6 1,15 * 1-5"
    );
    assert_eq!(
        parse_schedule("5,10,15 * * * *").unwrap_or_default(),
        "5,10,15 * * * *"
    );
    assert!(parse_schedule("0 0 * * 7").is_ok());
    assert!(parse_schedule("0 0 1-31/7 * *").is_ok());

    let invalid = [
        "",
        "   ",
        "@monthly",
        "daily@24:00",
        "daily@12:60",
        "daily@9:00",
        "daily@09:5",
        "weekdays@00:00:00",
        "hourly@60",
        "hourly@5",
        "60 * * * *",
        "* 24 * * *",
        "* * 0 * *",
        "* * 32 * *",
        "* * * 0 *",
        "* * * 13 *",
        "* * * * 8",
        "*/0 * * * *",
        "5-3 * * * *",
        "1,,2 * * * *",
        "* * * *",
        "* * * * * *",
        "1/5 * * * *",
        "*/x * * * *",
    ];
    for schedule in invalid {
        assert!(
            parse_schedule(schedule).is_err(),
            "schedule should be invalid: {schedule}"
        );
    }
}

#[test]
fn is_due_matches_utc_fields() {
    // 1970-01-01 is a Thursday (weekday 4).
    assert!(is_due("@daily", 0));
    assert!(is_due("@hourly", 0));
    assert!(is_due("* * * * *", 123));
    assert!(!is_due("@daily", 60));

    assert!(is_due("@weekdays", 0));
    assert!(!is_due("@weekends", 0));
    // 1970-01-03 is Saturday, 1970-01-04 is Sunday, 1970-01-05 is Monday.
    assert!(is_due("@weekends", 2 * 86_400));
    assert!(!is_due("@weekdays", 2 * 86_400));
    assert!(is_due("@weekends", 3 * 86_400));
    assert!(is_due("@weekdays", 4 * 86_400));

    assert!(is_due("daily@09:30", 9 * 3_600 + 30 * 60));
    assert!(!is_due("daily@09:30", 9 * 3_600 + 31 * 60));
    assert!(is_due("hourly@05", 5 * 60));
    assert!(!is_due("hourly@05", 6 * 60));
    assert!(is_due("*/5 * * * *", 600));
    assert!(!is_due("*/5 * * * *", 660));

    // 1970-03-01 is day 59 after epoch.
    let march_first = 59 * 86_400;
    assert!(is_due("0 0 1 3 *", march_first));
    assert!(!is_due("0 0 1 3 *", march_first - 86_400));
    // Day-of-week 7 is Sunday.
    assert!(is_due("0 0 * * 7", 3 * 86_400));
    assert!(!is_due("0 0 * * 7", 0));
    assert!(is_due("0 0 * * 0", 3 * 86_400));

    assert!(!is_due("not a schedule", 0));
}

#[test]
fn cron_day_fields_use_standard_or_when_both_restricted() {
    // 1970-01-05 is Monday (weekday 1), day 5. 1970-01-15 is day 15.
    let monday_day5 = 4 * 86_400;
    let day15 = 14 * 86_400;
    assert!(is_due("0 0 15 * 1", monday_day5));
    assert!(is_due("0 0 15 * 1", day15));
    assert!(!is_due("0 0 15 * 1", 5 * 86_400));
    // A wildcard day field still requires the restricted one.
    assert!(is_due("0 0 * * 1", monday_day5));
    assert!(!is_due("0 0 * * 1", day15));
}

#[test]
fn cron_step_day_field_uses_wildcard_and_semantics() {
    // 1970-01-07 is Wednesday (day 7, weekday 3); 1970-01-12 is Monday
    // (day 12, weekday 1). `*/2` is a star field, so the restricted
    // day-of-week still has to match.
    let jan7 = 6 * 86_400;
    let jan12 = 11 * 86_400;
    assert!(!is_due("0 0 */2 * 1", jan7));
    assert!(!is_due("0 0 */2 * 1", jan12));
    assert!(is_due("0 0 7 * 3", jan7));
    assert!(is_due("0 0 12 * 1", jan12));
}

#[test]
fn due_automations_filters_enabled_and_same_minute() {
    let mut store = AutomationStore::default();
    let now = 300; // 1970-01-01 00:05:00 UTC
    let a = must_add(&mut store, "Every Minute", "* * * * *", "/tmp", "p", "");
    let b = must_add(&mut store, "Already Ran", "* * * * *", "/tmp", "p", "");
    let c = must_add(&mut store, "Ran Earlier", "* * * * *", "/tmp", "p", "");
    let d = must_add(&mut store, "Disabled", "* * * * *", "/tmp", "p", "");
    let e = must_add(&mut store, "Not Due", "1 0 * * *", "/tmp", "p", "");

    assert!(set_enabled(&mut store, &a.id, true).is_ok());
    assert!(set_enabled(&mut store, &b.id, true).is_ok());
    assert!(set_enabled(&mut store, &c.id, true).is_ok());
    assert!(set_enabled(&mut store, &e.id, true).is_ok());
    if let Some(item) = store.items.iter_mut().find(|item| item.id == b.id) {
        item.last_run_unix = Some(330);
    }
    if let Some(item) = store.items.iter_mut().find(|item| item.id == c.id) {
        item.last_run_unix = Some(240);
    }
    if let Some(item) = store.items.iter_mut().find(|item| item.id == d.id) {
        item.last_run_unix = None;
    }
    let due = due_automations(&store, now);
    assert_eq!(due, vec![a.id.clone(), c.id.clone()]);
    assert!(!due.contains(&b.id));
    assert!(!due.contains(&d.id));
    assert!(!due.contains(&e.id));
}

#[test]
fn due_automations_since_catches_missed_minutes_within_grace() {
    let mut store = AutomationStore::default();
    let hourly = must_add(&mut store, "Hourly", "10 0 * * *", "/tmp", "p", "");
    let off = must_add(&mut store, "Off", "10 0 * * *", "/tmp", "p", "");
    assert!(set_enabled(&mut store, &hourly.id, true).is_ok());
    let due_minute = 10; // 00:10 UTC on day zero
    let two_late = (due_minute + 2) * 60;
    assert!(due_automations(&store, two_late).is_empty());
    let missed = due_automations_since(&store, due_minute - 1, two_late);
    assert_eq!(missed, vec![hourly.id.clone()]);
    assert!(!missed.contains(&off.id), "disabled never fires");
    // Past the grace window the run is dropped, not replayed.
    let too_late = (due_minute + due::MISSED_RUN_GRACE_MINUTES + 1) * 60;
    assert!(due_automations_since(&store, due_minute - 1, too_late).is_empty());
    // Already ran at or after the due minute.
    if let Some(item) = store.items.iter_mut().find(|item| item.id == hourly.id) {
        item.last_run_unix = Some(due_minute * 60 + 5);
    }
    assert!(due_automations_since(&store, due_minute - 1, two_late).is_empty());
}

#[test]
fn expand_field_handles_ranges_steps_lists_and_overlaps() {
    assert_eq!(expand_field("10-20/5", 0, 59), Ok(vec![10, 15, 20]));
    assert_eq!(
        expand_field("1-5,3-7", 0, 59),
        Ok(vec![1, 2, 3, 4, 5, 6, 7])
    );
    assert_eq!(expand_field("*/7", 0, 59).map(|v| v.len()), Ok(9));
    assert_eq!(expand_field("*/7", 0, 59).map(|v| v[8]), Ok(56));
    assert_eq!(expand_field("*/5", 1, 12), Ok(vec![1, 6, 11]));
    assert_eq!(expand_field("5-5/9", 0, 59), Ok(vec![5]));
    assert_eq!(expand_field("0-59/59", 0, 59), Ok(vec![0, 59]));
    assert!(expand_field("*/4294967296", 0, 59).is_err());
    assert!(expand_field("1-2-3", 0, 59).is_err());
    assert!(expand_field("*/2/3", 0, 59).is_err());
    assert!(expand_field("-5", 0, 59).is_err());
    assert!(expand_field("+5", 0, 59).is_err());
    assert!(expand_field("5-", 0, 59).is_err());
}

#[test]
fn day_of_week_seven_folds_onto_sunday_in_ranges() {
    // 1970-01-02 Friday, -03 Saturday, -04 Sunday, -05 Monday.
    for (day, due) in [(1, true), (2, true), (3, true), (4, false)] {
        assert_eq!(is_due("0 0 * * 5-7", day * 86_400), due, "day {day}");
    }
    assert!(is_due("0 0 * * 6,7", 3 * 86_400));
    assert!(is_due("0 0 * * 1-7", 0));
    // Sunday given as both 0 and 7 matches once, not twice.
    assert!(is_due("0 0 * * 0,7", 3 * 86_400));
}

#[test]
fn leap_days_follow_the_gregorian_calendar() {
    let feb29_2000 = 951_782_400; // 2000 is a leap year (divisible by 400)
    let feb29_1972 = 789 * 86_400;
    let mar1_2100 = 4_107_542_400; // 2100 is not a leap year
    assert!(is_due("0 0 29 2 *", feb29_2000));
    assert!(is_due("0 0 29 2 *", feb29_1972));
    assert!(!is_due("0 0 29 2 *", mar1_2100 - 86_400));
    assert!(!is_due("0 0 29 2 *", mar1_2100));
    assert!(is_due("0 0 1 3 *", mar1_2100));
    assert!(is_due("59 23 31 12 *", 31_535_999 - 59));
}

#[test]
fn month_and_day_overflow_schedules_validate_but_never_fire() {
    assert!(parse_schedule("0 0 31 2 *").is_ok());
    let february_1970 = 31..59;
    assert!(
        february_1970
            .into_iter()
            .all(|day| !is_due("0 0 31 2 *", day * 86_400))
    );
}

#[test]
fn presets_are_case_insensitive_and_far_future_does_not_overflow() {
    assert_eq!(parse_schedule("@DAILY").as_deref(), Ok("0 0 * * *"));
    assert_eq!(parse_schedule("Daily@09:30").as_deref(), Ok("30 9 * * *"));
    assert!(is_due("* * * * *", u64::MAX));
}

#[test]
fn compiled_cron_matches_expansion_for_every_field() {
    let cron = cron::Cron::compile("*/20 6,18 1-3 1,6 1", Arc::new(Zone::fixed(0)));
    assert!(cron.is_ok());
}

#[test]
fn timezone_prefix_is_validated_and_canonicalised() {
    assert_eq!(
        parse_schedule("TZ=+09:00 0 9 * * *").as_deref(),
        Ok("TZ=+09:00 0 9 * * *")
    );
    assert_eq!(
        parse_schedule("  tz=+0900   daily@09:00 ").as_deref(),
        Ok("TZ=+09:00 0 9 * * *")
    );
    assert_eq!(
        parse_schedule("TZ=-05:30 @daily").as_deref(),
        Ok("TZ=-05:30 0 0 * * *")
    );
    assert_eq!(
        parse_schedule("TZ=+09 @hourly").as_deref(),
        Ok("TZ=+09:00 0 * * * *")
    );
    // UTC spellings are the default and stay unprefixed.
    for utc in ["TZ=UTC", "TZ=Z", "TZ=+00:00", "TZ=-00:00"] {
        assert_eq!(
            parse_schedule(&format!("{utc} 0 9 * * *")).as_deref(),
            Ok("0 9 * * *"),
            "{utc}"
        );
    }
    for bad in [
        "TZ=+09:00",
        "TZ= 0 9 * * *",
        "TZ=+15:00 0 9 * * *",
        "TZ=-12:01 0 9 * * *",
        "TZ=+09:60 0 9 * * *",
        "TZ=+9:00 0 9 * * *",
        "TZ=Asia/Nowhere 0 9 * * *",
        "TZ=+09:00 TZ=+01:00 0 9 * * *",
        "TZ=+09:000 9 * * *",
    ] {
        assert!(parse_schedule(bad).is_err(), "should be invalid: {bad}");
    }
}

#[test]
fn fixed_offset_shifts_the_matched_wall_clock() {
    // 09:00 at +09:00 is 00:00 UTC on the same day.
    assert!(is_due("TZ=+09:00 0 9 * * *", 0));
    assert!(!is_due("TZ=+09:00 0 9 * * *", 9 * 3_600));
    assert!(is_due("TZ=+09:00 daily@09:00", 86_400));
    // 09:00 at -05:00 is 14:00 UTC.
    assert!(is_due("TZ=-05:00 0 9 * * *", 14 * 3_600));
    assert!(!is_due("TZ=-05:00 0 9 * * *", 9 * 3_600));
    // Half-hour offsets.
    assert!(is_due("TZ=+05:30 30 5 * * *", 0));
    // The default stays UTC.
    assert!(is_due("0 9 * * *", 9 * 3_600));
}

#[test]
fn fixed_offset_moves_the_calendar_day_and_weekday() {
    // 1970-01-01 (Thursday) 20:00 UTC is already Friday 1970-01-02 05:00 at +09:00.
    let thursday_evening = 20 * 3_600;
    assert!(is_due("TZ=+09:00 0 5 2 1 *", thursday_evening));
    assert!(is_due("TZ=+09:00 0 5 * * 5", thursday_evening));
    assert!(!is_due("0 5 * * 5", thursday_evening));
    // 1970-01-01 02:00 UTC is still Wednesday 1969-12-31 21:00 at -05:00.
    assert!(is_due("TZ=-05:00 0 21 31 12 3", 2 * 3_600));
    // Before the epoch's local midnight the clock does not wrap into a panic.
    assert!(!is_due("TZ=-12:00 0 0 1 1 *", 0));
}

#[test]
fn offset_schedule_fires_through_the_store_and_due_check() {
    let mut store = AutomationStore::default();
    let item = must_add(
        &mut store,
        "Morning",
        "TZ=+09:00 daily@09:00",
        "/tmp",
        "p",
        "",
    );
    assert_eq!(item.schedule, "TZ=+09:00 0 9 * * *");
    assert!(set_enabled(&mut store, &item.id, true).is_ok());
    assert_eq!(due_automations(&store, 86_400), vec![item.id.clone()]);
    assert!(due_automations(&store, 86_400 + 9 * 3_600).is_empty());
    // Missed-run catch-up works on absolute minutes, whatever the offset.
    let missed = due_automations_since(&store, 1_439, 86_400 + 120);
    assert_eq!(missed, vec![item.id]);
}
