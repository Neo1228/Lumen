//! Schedule parsing, timezone offsets and missed-run catch-up.

use super::*;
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
