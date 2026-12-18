//! Missed-run policies, the persisted cursor, overlap leases and clock jumps, driven through the public
//! automation API (`set_enabled`, `due_automations_since`, `begin_run` / `finish_run`, `run_now`).

use crate::automations::run::run_now;
use crate::automations::test_support::{must_add, temp_dir};
use crate::automations::zone::civil::days_from_civil;
use crate::automations::{
    AutomationStore, begin_run, cursor, due_automations_since, load, remove, save, set_enabled,
};
use std::path::Path;

fn utc(year: i64, month: u32, day: u32, hour: u64, minute: u64) -> u64 {
    (days_from_civil(year, month, day) * 86_400) as u64 + hour * 3_600 + minute * 60
}

/// A store in `dir` with one enabled automation and its cursor placed at `cursor_unix`.
fn armed(dir: &Path, schedule: &str, cursor_unix: u64) -> (AutomationStore, String) {
    let mut store = load(dir);
    let item = must_add(
        &mut store,
        "Job",
        schedule,
        &dir.display().to_string(),
        "go",
        "",
    );
    assert!(set_enabled(&mut store, &item.id, true).is_ok());
    assert!(cursor::set_cursor(dir, &item.id, cursor_unix, true).is_ok());
    (store, item.id)
}

fn due(store: &AutomationStore, now: u64) -> Vec<String> {
    due_automations_since(store, 0, now)
}

#[test]
fn skip_runs_only_a_slot_that_is_within_the_grace_window() {
    let dir = temp_dir("skip");
    let slot = utc(2025, 6, 10, 9, 0);
    let (store, id) = armed(&dir, "0 9 * * *", slot - 600);
    assert_eq!(due(&store, slot + 3 * 60), vec![id.clone()]);
    assert!(
        due(&store, slot + 7 * 60).is_empty(),
        "7 minutes late is dropped"
    );
    // A month away from the keyboard: nothing replays under the default policy.
    assert!(due(&store, slot + 30 * 86_400 + 3_600).is_empty());
}

#[test]
fn once_runs_a_single_catch_up_and_the_run_consumes_everything_missed() {
    let dir = temp_dir("once");
    let (mut store, id) = armed(&dir, "CATCHUP=once 0 9 * * *", utc(2025, 6, 7, 12, 0));
    let now = utc(2025, 6, 10, 11, 0);
    assert_eq!(
        due(&store, now),
        vec![id.clone()],
        "slots of the 8th, 9th and 10th are missed"
    );
    assert!(run_now(&mut store, &id, &dir, now).is_ok());
    assert!(
        due(&store, now + 60).is_empty(),
        "one catch-up answers all three slots"
    );
    assert_eq!(
        due(&store, utc(2025, 6, 11, 9, 0)),
        vec![id],
        "the next slot still fires"
    );
}

#[test]
fn all_replays_every_missed_slot_oldest_first_one_run_each() {
    let dir = temp_dir("all");
    let (mut store, id) = armed(&dir, "CATCHUP=all 0 9 * * *", utc(2025, 6, 7, 12, 0));
    let now = utc(2025, 6, 10, 11, 0);
    let mut runs = 0;
    while due(&store, now).contains(&id) {
        assert!(run_now(&mut store, &id, &dir, now).is_ok());
        runs += 1;
        assert!(runs <= 5, "must terminate");
    }
    assert_eq!(runs, 3, "8th, 9th and 10th at 09:00");
    assert_eq!(
        cursor::cursor(&dir, &id),
        Some(utc(2025, 6, 10, 9, 0)),
        "the cursor stops on the last replayed slot"
    );
}

#[test]
fn all_is_capped_and_the_lookback_is_a_week() {
    let dir = temp_dir("caps");
    let long_ago = utc(2025, 1, 1, 0, 0);
    let now = utc(2025, 6, 10, 11, 30);
    let (store, id) = armed(&dir, "CATCHUP=all 0 * * * *", long_ago);
    let pending = super::due::pending_runs(&store.items[0], cursor::cursor(&dir, &id), 0, now);
    let minutes = pending.map(|pending| pending.minutes).unwrap_or_default();
    assert_eq!(
        minutes.len(),
        super::due::MAX_CATCH_UP_RUNS,
        "oldest slots are dropped"
    );
    assert_eq!(
        minutes.last().copied(),
        Some((utc(2025, 6, 10, 11, 0) / 60) as i64)
    );
    assert!(minutes.windows(2).all(|pair| pair[1] - pair[0] == 60));
}

