//! Ranking jobs: newest query only, the last rows stay, Enter never runs an older query's row.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use super::support::*;
use crate::types::PickerKind;

/// Long enough for any machine; a test that reaches it has failed.
const CEILING: Duration = Duration::from_secs(60);

#[test]
fn a_newer_query_replaces_the_older_one_and_enter_waits_for_its_rows() {
    let (mut state, dir) = fresh_state("ranking-gate");
    let workspace = dir.join("workspace");
    std::fs::write(workspace.join("alpha.rs"), "").expect("file");
    std::fs::write(workspace.join("beta.rs"), "").expect("file");
    state.open_quick_picker_query("alpha");
    state.settle_background_jobs(CEILING);
    assert_eq!(state.palette.quick_results, ["alpha.rs"]);

    // Every ranking now waits for the test, and tells it what it was asked and whether it was
    // told to stop meanwhile.
    let (open, gate) = mpsc::channel::<()>();
    let (seen, ran) = mpsc::channel::<(String, bool)>();
    let gate = Mutex::new(gate);
    state.palette.quick_rank.inline_paths = 0;
    state.palette.quick_rank.run = Arc::new(move |request, stop| {
        gate.lock().ok()?.recv().ok()?;
        let stopped = stop.load(std::sync::atomic::Ordering::Relaxed);
        seen.send((request.query.clone(), stopped)).ok()?;
        request.run(stop)
    });

    state.open_quick_picker_query("bet");
    state.open_quick_picker_query("beta");
    assert_eq!(
        state.palette.quick_results,
        ["alpha.rs"],
        "the last rows stay"
    );
    state.picker_confirm();
    assert_eq!(
        state.palette.picker,
        PickerKind::Quick,
        "no row of an older query runs"
    );

    open.send(()).expect("first job");
    open.send(()).expect("second job");
    let mut ran: Vec<_> = (0..2)
        .map(|_| ran.recv_timeout(CEILING).expect("ran"))
        .collect();
    ran.sort();
    assert_eq!(ran, [("bet".to_owned(), true), ("beta".to_owned(), false)]);
    state.settle_background_jobs(CEILING);
    assert_eq!(state.palette.quick_results, ["beta.rs"]);
    state.picker_confirm();
    assert_eq!(state.palette.picker, PickerKind::None);
}
