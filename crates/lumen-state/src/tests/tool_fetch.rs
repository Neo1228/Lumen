//! Dependencies that are missing: what the person sees, and when it is tried again.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_common::sandbox::{Fetch, Fetched, Level, Tools, save_level};

use super::support::*;
use crate::*;

fn project(name: &str) -> (State, TestDir, PathBuf) {
    let (state, dir) = fresh_state(name);
    save_level(&state.host.data_dir, Level::Workspace).expect("level");
    let ws = state.ws.cwd.clone();
    fs::write(ws.join("Cargo.toml"), "[package]\nname = \"a\"\n").expect("manifest");
    fs::write(ws.join("note.rs"), "fn main() {}\n").expect("file");
    let plan = lsp::LspPlan {
        binary: PathBuf::from("/opt/bin/rust-analyzer"),
        args: Vec::new(),
        language: "rust".into(),
        label: "rust-analyzer".into(),
    };
    let mut state = state;
    state.code.tools.lsp_plan = Some(plan);
    (state, dir, ws)
}

fn need(state: &mut State, ws: &Path) -> bool {
    let plan = state.code.tools.lsp_plan.clone();
    state.tool_fetch("rust-analyzer".as_ref(), &ws.join("note.rs"), plan)
}

fn settle(state: &mut State) {
    assert!(wait_until(|| {
        state.tick();
        !state.code.tools.fetch.is_running()
    }));
}

/// Opening a file again asks for nothing; a new lock file does.
#[test]
fn dependencies_are_fetched_once_for_each_change() {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    fn nothing(_: &Tools, _: &Fetch, _: &dyn Fn(), _: &dyn Fn() -> bool) -> Fetched {
        RUNS.fetch_add(1, Ordering::SeqCst);
        Fetched::Nothing
    }
    let (mut state, _dir, ws) = project("fetch-once");
    state.code.tools.fetch.fetcher = Some(nothing);
    for _ in 0..3 {
        need(&mut state, &ws);
        settle(&mut state);
    }
    assert_eq!(RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(state.tool_notice(), None);
    fs::write(ws.join("Cargo.lock"), "version = 4\n").expect("lock");
    assert!(need(&mut state, &ws));
    settle(&mut state);
    assert_eq!(RUNS.load(Ordering::SeqCst), 2);

    // Without the sandbox the tools fetch for themselves, as ever.
    save_level(&state.host.data_dir, Level::Off).expect("level");
    fs::write(ws.join("Cargo.lock"), "").expect("lock");
    assert!(!need(&mut state, &ws));
}

/// The line names the command while it runs, and ends it.
#[test]
fn a_download_is_shown_and_can_be_cancelled() {
    fn endless(_: &Tools, _: &Fetch, begins: &dyn Fn(), stop: &dyn Fn() -> bool) -> Fetched {
        begins();
        while !stop() {
            std::thread::sleep(Duration::from_millis(5));
        }
        Fetched::Cancelled
    }
    let (mut state, _dir, ws) = project("fetch-cancel");
    state.code.tools.fetch.fetcher = Some(endless);
    assert!(need(&mut state, &ws));
    assert!(wait_until(|| {
        state.tick();
        state.tool_notice().is_some()
    }));
    let notice = state.tool_notice().expect("a line");
    assert!(notice.running && notice.text.contains("cargo fetch"));
    state.tool_notice_close();
    settle(&mut state);
    assert_eq!(state.tool_notice(), None);
    assert!(!need(&mut state, &ws), "it is not tried again by itself");
}

/// The check waits for the download and runs also when that failed, and its own failure is told.
#[test]
fn a_check_without_its_dependencies_says_so() {
    static STEPS: Mutex<Vec<&str>> = Mutex::new(Vec::new());
    fn step(name: &'static str) {
        STEPS.lock().expect("steps").push(name);
    }
    fn offline(_: &Tools, _: &Fetch, _: &dyn Fn(), _: &dyn Fn() -> bool) -> Fetched {
        step("fetch");
        Fetched::NoNetwork
    }
    let (mut state, _dir, _ws) = project("fetch-check");
    state.code.tools.fetch.fetcher = Some(offline);
    state.code.diag.check = Some(|_, _, _| {
        step("check");
        lumen_editor::diagnostics::Checked {
            diagnostics: Vec::new(),
            failure: Some("error: no matching package named `left`".into()),
        }
    });
    state.run_diagnostics(true);
    assert!(wait_until(|| {
        state.tick();
        state.diagnostics_has_run()
    }));
    assert_eq!(*STEPS.lock().expect("steps"), ["fetch", "check"]);
    let notice = state.tool_notice().expect("a line");
    assert!(
        !notice.running && notice.text.contains("cargo fetch"),
        "{notice:?}"
    );
    let failure = state.diagnostics_failure().expect("a failure");
    assert!(failure.contains("no matching package"));
    assert!(
        state.status.text().contains("no matching package"),
        "{:?}",
        state.status
    );
    state.tool_notice_close();
    assert_eq!(state.tool_notice(), None);
}

/// A write outside the project that no download explains is told once for each program.
#[test]
fn a_refusal_outside_the_project_is_told_once() {
    let (mut state, _dir, ws) = project("fetch-elsewhere");
    fs::remove_file(ws.join("Cargo.toml")).expect("no manifest");
    let plan = state.code.tools.lsp_plan.clone().expect("plan");
    state.tool_was_refused_elsewhere(&PathBuf::from("/opt/cache/x"), &plan);
    let notice = state.tool_notice().expect("a line");
    assert!(notice.text.contains("rust-analyzer") && notice.text.contains("/opt/cache/x"));
    state.tool_notice_close();
    state.tool_was_refused_elsewhere(&PathBuf::from("/opt/cache/y"), &plan);
    assert_eq!(state.tool_notice(), None);
}