#[test]
fn a_clock_set_back_does_not_freeze_the_schedule() {
    let dir = temp_dir("clock-back");
    // The cursor remembers a slot two days "in the future" of the (now corrected) clock.
    let now = utc(2025, 6, 10, 8, 59);
    let (store, id) = armed(&dir, "0 9 * * *", now + 2 * 86_400);
    assert!(due(&store, now).is_empty());
    assert_eq!(
        due(&store, utc(2025, 6, 10, 9, 0)),
        vec![id],
        "09:00 today still fires"
    );
}

#[test]
fn a_slot_is_never_dispatched_twice_when_the_clock_repeats_a_minute() {
    let dir = temp_dir("clock-repeat");
    let slot = utc(2025, 6, 10, 9, 0);
    let (mut store, id) = armed(&dir, "0 9 * * *", slot - 60);
    assert!(run_now(&mut store, &id, &dir, slot + 5).is_ok());
    // NTP steps the clock back thirty seconds: same minute again.
    assert!(due(&store, slot).is_empty());
    assert!(due(&store, slot + 30).is_empty());
}

#[test]
fn legacy_stores_without_a_cursor_fall_back_to_the_last_run() {
    let slot = utc(2025, 6, 10, 9, 0);
    let mut store = AutomationStore::default();
    let item = must_add(&mut store, "Old", "0 9 * * *", "/tmp", "go", "");
    assert!(set_enabled(&mut store, &item.id, true).is_ok());
    assert_eq!(
        due_automations_since(&store, slot / 60 - 1, slot + 60),
        vec![item.id.clone()]
    );
    store.items[0].last_run_unix = Some(slot + 10);
    assert!(due_automations_since(&store, slot / 60 - 1, slot + 60).is_empty());
}

#[test]
fn a_run_in_progress_blocks_another_start_in_any_window() {
    let dir = temp_dir("lease");
    let (store, id) = armed(&dir, "* * * * *", 0);
    let started = begin_run(&store, &id);
    assert!(started.is_ok(), "{started:?}");
    let second = begin_run(&store, &id).err().unwrap_or_default();
    assert!(second.contains("already running"), "{second}");
    let now = lumen_core::timeutil::now_secs();
    assert!(
        due(&store, now).is_empty(),
        "a leased automation is not due"
    );
    // A second Lumen window on the same data dir sees the same lease.
    let other_window = load(&dir);
    assert!(begin_run(&other_window, &id).is_err());
    cursor::release_lease(&dir, &id);
    assert!(begin_run(&store, &id).is_ok());
}

#[test]
fn a_stale_or_garbled_lease_is_taken_over() {
    let dir = temp_dir("stale-lease");
    let (store, id) = armed(&dir, "* * * * *", 0);
    let lease = dir.join("automations.leases").join(&id);
    assert!(std::fs::create_dir_all(lease.parent().unwrap_or(&dir)).is_ok());
    assert!(std::fs::write(&lease, "1").is_ok(), "started in 1970");
    assert!(
        begin_run(&store, &id).is_ok(),
        "an old lease is a crashed run"
    );
    cursor::release_lease(&dir, &id);
    assert!(std::fs::write(&lease, "not a number").is_ok());
    assert!(
        begin_run(&store, &id).is_ok(),
        "garbage never blocks forever"
    );
}

#[test]
fn racing_starts_have_exactly_one_winner() {
    let dir = temp_dir("race");
    let (store, id) = armed(&dir, "* * * * *", 0);
    let winners: usize = std::thread::scope(|scope| {
        let (store, id) = (&store, &id);
        (0..12)
            .map(|_| scope.spawn(move || usize::from(begin_run(store, id).is_ok())))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|handle| handle.join().unwrap_or(0))
            .sum()
    });
    assert_eq!(winners, 1);
}

