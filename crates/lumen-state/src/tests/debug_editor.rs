//! Debugging end to end through State: /debug commands, key chords, gutter clicks, and the
//! Debug panel, against the stub adapter (`crates/lumen-editor/tests/dap/stub_adapter.py`).

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::*;

const ADAPTER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lumen-editor/tests/dap/stub_adapter.py"
);
const PROGRAM: &str = "def main():\n    x = 1\n    x += 1\n    print(x)\n\nmain()\n";

fn has_python() -> bool {
    let available = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        available,
        "python3 is required for the stub language-server tests"
    );
    true
}

fn alt(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: true,
        },
    }
}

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
    state.tools.debug.phase() == Some(Phase::Stopped) && !state.tools.debug.frames.is_empty()
}

#[test]
fn breakpoints_are_set_from_the_gutter_line_and_chord() {
    let Some((mut state, _dir, _program, _log)) = debug_state("dbg-bp", &[]) else {
        return;
    };
    // Gutter click on line 2 (zero-based line 1).
    assert!(state.editor_pointer_down("edit.gutter.1", 50.0, false));
    assert_eq!(state.editor_breakpoints(), vec![1]);
    assert!(state.status().contains("Breakpoint set on line 2"));
    state.editor_pointer_down("edit.gutter.1", 50.0, false);
    assert!(state.editor_breakpoints().is_empty());
    assert!(state.status().contains("Breakpoint removed from line 2"));

    // Cmd+Opt+B toggles on the caret line: offset 24 is line 3 (zero-based line 2).
    state.set_caret(24);
    state.handle_chord(alt('b'));
    assert_eq!(state.editor_breakpoints(), vec![2]);
    state.handle_chord(alt('b'));
    assert!(state.editor_breakpoints().is_empty());
}

fn fkey(n: u8, shift: bool) -> Chord {
    Chord {
        key: ChordKey::F(n),
        mods: ChordMods {
            shift,
            alt: false,
            cmd: false,
        },
    }
}

#[test]
fn function_keys_drive_the_debugger_only_in_editor_or_debug_context() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-fkeys", &[]) else {
        return;
    };
    // F9 toggles the breakpoint on the caret line.
    state.set_caret(24);
    assert!(state.handle_chord(fkey(9, false)));
    assert_eq!(state.editor_breakpoints(), vec![2]);
    assert!(state.handle_chord(fkey(9, false)));
    assert!(state.editor_breakpoints().is_empty());
    // Unbound function keys and Cmd-modified ones fall through.
    assert!(!state.handle_chord(fkey(6, false)));
    assert!(!state.handle_chord(fkey(9, true)));

    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    assert!(state.handle_chord(fkey(10, false)), "F10 steps over");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.line == 3)));
    assert!(state.handle_chord(fkey(11, false)), "F11 steps in");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.name == "inner")));
    assert!(state.handle_chord(fkey(11, true)), "Shift+F11 steps out");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.name == "main" && f.line == 4)));
    assert!(state.handle_chord(fkey(5, false)), "F5 continues");
    assert!(wait_until(&mut state, |s| s.tools.debug.phase() == Some(Phase::Ended)));
    let log_text = fs::read_to_string(&log).unwrap_or_default();
    for command in ["next", "stepIn", "stepOut", "continue"] {
        assert!(log_text.contains(command), "missing {command}");
    }

    // Shift+F5 stops a live session.
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    assert!(state.handle_chord(fkey(5, true)));
    assert!(!state.tools.debug.live());
}

