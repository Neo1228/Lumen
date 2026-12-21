//! Missed-run policies, the persisted cursor, overlap leases and clock jumps, driven through the public
//! automation API (`set_enabled`, `due_automations_since`, `begin_run` / `finish_run`, `run_now`).

use crate::automations::run::run_now;
use crate::automations::test_support::{must_add, temp_dir};
use crate::automations::zone::civil::days_from_civil;
use crate::automations::{
    AutomationStore, begin_run, cursor, due_automations_since, load, set_enabled,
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