#[test]
fn enabling_arms_the_cursor_from_now_and_removing_forgets_it() {
    let dir = temp_dir("arm");
    let mut store = load(&dir);
    let item = must_add(
        &mut store,
        "Late",
        "CATCHUP=all 0 9 * * *",
        "/tmp",
        "go",
        "",
    );
    assert_eq!(cursor::cursor(&dir, &item.id), None);
    assert!(set_enabled(&mut store, &item.id, true).is_ok());
    assert!(save(&store).is_ok());
    let armed_at = cursor::cursor(&dir, &item.id).unwrap_or(0);
    let now = lumen_core::timeutil::now_secs();
    assert!(
        now.abs_diff(armed_at) <= 130,
        "armed at {armed_at}, now {now}"
    );
    // The cursor survives a restart (a fresh store over the same directory).
    let reloaded = load(&dir);
    assert_eq!(cursor::cursor(&reloaded.data_dir, &item.id), Some(armed_at));
    // A schedule that passed while it was off is not replayed: three days later exactly three slots.
    let pending = super::due::pending_runs(&reloaded.items[0], Some(armed_at), 0, now + 3 * 86_400);
    assert!(matches!(pending.map(|p| p.minutes.len()), Some(3 | 4)));
    assert!(remove(&mut store, &item.id).is_ok());
    assert_eq!(cursor::cursor(&dir, &item.id), None);
}

#[test]
fn next_run_after_follows_daylight_saving() {
    use super::next_run_after;
    // 02:30 on the night the clocks jump: the run lands at 03:00 EDT (07:00 UTC).
    assert_eq!(
        next_run_after("TZ=America/New_York 30 2 * * *", utc(2025, 3, 8, 8, 0)),
        Some(utc(2025, 3, 9, 7, 0))
    );
    assert_eq!(
        next_run_after("TZ=America/New_York 30 2 * * *", utc(2025, 3, 9, 7, 0)),
        Some(utc(2025, 3, 10, 6, 30))
    );
    assert_eq!(next_run_after("0 0 31 2 *", utc(2025, 1, 1, 0, 0)), None);
    assert_eq!(next_run_after("not a schedule", 0), None);
}

#[test]
fn grammar_accepts_zone_and_policy_in_either_order_and_rejects_nonsense() {
    use super::{CatchUp, catch_up_of, parse_schedule};
    assert_eq!(
        parse_schedule("catchup=ONCE tz=Europe/London weekdays@08:30").as_deref(),
        Ok("TZ=Europe/London CATCHUP=once 30 8 * * 1-5")
    );
    assert_eq!(
        parse_schedule("CATCHUP=skip @hourly").as_deref(),
        Ok("0 * * * *"),
        "the defaults are not spelled out"
    );
    assert_eq!(catch_up_of("CATCHUP=all @daily"), CatchUp::All);
    assert_eq!(catch_up_of("@daily"), CatchUp::Skip);
    for (bad, hint) in [
        ("CATCHUP=sometimes @daily", "expected skip, once or all"),
        ("CATCHUP=once CATCHUP=all @daily", "twice"),
        ("TZ=Europe/London TZ=Asia/Seoul @daily", "twice"),
        ("TZ=Mars/Base @daily", "unknown time zone 'Mars/Base'"),
        ("TZ=../../etc/passwd @daily", "invalid time zone name"),
        ("TZ=/etc/localtime @daily", "invalid time zone name"),
        ("TZ= @daily", "empty time zone"),
        ("TZ=Europe/London", "empty"),
    ] {
        let err = parse_schedule(bad).err().unwrap_or_default();
        let err = err.to_string();
        assert!(err.contains(hint), "{bad}: {err}");
    }
}

// --- boundaries found by `cargo mutants` ---

#[test]
fn the_grace_window_is_exactly_five_minutes() {
    let dir = temp_dir("grace-edge");
    let slot = utc(2025, 6, 10, 9, 0);
    let (store, id) = armed(&dir, "0 9 * * *", slot - 3_600);
    assert_eq!(
        due(&store, slot + 5 * 60 + 59),
        vec![id],
        "5 minutes late is still on time"
    );
    assert!(
        due(&store, slot + 6 * 60).is_empty(),
        "6 minutes late is dropped"
    );
}

