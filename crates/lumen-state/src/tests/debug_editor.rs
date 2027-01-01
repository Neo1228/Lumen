//! Debugging end to end through State: /debug commands, key chords, gutter clicks, and the
//! Debug panel, against the stub adapter (`crates/lumen-editor/tests/dap/stub_adapter.py`).

use std::fs;

use super::support::*;
use crate::*;

const ADAPTER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lumen-editor/tests/dap/stub_adapter.py"
);
const PROGRAM: &str = "def main():\n    x = 1\n    x += 1\n    print(x)\n\nmain()\n";

fn wait_until(state: &mut State, mut done: impl FnMut(&State) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        state.tick();
        if done(state) {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn top_frame(state: &State) -> Option<&Frame> {
    state.code.tools.debug.frames.first()
}

fn debug_state(tag: &str, extra: &[&str]) -> Option<(State, TestDir, PathBuf, PathBuf)> {
    if !has_python() {
        return None;
    }
    let dir = fresh_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let program = dir.join("prog.py");
    fs::write(&program, PROGRAM).expect("write program");
    let log = dir.join("adapter-log.jsonl");
    let mut args = vec![ADAPTER.to_owned(), log.display().to_string()];
    args.extend(extra.iter().map(|a| (*a).to_owned()));
    state.set_debug_adapter_for_test(PathBuf::from("python3"), args);
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("prog.py");
    assert!(wait_until(&mut state, |s| s.inspector().viewer.is_some()));
    state.enter_edit_mode();
    Some((state, dir, PathBuf::from("prog.py"), log))
}

/// Stopped with the stack already fetched: the stopped event arrives before the stack response.
fn stopped(state: &State) -> bool {
    state.code.tools.debug.phase() == Some(Phase::Stopped)
        && !state.code.tools.debug.frames.is_empty()
}

#[test]
fn a_debug_session_runs_from_start_to_termination() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-flow", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(
        wait_until(&mut state, stopped),
        "status={} phase={:?} log={:?}",
        state.status(),
        state.code.tools.debug.phase(),
        fs::read_to_string(&log).unwrap_or_default()
    );
    assert_eq!(state.editor_debug_line(), Some(1));
    assert_eq!(
        state.code.editor.as_ref().map(|e| e.cursor),
        Some(PROGRAM.find("    x = 1").unwrap_or(0))
    );
    // The stop is announced; moving the caret into the stopped line then rewrites the status
    // with the editor's own line, so the durable evidence of the stop is the console and frame.
    let view = state.debug_view().expect("panel");
    assert!(
        view.console
            .iter()
            .any(|line| line.text == "stopped: breakpoint")
    );

    assert!(wait_until(&mut state, |s| {
        s.debug_view()
            .is_some_and(|v| v.vars.iter().any(|r| r.name == "x"))
    }));
    let view = state.debug_view().expect("panel");
    assert_eq!(view.frames.first().map(|f| f.name.as_str()), Some("main"));
    assert_eq!(view.frames[0].line, 2);
    let names: Vec<&str> = view
        .vars
        .iter()
        .filter(|v| v.depth == 1)
        .map(|v| v.name.as_str())
        .collect();
    assert!(names.contains(&"x") && names.contains(&"obj"), "{names:?}");
    assert_eq!(
        view.vars
            .iter()
            .find(|v| v.name == "x")
            .map(|v| v.value.as_str()),
        Some("2")
    );

    // Expand a structured variable lazily.
    let obj = view.vars.iter().find(|v| v.name == "obj").expect("obj").id;
    assert!(state.debug_press(&format!("debug.var.{obj}")));
    assert!(wait_until(&mut state, |s| {
        s.debug_view()
            .is_some_and(|v| v.vars.iter().any(|r| r.name == "a"))
    }));
    let view = state.debug_view().expect("panel");
    let children: Vec<(&str, &str)> = view
        .vars
        .iter()
        .filter(|v| v.depth == 2)
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(children, vec![("a", "1"), ("b", "2")]);

    // Evaluate in the console.
    state.handle_command("/debug eval x");
    assert!(wait_until(&mut state, |s| {
        s.debug_view()
            .is_some_and(|v| v.console.iter().any(|line| line.text == "x = 4"))
    }));
    state.handle_command("/debug eval boom");
    assert!(wait_until(&mut state, |s| {
        s.debug_view().is_some_and(|v| {
            v.console
                .iter()
                .any(|line| line.text.contains("name 'boom' is not defined"))
        })
    }));

    // Step over moves one line; step into a frame and back out.
    state.handle_command("/debug next");
    assert!(wait_until(&mut state, |s| top_frame(s).is_some_and(|f| f.line == 3)));
    assert_eq!(state.editor_debug_line(), Some(2));
    state.handle_command("/debug step");
    assert!(wait_until(&mut state, |s| {
        top_frame(s).is_some_and(|f| f.name == "inner")
    }));
    state.handle_command("/debug out");
    assert!(wait_until(&mut state, |s| {
        top_frame(s).is_some_and(|f| f.name == "main" && f.line == 4)
    }));

    // Continue: the rest of the program has no breakpoint, so the debuggee ends.
    state.handle_command("/debug continue");
    assert!(wait_until(&mut state, |s| s.code.tools.debug.phase()
        == Some(Phase::Ended)));
    assert!(state.status().contains("Debug session finished"));
    let log_text = fs::read_to_string(&log).unwrap_or_default();
    for command in [
        "initialize",
        "launch",
        "setBreakpoints",
        "configurationDone",
        "threads",
        "stackTrace",
        "scopes",
        "variables",
        "evaluate",
        "next",
        "stepIn",
        "stepOut",
        "continue",
    ] {
        assert!(
            log_text.contains(command),
            "missing {command} in adapter log"
        );
    }
}