#[test]
fn function_keys_are_ignored_outside_the_editor_and_debug_context() {
    let dir = fresh_dir("dbg-fkeys-idle");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    for n in [5, 9, 10, 11] {
        assert!(
            !state.handle_chord(fkey(n, false)),
            "F{n} must pass through"
        );
    }
    assert!(!state.handle_chord(fkey(5, true)));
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
        state.tools.debug.phase(),
        fs::read_to_string(&log).unwrap_or_default()
    );
    assert_eq!(state.editor_debug_line(), Some(1));
    assert_eq!(
        state.editor.as_ref().map(|e| e.cursor),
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
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.line == 3)));
    assert_eq!(state.editor_debug_line(), Some(2));
    state.handle_command("/debug step");
    assert!(wait_until(&mut state, |s| {
        s.tools
            .debug
            .frames
            .first()
            .is_some_and(|f| f.name == "inner")
    }));
    state.handle_command("/debug out");
    assert!(wait_until(&mut state, |s| {
        s.tools
            .debug
            .frames
            .first()
            .is_some_and(|f| f.name == "main" && f.line == 4)
    }));

    // Continue: the rest of the program has no breakpoint, so the debuggee ends.
    state.handle_command("/debug continue");
    assert!(wait_until(&mut state, |s| s.tools.debug.phase() == Some(Phase::Ended)));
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
    assert!(wait_until(&mut state, |s| !s.tools.debug.live()));
    assert_eq!(state.tools.debug.phase(), Some(Phase::Ended));
    assert!(
        state.status().contains("Debugging ended"),
        "{}",
        state.status()
    );
}

#[test]
fn debug_controls_without_a_session_explain_themselves() {
    let Some((mut state, _dir, _program, _log)) = debug_state("dbg-idle", &[]) else {
        return;
    };
    state.handle_command("/debug next");
    assert!(state.status().contains("No debug session"));
    state.handle_command("/debug nope prog.py");
    assert!(state.status().contains("Unknown debug adapter"));
    assert!(
        state.debug_panel_open(),
        "the panel is offered for a new session"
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

fn session_stopped(tag: &str, extra: &[&str]) -> Option<(State, TestDir, PathBuf)> {
    let (mut state, dir, _program, log) = debug_state(tag, extra)?;
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    Some((state, dir, log))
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
fn an_unverified_breakpoint_is_marked_until_the_adapter_places_it() {
    let Some((mut state, _dir, _program, _log)) = debug_state("dbg-bp-unverified", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.toggle_breakpoint(150);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    assert!(wait_until(&mut state, |s| s
        .editor_breakpoint_marks()
        .contains(&(150, BpMark::Unverified))));
    assert!(
        state
            .editor_breakpoint_marks()
            .contains(&(1, BpMark::Plain))
    );
    let rows = state.debug_view().expect("panel").breakpoint_rows;
    assert_eq!(rows[1].mark, BpMark::Unverified);
    // The session over, nothing is unverified any more.
    state.handle_command("/debug stop");
    assert!(
        state
            .editor_breakpoint_marks()
            .contains(&(150, BpMark::Plain))
    );
}

#[test]
fn function_and_exception_breakpoints_are_sent_and_toggled() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-bp-fn", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug fbreak compute if n > 2");
    state.handle_command("/debug exception uncaught");
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    let functions = requests_named(&log, "setFunctionBreakpoints");
    assert_eq!(
        functions[0]["arguments"]["breakpoints"][0]["name"],
        "compute"
    );
    assert_eq!(
        functions[0]["arguments"]["breakpoints"][0]["condition"],
        "n > 2"
    );
    let exceptions = requests_named(&log, "setExceptionBreakpoints");
    assert_eq!(
        exceptions[0]["arguments"]["filters"],
        serde_json::json!(["uncaught"])
    );

    // The adapter's filters are listed, and toggling one while running resends the set.
    state.handle_command("/debug exception");
    assert!(
        state.status().contains("raised (Raised, off)"),
        "{}",
        state.status()
    );
    assert!(state.status().contains("uncaught (Uncaught, on)"));
    state.handle_command("/debug exception raised");
    assert!(wait_until(&mut state, |_| {
        requests_named(&log, "setExceptionBreakpoints").len() == 2
    }));
    let last = requests_named(&log, "setExceptionBreakpoints")
        .pop()
        .expect("second request");
    assert_eq!(
        last["arguments"]["filters"],
        serde_json::json!(["raised", "uncaught"])
    );
    state.handle_command("/debug exception off");
    state.handle_command("/debug fbreak compute");
    assert!(
        state
            .debug_view()
            .expect("panel")
            .breakpoint_rows
            .iter()
            .all(|r| !r.label.contains("compute"))
    );
}

#[test]
fn watch_expressions_are_evaluated_at_every_stop_and_survive_in_the_panel() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-watch", &[]) else {
        return;
    };
    state.handle_command("/debug watch x");
    state.handle_command("/debug watch obj.a");
    assert_eq!(state.debug_view().expect("panel").section, Section::Watch);
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, |s| s
        .debug_view()
        .is_some_and(|v| v.watches.iter().all(|w| !w.value.is_empty()))));
    let view = state.debug_view().expect("panel");
    assert_eq!(view.watches[0].value, "x = 4");
    assert_eq!(view.watches[1].value, "obj.a = 4");
    let first = requests_named(&log, "evaluate");
    assert!(first.iter().all(|r| r["arguments"]["context"] == "watch"));
    assert_eq!(first[0]["arguments"]["frameId"], 1);

    // A step refreshes them with the new line.
    state.handle_command("/debug next");
    assert!(wait_until(&mut state, |s| s
        .debug_view()
        .is_some_and(|v| v.watches[0].value == "x = 6")));
    state.handle_command("/debug unwatch 2");
    assert_eq!(state.debug_view().expect("panel").watches.len(), 1);
    state.handle_command("/debug unwatch x");
    assert!(state.debug_view().expect("panel").watches.is_empty());
    // A watch the adapter rejects shows its error.
    state.handle_command("/debug watch boom");
    state.debug_select_frame(0);
    assert!(wait_until(&mut state, |s| s.debug_view().is_some_and(
        |v| v.watches[0].error && v.watches[0].value.contains("not defined")
    )));
}