#[test]
fn catch_up_looks_back_exactly_seven_days() {
    let dir = temp_dir("lookback");
    // One slot a year: 12 June 09:00.
    let slot = utc(2025, 6, 12, 9, 0);
    let (store, id) = armed(&dir, "CATCHUP=once 0 9 12 6 *", slot - 86_400);
    let day = 86_400;
    assert_eq!(
        due(&store, slot + 6 * day + 3_600),
        vec![id.clone()],
        "6 days later: still caught up"
    );
    assert_eq!(
        due(&store, slot + 7 * day - 60),
        vec![id],
        "a minute inside the 7 days"
    );
    assert!(
        due(&store, slot + 7 * day).is_empty(),
        "7 days old is forgotten"
    );
}

#[test]
fn a_persisted_cursor_counts_from_its_own_minute() {
    let dir = temp_dir("cursor-minute");
    let start = utc(2025, 6, 10, 9, 0) + 30; // mid-minute on purpose
    let (store, id) = armed(&dir, "CATCHUP=all * * * * *", start);
    let pending = super::due::pending_runs(
        &store.items[0],
        cursor::cursor(&dir, &id),
        0,
        start + 3 * 60,
    );
    let minutes = pending.map(|pending| pending.minutes).unwrap_or_default();
    let first = (start / 60) as i64;
    assert_eq!(minutes, vec![first + 1, first + 2, first + 3]);
}

#[test]
fn the_cursor_only_moves_forward_unless_forced() {
    let dir = temp_dir("cursor-monotonic");
    assert!(cursor::set_cursor(&dir, "j", 1_000, false).is_ok());
    assert!(cursor::set_cursor(&dir, "j", 400, false).is_ok());
    assert_eq!(
        cursor::cursor(&dir, "j"),
        Some(1_000),
        "an older value never rewinds it"
    );
    assert!(cursor::set_cursor(&dir, "j", 2_000, false).is_ok());
    assert_eq!(cursor::cursor(&dir, "j"), Some(2_000));
    assert!(cursor::set_cursor(&dir, "j", 500, true).is_ok());
    assert_eq!(
        cursor::cursor(&dir, "j"),
        Some(500),
        "force (arming) may rewind"
    );
    assert!(cursor::forget_cursor(&dir, "j").is_ok());
    assert_eq!(cursor::cursor(&dir, "j"), None);
}

#[test]
fn lease_files_stay_inside_their_directory_whatever_the_id() {
    let dir = temp_dir("lease-names");
    for hostile in ["../../escape", "a/b", "..", "weird name\u{0}x"] {
        assert!(
            cursor::take_lease(&dir, hostile, 1_000).is_ok(),
            "{hostile:?}"
        );
    }
    assert!(
        !dir.parent()
            .map(|parent| parent.join("escape").exists())
            .unwrap_or(false)
    );
    let names: Vec<String> = std::fs::read_dir(dir.join("automations.leases"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        names
            .iter()
            .all(|name| !name.contains('/') && !name.contains("..") && !name.contains('\0')),
        "{names:?}"
    );
    // Plain slugs keep their name, so two different automations never share a lease.
    assert!(cursor::take_lease(&dir, "nightly-audit_2", 1_000).is_ok());
    assert!(cursor::take_lease(&dir, "nightly-audit_3", 1_000).is_ok());
    assert!(cursor::lease_live(&dir, "nightly-audit_2", 1_001));
    assert!(
        dir.join("automations.leases")
            .join("nightly-audit_2")
            .is_file()
    );
}

#[test]
fn a_lease_expires_exactly_at_its_ttl() {
    let dir = temp_dir("lease-ttl");
    assert!(cursor::take_lease(&dir, "j", 5_000).is_ok());
    assert!(cursor::lease_live(
        &dir,
        "j",
        5_000 + cursor::LEASE_TTL_SECS - 1
    ));
    assert!(
        !cursor::lease_live(&dir, "j", 5_000 + cursor::LEASE_TTL_SECS),
        "stale at the TTL"
    );
    assert!(
        cursor::take_lease(&dir, "j", 5_000 + cursor::LEASE_TTL_SECS).is_ok(),
        "and then takeable"
    );
}