#[test]
fn an_adapter_crash_ends_the_session_without_leaving_it_running() {
    let Some((mut state, _dir, _program, _log)) =
        debug_state("dbg-crash", &["--crash-on-continue"])
    else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    state.handle_command("/debug continue");
    assert!(wait_until(&mut state, |s| !s.code.tools.debug.live()));
    assert_eq!(state.code.tools.debug.phase(), Some(Phase::Ended));
    assert!(
        state.status().contains("Debugging ended"),
        "{}",
        state.status()
    );
}

// ---- launch configurations, breakpoint kinds, watches, threads, reverse requests ----

/// The requests the stub adapter received, in order.
fn requests(log: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn requests_named(log: &Path, command: &str) -> Vec<serde_json::Value> {
    requests(log)
        .into_iter()
        .filter(|r| r["command"] == command)
        .collect()
}

#[test]
fn conditional_hit_count_and_log_breakpoints_reach_the_adapter() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-bp-kinds", &[]) else {
        return;
    };
    state.handle_command("/debug break 2 if x > 1 hit 3");
    state.handle_command("/debug break 3 log value is {x}");
    state.handle_command("/debug break 4");
    let marks = state.editor_breakpoint_marks();
    assert_eq!(
        marks,
        vec![
            (1, BpMark::Conditional),
            (2, BpMark::Log),
            (3, BpMark::Plain)
        ]
    );
    assert!(state.status().contains("Breakpoint set on line 4"));
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    let sent = requests_named(&log, "setBreakpoints");
    let items = sent[0]["arguments"]["breakpoints"].clone();
    assert_eq!(items[0]["line"], 2);
    assert_eq!(items[0]["condition"], "x > 1");
    assert_eq!(items[0]["hitCondition"], "3");
    assert_eq!(items[1]["logMessage"], "value is {x}");
    assert!(items[2].get("condition").is_none());
    // Typing a plain `/debug break 2` on a conditional line removes it.
    state.handle_command("/debug break 2");
    assert_eq!(state.editor_breakpoints(), vec![2, 3]);
}

#[test]
fn attach_sends_an_attach_request_and_never_terminates_the_debuggee() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-attach", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug attach stub 4242");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    let attach = requests_named(&log, "attach");
    assert_eq!(attach[0]["arguments"]["pid"], 4242);
    assert!(requests_named(&log, "launch").is_empty());
    state.handle_command("/debug stop");
    assert!(wait_until(&mut state, |_| {
        requests_named(&log, "disconnect")
            .last()
            .is_some_and(|r| r["arguments"]["terminateDebuggee"] == false)
    }));
    state.handle_command("/debug attach");
    assert!(state.status().contains("/debug attach <adapter>"));
}