#[test]
fn threads_are_listed_and_selecting_one_shows_its_stack() {
    let Some((mut state, _dir, _log)) = session_stopped("dbg-threads", &[]) else {
        return;
    };
    assert!(wait_until(&mut state, |s| s.tools.debug.threads.len() == 2));
    let view = state.debug_view().expect("panel");
    assert_eq!(view.thread, 1);
    assert_eq!(view.threads[1].name, "worker");
    assert!(state.debug_press("debug.thread.2"));
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.name == "worker_loop")));
    assert_eq!(state.debug_view().expect("panel").thread, 2);
    // Stepping goes to the selected thread.
    state.handle_command("/debug thread 1");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.name == "main")));
}

#[test]
fn a_frame_can_be_selected_from_the_call_stack_list() {
    let Some((mut state, _dir, log)) = session_stopped("dbg-frames", &[]) else {
        return;
    };
    state.handle_command("/debug in");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.name == "inner")));
    assert!(state.debug_press("debug.section.stack"));
    assert!(state.debug_press("debug.frame.1"));
    assert_eq!(state.debug_view().expect("panel").frame, 1);
    assert!(wait_until(&mut state, |_| {
        requests_named(&log, "scopes")
            .last()
            .is_some_and(|r| r["arguments"]["frameId"] == 1)
    }));
    assert!(!state.debug_press("debug.section.nonsense"));
}

#[test]
fn restart_starts_the_same_session_again_and_disconnect_leaves_the_debuggee() {
    let Some((mut state, _dir, log)) = session_stopped("dbg-restart", &[]) else {
        return;
    };
    state.handle_command("/debug restart");
    assert!(wait_until(&mut state, |s| {
        requests_named(&log, "launch").len() == 2 && stopped(s)
    }));
    state.handle_command("/debug disconnect");
    assert!(!state.tools.debug.live());
    assert!(wait_until(&mut state, |_| {
        requests_named(&log, "disconnect")
            .last()
            .is_some_and(|r| r["arguments"]["terminateDebuggee"] == false)
    }));
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped));
    state.handle_command("/debug stop");
    assert!(wait_until(&mut state, |_| {
        requests_named(&log, "disconnect")
            .last()
            .is_some_and(|r| r["arguments"]["terminateDebuggee"] == true)
    }));
    // F5 on an ended session starts the last one again.
    state.handle_command("/debug continue");
    assert!(wait_until(&mut state, stopped));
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
fn an_adapter_served_over_tcp_runs_the_same_session() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-tcp", &["--port", "{port}"])
    else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    state.handle_command("/debug next");
    assert!(wait_until(&mut state, |s| s
        .tools
        .debug
        .frames
        .first()
        .is_some_and(|f| f.line == 3)));
    state.handle_command("/debug continue");
    assert!(wait_until(&mut state, |s| s.tools.debug.phase() == Some(Phase::Ended)));
    assert!(!requests(&log).is_empty());
}

