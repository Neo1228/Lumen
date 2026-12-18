//! Zone behaviour against a reference table of real transitions (UTC instants of the changes) and
//! against hand-built TZif images that do not depend on the host database.

use super::*;

/// `(zone, utc instant of the change, offset before, offset after)`, seconds east of UTC.
/// Instants are from the tz database computed with Python's `zoneinfo` (an independent reader of the same database).
pub(crate) const REFERENCE: &[(&str, i64, i32, i32)] = &[
    ("America/New_York", 1_741_503_600, -18_000, -14_400), // 2025-03-09 07:00 UTC (02:00 EST)
    ("America/New_York", 1_762_063_200, -14_400, -18_000), // 2025-11-02 06:00 UTC (02:00 EDT)
    ("America/New_York", 1_772_953_200, -18_000, -14_400), // 2026-03-08 07:00 UTC
    ("Europe/London", 1_743_296_400, 0, 3_600),            // 2025-03-30 01:00 UTC
    ("Europe/London", 1_761_440_400, 3_600, 0),            // 2025-10-26 01:00 UTC
    ("Australia/Lord_Howe", 1_743_865_200, 39_600, 37_800), // 2025-04-06 15:00 UTC: 02:00 +11 -> 01:30 +10:30
    ("Australia/Lord_Howe", 1_759_591_800, 37_800, 39_600), // 2025-10-04 15:30 UTC: 02:00 +10:30 -> 02:30 +11
    ("Australia/Lord_Howe", 1_775_314_800, 39_600, 37_800), // 2026-04-05 15:00 UTC
    ("Australia/Sydney", 1_759_593_600, 36_000, 39_600),    // 2025-10-04 16:00 UTC
    ("Europe/Berlin", 1_743_296_400, 3_600, 7_200),         // 2025-03-30 01:00 UTC
    ("America/Sao_Paulo", 1_550_368_800, -7_200, -10_800),  // 2019-02-17 02:00 -02: last DST end
];

/// Zones without any change in the years tested.
const NO_DST: &[(&str, i32)] = &[
    ("Asia/Seoul", 32_400),
    ("Asia/Kolkata", 19_800),
    ("Asia/Kathmandu", 20_700),
    ("UTC", 0),
    ("Asia/Tokyo", 32_400),
];

fn zone(name: &str) -> Arc<Zone> {
    match Zone::load(name) {
        Ok(zone) => zone,
        Err(err) => panic!("system tz database must provide {name}: {err}"),
    }
}

#[test]
fn reference_transitions_flip_the_offset_at_the_exact_second() {
    for (name, at, before, after) in REFERENCE {
        let zone = zone(name);
        assert_eq!(zone.offset_at(at - 1), *before, "{name} just before {at}");
        assert_eq!(zone.offset_at(*at), *after, "{name} at {at}");
        assert_eq!(
            zone.transition_at_or_before(at + 10),
            Some(Transition {
                at: *at,
                before: *before,
                after: *after
            }),
            "{name} {at}"
        );
    }
}

#[test]
fn zones_without_dst_never_change() {
    for (name, offset) in NO_DST {
        let zone = zone(name);
        for year_start in (1_700_000_000..1_900_000_000).step_by(3_000_000) {
            assert_eq!(zone.offset_at(year_start), *offset, "{name} {year_start}");
        }
    }
}

#[test]
fn far_future_years_follow_the_footer_rule() {
    // 2050 is past every explicit transition in a slim file: second Sunday of March, 07:00 UTC in New York.
    let new_york = zone("America/New_York");
    let march_2050 = 2_540_000_000; // 2050-06-..: summer
    assert_eq!(new_york.offset_at(march_2050), -14_400);
    assert_eq!(new_york.offset_at(2_555_000_000), -18_000); // 2050-12
    let lord_howe = zone("Australia/Lord_Howe");
    assert_eq!(lord_howe.offset_at(2_555_000_000), 39_600); // southern summer
    assert_eq!(lord_howe.offset_at(2_540_000_000), 37_800);
}

#[test]
fn gap_and_overlap_sizes_follow_the_transition() {
    let new_york = zone("America/New_York");
    let spring = new_york.transition_at_or_before(1_741_503_600 + 60);
    assert_eq!(
        spring.map(|change| (change.gap(), change.overlap())),
        Some((3_600, 0))
    );
    let fall = new_york.transition_at_or_before(1_762_063_200 + 60);
    assert_eq!(
        fall.map(|change| (change.gap(), change.overlap())),
        Some((0, 3_600))
    );
    let howe = zone("Australia/Lord_Howe");
    let change = howe.transition_at_or_before(1_759_591_800);
    assert_eq!(change.map(|change| change.gap()), Some(1_800));
    // The repeated hour is a repeat only on its second pass.
    assert!(!new_york.is_repeat(1_762_063_200 - 1));
    assert!(new_york.is_repeat(1_762_063_200 + 1_800));
    assert!(!new_york.is_repeat(1_762_063_200 + 3_600));
}

#[test]
fn hand_built_image_needs_no_host_database() {
    // +1 h from t=1000, +2 h from t=2000, footer says standard +2 h forever.
    let image = tzif::build_v2(&[(1_000, 3_600), (2_000, 7_200)], 0, "<+02>-2");
    let zone = Zone::from_tzif(&image);
    let Ok(zone) = zone else {
        panic!("image rejected: {zone:?}");
    };
    assert_eq!(zone.offset_at(-5), 0);
    assert_eq!(zone.offset_at(999), 0);
    assert_eq!(zone.offset_at(1_000), 3_600);
    assert_eq!(zone.offset_at(1_999), 3_600);
    assert_eq!(zone.offset_at(2_000), 7_200);
    assert_eq!(zone.offset_at(4_000_000_000), 7_200);
    assert_eq!(
        zone.transition_at_or_before(2_500),
        Some(Transition {
            at: 2_000,
            before: 3_600,
            after: 7_200
        })
    );
    assert_eq!(zone.transition_at_or_before(10), None);
}

#[test]
fn names_cannot_escape_the_database_directory() {
    for bad in [
        "",
        "/etc/passwd",
        "../../etc/passwd",
        "America/../../etc/hosts",
        "America//New_York",
        "America/New York",
        "Europe/London\0",
        "a/./b",
        &"x".repeat(65),
    ] {
        let err = Zone::load(bad).err().unwrap_or_default();
        assert!(err.contains("invalid time zone name"), "{bad:?}: {err}");
    }
    let unknown = Zone::load("Mars/Olympus_Mons").err().unwrap_or_default();
    assert!(
        unknown.contains("unknown time zone 'Mars/Olympus_Mons'"),
        "{unknown}"
    );
    assert!(unknown.contains("TZ=+09:00"), "{unknown}");
    // A real file that is not a zone is rejected by its magic, not parsed.
    let not_tzif = Zone::load("tzdata.zi").err().unwrap_or_default();
    assert!(
        not_tzif.contains("not a TZif file") || not_tzif.contains("unknown"),
        "{not_tzif}"
    );
}