#[test]
fn launch_json_configurations_start_sessions_and_report_mistakes() {
    let Some((mut state, dir, _program, log)) = debug_state("dbg-launch", &[]) else {
        return;
    };
    fs::create_dir_all(dir.join(".vscode")).expect("dir");
    fs::write(
        dir.join(".vscode/launch.json"),
        "{\n // comment\n \"configurations\": [\n {\"name\": \"Py\", \"type\": \"python\", \"request\": \"launch\", \"program\": \"${workspaceFolder}/prog.py\", \"args\": [\"--fast\"],},\n {\"name\": \"Odd\", \"type\": \"cobol\", \"request\": \"launch\"},\n ]\n}",
    )
    .expect("write");
    state.toggle_breakpoint(1);
    state.handle_command("/debug configs");
    assert!(
        state.status().contains("Py (python, launch)"),
        "{}",
        state.status()
    );
    state.handle_command("/debug run Odd");
    assert!(
        state.status().contains("no debug adapter for type `cobol`"),
        "{}",
        state.status()
    );
    state.handle_command("/debug run Missing");
    assert!(
        state
            .status()
            .contains("No launch configuration named `Missing`")
    );

    state.handle_command("/debug run");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    let launch = requests_named(&log, "launch");
    // Compared as paths: `${workspaceFolder}/prog.py` keeps the `/` written in the file.
    let program = launch[0]["arguments"]["program"].as_str().map(Path::new);
    assert_eq!(program, Some(dir.join("prog.py").as_path()));
    assert_eq!(
        launch[0]["arguments"]["args"],
        serde_json::json!(["--fast"])
    );
    assert_eq!(state.debug_view().expect("panel").adapter, "debugpy");

    // `.lumen/launch.json` wins over `.vscode/launch.json`; a broken file is an error.
    state.handle_command("/debug stop");
    fs::create_dir_all(dir.join(".lumen")).expect("dir");
    fs::write(
        dir.join(".lumen/launch.json"),
        "{\"configurations\": [{\"name\": \"Py\", \"type\": \"python\", \"program\": \"other.py\"}]}",
    )
    .expect("write");
    state.handle_command("/debug run Py");
    assert!(wait_until(&mut state, stopped));
    assert_eq!(
        requests_named(&log, "launch")[1]["arguments"]["program"],
        "other.py"
    );
    state.handle_command("/debug stop");
    fs::write(dir.join(".lumen/launch.json"), "{ nope").expect("write");
    state.handle_command("/debug run Py");
    assert!(
        state.status().contains("not valid JSON"),
        "{}",
        state.status()
    );
}

#[test]
fn breakpoints_watches_and_filters_come_back_after_a_restart() {
    let dir = fresh_dir("dbg-persist");
    let program = dir.join("prog.py");
    fs::write(&program, PROGRAM).expect("write");
    {
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        *state.raw().cwd = dir.to_path_buf();
        state.open_file("prog.py");
        wait_for(&mut state, |s| s.inspector().viewer.is_some());
        state.enter_edit_mode();
        state.toggle_breakpoint(1);
        state.handle_command("/debug break 3 if x == 2 hit 2");
        state.handle_command("/debug fbreak main");
        state.handle_command("/debug exception uncaught");
        state.handle_command("/debug watch x + 1");
    }
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    *state.raw().cwd = dir.to_path_buf();
    state.tick();
    let lines = state.breakpoints_in(&program);
    assert_eq!(lines, vec![1, 2]);
    state.handle_command("/debug panel");
    let view = state.debug_view().expect("panel");
    assert_eq!(view.breakpoints, 3, "two lines and one function");
    assert_eq!(view.watches[0].expr, "x + 1");
    assert!(
        view.breakpoint_rows
            .iter()
            .any(|r| r.label == "prog.py:3" && r.detail == "if x == 2 · hit 2")
    );
    assert!(
        state
            .code
            .tools
            .debug
            .exception_filters
            .contains("uncaught")
    );
    // Another workspace starts empty; removing everything forgets the entry.
    let other = fresh_dir("dbg-persist-other");
    *state.raw().cwd = other.to_path_buf();
    state.tick();
    assert!(state.breakpoints_in(&program).is_empty());
    *state.raw().cwd = dir.to_path_buf();
    state.tick();
    state.handle_command("/debug clear");
    let mut again = State::new_with_data_dir(dir.to_path_buf());
    *again.raw().cwd = dir.to_path_buf();
    again.tick();
    assert!(again.breakpoints_in(&program).is_empty());
}

#[test]
fn quitting_disconnects_a_live_session_before_the_adapter_goes() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-quit", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    drop(state);
    let sent = requests_named(&log, "disconnect");
    assert_eq!(sent.len(), 1, "{:?}", requests(&log));
    assert_eq!(sent[0]["arguments"]["terminateDebuggee"], true);
}

#[test]
fn the_removed_dap_command_points_to_debug() {
    let (mut state, _dir) = fresh_state("dap-moved");
    state.handle_command("/dap lldb-dap ./a.out");
    assert!(
        state.status().contains("/debug <adapter>"),
        "{}",
        state.status()
    );
}