#[test]
fn output_categories_and_the_console_input_evaluate_and_run_commands() {
    let Some((mut state, _dir, _log)) = session_stopped("dbg-console", &[]) else {
        return;
    };
    let view = state.debug_view().expect("panel");
    assert!(
        view.console
            .iter()
            .any(|l| l.category == Category::Stderr && l.text == "warning from stderr"),
        "{:?}",
        view.console
    );
    assert!(
        view.console
            .iter()
            .any(|l| l.category == Category::Console && l.text.starts_with("stopped:"))
    );

    // Without focus the keys are not the console's.
    assert!(!state.debug_console_key(&KeyInput::Text("x".into())));
    state.debug_press("debug.console.focus");
    for ch in "xy".chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
    assert_eq!(state.debug_view().expect("panel").console_input, "xy");
    state.handle_key(KeyInput::Backspace);
    state.handle_key(KeyInput::Enter);
    assert!(wait_until(&mut state, |s| s.debug_view().is_some_and(
        |v| {
            v.console
                .iter()
                .any(|l| l.category == Category::Input && l.text == "> x")
                && v.console
                    .iter()
                    .any(|l| l.category == Category::Result && l.text == "x = 4")
        }
    )));
    // A failing expression is an error line; a slash line is a debugger command.
    for ch in "boom".chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
    state.handle_key(KeyInput::Enter);
    assert!(wait_until(&mut state, |s| s.debug_view().is_some_and(
        |v| v
            .console
            .iter()
            .any(|l| l.category == Category::Error && l.text.contains("not defined"))
    )));
    for ch in "/watch x".chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.debug_view().expect("panel").watches.len(), 1);
    // Up recalls the last line; Escape gives the keys back to the editor.
    state.handle_key(KeyInput::Up);
    assert_eq!(state.debug_view().expect("panel").console_input, "/watch x");
    state.handle_key(KeyInput::Escape);
    assert!(!state.debug_view().expect("panel").console_focus);
}

#[test]
fn run_in_terminal_types_the_command_into_the_integrated_terminal() {
    let Some((mut state, _dir, log)) = session_stopped("dbg-terminal", &["--run-in-terminal"])
    else {
        return;
    };
    assert!(wait_until(&mut state, |_| {
        requests(&log).iter().any(|r| {
            r["type"] == "response" && r["command"] == "runInTerminal" && r["success"] == true
        })
    }));
    assert!(wait_until(&mut state, |s| s.terminal_screen().is_some_and(
        |(lines, ..)| lines.iter().any(|l| l.trim() == "hello world")
    )));
    assert!(
        state
            .tools
            .debug
            .console
            .iter()
            .any(|l| l.text.starts_with("running in the terminal: "))
    );
}

#[test]
fn start_debugging_opens_a_child_session_and_the_switcher_selects_it() {
    let Some((mut state, _dir, log)) = session_stopped("dbg-child", &["--start-debugging"]) else {
        return;
    };
    assert!(wait_until(&mut state, |_| {
        requests(&log).iter().any(|r| {
            r["type"] == "response" && r["command"] == "startDebugging" && r["success"] == true
        })
    }));
    assert!(wait_until(&mut state, |s| {
        s.debug_view()
            .is_some_and(|v| v.sessions.len() == 2 && v.active_session == 1)
    }));
    assert!(
        wait_until(&mut state, |s| {
            s.tools.debug.phase() == Some(Phase::Stopped)
                && s.tools.debug.frames.first().is_some_and(|f| f.line == 2)
        }),
        "{:?} {}",
        state.tools.debug.console,
        state.status()
    );
    let view = state.debug_view().expect("panel");
    assert!(view.sessions[1].0.contains("child"), "{:?}", view.sessions);
    assert!(view.sessions.iter().all(|(_, _, live)| *live));
    assert!(state.debug_press("debug.session.0"));
    let view = state.debug_view().expect("panel");
    assert_eq!(view.active_session, 0);
    assert_eq!(view.sessions.len(), 2);
    assert!(
        view.sessions[0].0.contains("prog.py"),
        "{:?}",
        view.sessions
    );
    assert!(state.tools.debug.live());
    state.handle_command("/debug stop");
    assert!(!state.tools.debug.live());
    let view = state.debug_view().expect("panel");
    assert!(view.sessions.iter().all(|(_, _, live)| !live));
}

#[test]
fn inline_values_show_locals_at_their_assignment_lines() {
    let Some((mut state, _dir, _log)) = session_stopped("dbg-inline", &[]) else {
        return;
    };
    assert!(wait_until(&mut state, |s| {
        s.tools.debug.vars.iter().any(|v| v.name == "x")
    }));
    // The stub stops on line 2 (zero-based 1, `x = 1`) and reports x = line number.
    assert!(
        wait_until(&mut state, |s| s.editor_inline_value(1).is_some()),
        "{:?}",
        state.tools.debug.vars
    );
    assert_eq!(state.editor_inline_value(1).as_deref(), Some("x = 2"));
    assert_eq!(state.editor_inline_values(), vec![(1, "x = 2".to_owned())]);
    state.handle_command("/debug next");
    assert!(wait_until(&mut state, |s| {
        s.tools.debug.frames.first().is_some_and(|f| f.line == 3)
            && s.tools
                .debug
                .vars
                .iter()
                .any(|v| v.name == "x" && v.value == "3")
    }));
    assert!(
        wait_until(&mut state, |s| {
            s.editor_inline_value(2).as_deref() == Some("x = 3")
        }),
        "{:?}",
        state.editor_inline_values()
    );
    assert_eq!(state.editor_inline_value(1), None);
}

#[test]
fn a_breakpoint_moves_to_the_line_the_adapter_reports() {
    let Some((mut state, _dir, _program, _log)) = debug_state("dbg-shift", &["--shift-lines"])
    else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug stub prog.py");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    assert_eq!(state.tools.debug.frames[0].line, 3);
    assert_eq!(state.editor_breakpoints(), vec![2]);
    assert_eq!(state.editor_breakpoint_marks(), vec![(2, BpMark::Plain)]);
    assert!(wait_until(&mut state, |s| {
        s.debug_view()
            .expect("panel")
            .breakpoint_rows
            .iter()
            .any(|r| r.label == "prog.py:3")
    }));
}

#[test]
fn compounds_and_prelaunch_tasks_start_several_sessions() {
    let Some((mut state, dir, _program, log)) = debug_state("dbg-compound", &[]) else {
        return;
    };
    fs::create_dir_all(dir.join(".lumen")).expect("dir");
    fs::write(
        dir.join(".lumen/tasks.json"),
        r#"{"tasks": [
            {"label": "prep", "type": "shell", "command": "echo prelaunch-ran > prep.txt"},
            {"label": "fail", "type": "shell", "command": "exit 7"}
        ]}"#,
    )
    .expect("tasks");
    fs::write(
        dir.join(".lumen/launch.json"),
        r#"{
 "configurations": [
  {"name": "A", "type": "python", "request": "launch", "program": "${workspaceFolder}/prog.py"},
  {"name": "B", "type": "python", "request": "launch", "program": "${workspaceFolder}/prog.py"},
  {"name": "Failing", "type": "python", "request": "launch", "program": "${workspaceFolder}/prog.py", "preLaunchTask": "fail"}
 ],
 "compounds": [
  {"name": "Both", "configurations": ["A", "B"], "preLaunchTask": "prep"},
  {"name": "Broken", "configurations": ["A", "Missing"]}
 ]
}"#,
    )
    .expect("launch");
    state.toggle_breakpoint(1);
    state.handle_command("/debug run Broken");
    assert!(
        state
            .status()
            .contains("no launch configuration named `Missing`"),
        "{}",
        state.status()
    );
    state.handle_command("/debug run Failing");
    assert!(
        wait_until(&mut state, |s| {
            s.status()
                .contains("Pre-launch task `fail` failed (exit 7)")
        }),
        "{}",
        state.status()
    );
    assert!(!state.tools.debug.live());
    assert!(requests_named(&log, "launch").is_empty());

    state.handle_command("/debug run Both");
    assert!(
        wait_until(&mut state, |s| {
            s.debug_view().is_some_and(|v| v.sessions.len() == 2)
        }),
        "{}",
        state.status()
    );
    assert_eq!(
        fs::read_to_string(dir.join("prep.txt"))
            .unwrap_or_default()
            .trim(),
        "prelaunch-ran"
    );
    assert!(
        wait_until(&mut state, |s| {
            s.debug_view().is_some_and(|v| {
                v.sessions.len() == 2
                    && v.sessions
                        .iter()
                        .all(|(_, phase, live)| *live && *phase == Some(Phase::Stopped))
            })
        }),
        "{:?} {}",
        state.tools.debug.console,
        state.status()
    );
    let view = state.debug_view().expect("panel");
    assert_eq!(view.active_session, 0);
    assert!(state.debug_press("debug.session.1"));
    assert_eq!(state.debug_view().expect("panel").active_session, 1);
    assert!(
        wait_until(&mut state, |s| {
            s.tools.debug.frames.first().is_some_and(|f| f.line == 2)
        }),
        "{:?}",
        state.tools.debug.console
    );
    state.handle_command("/debug stop");
    assert!(!state.tools.debug.live());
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
    let program = dir.join("prog.py").display().to_string();
    assert_eq!(launch[0]["arguments"]["program"], program.as_str());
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
fn running_the_open_file_picks_the_adapter_of_its_language() {
    let Some((mut state, _dir, _program, log)) = debug_state("dbg-detect", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    // No launch.json: prog.py is Python, which debugpy runs as source.
    state.handle_command("/debug run");
    assert!(wait_until(&mut state, stopped), "{}", state.status());
    assert_eq!(
        requests_named(&log, "launch")[0]["arguments"]["type"],
        "python"
    );
    assert_eq!(state.debug_view().expect("panel").adapter, "debugpy");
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
    assert!(state.tools.debug.exception_filters.contains("uncaught"));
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
fn the_breakpoints_list_opens_and_removes_rows() {
    let Some((mut state, _dir, _program, _log)) = debug_state("dbg-bp-list", &[]) else {
        return;
    };
    state.toggle_breakpoint(1);
    state.handle_command("/debug break 3 log hi");
    state.handle_command("/debug fbreak run");
    state.handle_command("/debug panel");
    assert!(state.debug_press("debug.section.breakpoints"));
    assert_eq!(
        state.debug_view().expect("panel").section,
        Section::Breakpoints
    );
    assert!(state.debug_press("debug.bp.go.1"));
    assert_eq!(
        state.editor.as_ref().map(|e| e.cursor),
        Some(PROGRAM.find("    x += 1").unwrap_or(0))
    );
    assert!(state.debug_press("debug.bp.rm.1"));
    assert_eq!(state.editor_breakpoints(), vec![1]);
    assert!(state.debug_press("debug.bp.rm.1"));
    assert_eq!(state.debug_view().expect("panel").breakpoint_rows.len(), 1);
    assert!(state.debug_press("debug.scroll.down"));
    assert!(state.debug_press("debug.scroll.up"));
    assert_eq!(state.debug_view().expect("panel").scroll, 0);
}
