//! The debugger through State against a REAL debug adapter and a real compiled program.
//!
//! Opt-in: `#[ignore]`d. Needs a DAP adapter that debugs native code and a `rustc`:
//!
//! * `LUMEN_DAP_BIN`: the adapter (default `lldb-dap` on `PATH`, else `xcrun -f lldb-dap`),
//! * `LUMEN_DAP_RUSTC`: the compiler (default `rustc` on `PATH`).
//!
//! More tests cover a launch.json configuration with a conditional breakpoint, a watch and the
//! thread list, and an attach by pid (needs permission to attach).
//!
//! A debugpy test drives debugpy (`LUMEN_DEBUGPY=1`, with `debugpy` importable by `python3`,
//! such as `PYTHONPATH=/tmp/dbgpy` after `pip install --target /tmp/dbgpy debugpy`).
//!
//! It compiles a small Rust program with `-g`, sets a breakpoint, launches, continues to the
//! breakpoint, reads the stack and variables, steps over, evaluates, runs to the end and stops,
//! and prints the time of each step:
//!
//! ```text
//! LUMEN_DAP_BIN=/Library/Developer/CommandLineTools/usr/bin/lldb-dap \
//!   cargo test -p lumen-state real_debug_adapter -- --ignored --nocapture
//! ```

use std::fs;
use std::process::Command;

use super::support::*;
use crate::*;

/// An adapter may report the real path of a file the editor opened through a symbolic link.
#[test]
#[cfg(unix)]
fn the_stopped_line_matches_a_frame_path_through_a_symbolic_link() {
    let dir = fresh_dir("dbg-link");
    let real = dir.join("real");
    fs::create_dir_all(&real).expect("dir");
    fs::write(real.join("prog.py"), "a = 1\nb = 2\n").expect("write");
    std::os::unix::fs::symlink(&real, dir.join("link")).expect("link");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("link/prog.py");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    let frame = |path: PathBuf| Frame {
        id: 1,
        name: "main".into(),
        path: path.display().to_string(),
        line: 2,
    };
    state.set_debug_stopped_for_test(vec![frame(real.join("prog.py"))]);
    assert_eq!(state.editor_debug_line(), Some(1));
    state.set_debug_stopped_for_test(vec![frame(real.join("other.py"))]);
    assert_eq!(state.editor_debug_line(), None);
}

const SOURCE: &str = "#[inline(never)]\nfn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\nfn main() {\n    let first = 40;\n    let second = first + 2;\n    let total = add(first, second);\n    println!(\"total {total}\");\n}\n";

fn adapter() -> Option<PathBuf> {
    let runs = |p: &Path| {
        Command::new(p)
            .arg("--help")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if let Some(p) = std::env::var_os("LUMEN_DAP_BIN").map(PathBuf::from) {
        return runs(&p).then_some(p);
    }
    let on_path = PathBuf::from("lldb-dap");
    if runs(&on_path) {
        return Some(on_path);
    }
    let out = Command::new("xcrun")
        .args(["-f", "lldb-dap"])
        .output()
        .ok()?;
    let found = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    (out.status.success() && runs(&found)).then_some(found)
}

fn wait_for(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) -> Duration {
    let start = Instant::now();
    loop {
        state.tick();
        if done(state) {
            return start.elapsed();
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "timed out waiting for {what}; console: {:?}, status: {}",
            state.tools.debug.console,
            state.status()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "needs a real DAP adapter (LUMEN_DAP_BIN) and rustc"]
fn real_adapter_breakpoint_stack_variables_step_and_stop() {
    let Some(adapter) = adapter() else {
        eprintln!("no lldb-dap found: set LUMEN_DAP_BIN");
        return;
    };
    let rustc = std::env::var_os("LUMEN_DAP_RUSTC").unwrap_or_else(|| "rustc".into());
    let dir = fresh_dir("real-dap");
    let source = dir.join("target_prog.rs");
    fs::write(&source, SOURCE).expect("write source");
    let binary = dir.join("target_prog");
    let built = Command::new(&rustc)
        .args(["-g", "-C", "opt-level=0", "--edition", "2024", "-o"])
        .arg(&binary)
        .arg(&source)
        .output()
        .expect("run rustc");
    assert!(
        built.status.success(),
        "rustc: {}",
        String::from_utf8_lossy(&built.stderr)
    );

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(adapter, Vec::new());
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("target_prog.rs");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    // Line 8 (`let second = first + 2;`), zero-based 7.
    state.toggle_breakpoint(7);

    let total = Instant::now();
    state.handle_command(&format!("/debug lldb-dap {}", binary.display()));
    let t_stop = wait_for(&mut state, "the breakpoint stop and its stack", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped) && !s.tools.debug.frames.is_empty()
    });
    let top = state.tools.debug.frames[0].clone();
    assert!(top.name.contains("main"), "frame: {top:?}");
    assert_eq!(top.line, 8, "stopped at the breakpoint line: {top:?}");
    assert_eq!(state.editor_debug_line(), Some(7));

    let t_vars = wait_for(&mut state, "locals", |s| {
        s.tools.debug.vars.iter().any(|v| v.name == "first")
    });
    let first = state
        .tools
        .debug
        .vars
        .iter()
        .find(|v| v.name == "first")
        .cloned()
        .expect("first");
    assert_eq!(first.value, "40", "{first:?}");
    wait_for(&mut state, "the inline value of first", |s| {
        s.editor_inline_value(6).as_deref() == Some("first = 40")
    });

    // Step over: `second` is now 42.
    state.handle_command("/debug next");
    let t_step = wait_for(&mut state, "step over", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped)
            && s.tools.debug.frames.first().is_some_and(|f| f.line == 9)
            && s.tools.debug.vars.iter().any(|v| v.name == "second")
    });
    wait_for(&mut state, "the inline value of second", |s| {
        s.editor_inline_value(7).as_deref() == Some("second = 42")
    });
    state.handle_command("/debug eval first + second");
    let t_eval = wait_for(&mut state, "evaluate", |s| {
        s.tools
            .debug
            .console
            .iter()
            .any(|l| l.text.contains("= 82") || l.text.trim() == "82")
    });

    // Step into `add`.
    state.handle_command("/debug in");
    let t_in = wait_for(&mut state, "step in", |s| {
        s.tools
            .debug
            .frames
            .first()
            .is_some_and(|f| f.name.contains("add"))
    });

    state.handle_command("/debug continue");
    let t_end = wait_for(&mut state, "the program to end", |s| {
        s.tools.debug.phase() == Some(Phase::Ended) || !s.tools.debug.live()
    });
    assert!(
        state
            .tools
            .debug
            .console
            .iter()
            .any(|l| l.text.contains("total 82") || l.text.contains("program ended")),
        "console: {:?}",
        state.tools.debug.console
    );
    eprintln!(
        "real adapter timings: launch->stopped+stack {t_stop:?}, locals {t_vars:?}, step over {t_step:?}, eval {t_eval:?}, step in {t_in:?}, continue->end {t_end:?}, whole {:?}",
        total.elapsed()
    );
}

const PY_SOURCE: &str = "def add(a, b):\n    return a + b\n\n\nfirst = 40\nsecond = first + 2\ntotal = add(first, second)\nprint('total', total)\n";

#[test]
#[ignore = "needs debugpy importable by python3 and LUMEN_DEBUGPY=1"]
fn real_debugpy_breakpoint_stack_variables_step_and_stop() {
    if std::env::var_os("LUMEN_DEBUGPY").is_none() {
        eprintln!("set LUMEN_DEBUGPY=1 (and PYTHONPATH) to run this");
        return;
    }
    let dir = fresh_dir("real-debugpy");
    fs::write(dir.join("prog.py"), PY_SOURCE).expect("write source");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(
        PathBuf::from("python3"),
        vec!["-m".into(), "debugpy.adapter".into()],
    );
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("prog.py");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    state.toggle_breakpoint(5);
    let total = Instant::now();
    state.handle_command("/debug debugpy prog.py");
    let t_stop = wait_for(&mut state, "the breakpoint stop and its stack", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped) && !s.tools.debug.frames.is_empty()
    });
    assert_eq!(state.tools.debug.frames[0].line, 6);
    assert_eq!(state.editor_debug_line(), Some(5));
    wait_for(&mut state, "locals", |s| {
        s.tools
            .debug
            .vars
            .iter()
            .any(|v| v.name == "first" && v.value == "40")
    });
    wait_for(&mut state, "the inline value of first", |s| {
        s.editor_inline_value(4).as_deref() == Some("first = 40")
    });
    state.handle_command("/debug next");
    wait_for(&mut state, "step over", |s| {
        s.tools.debug.frames.first().is_some_and(|f| f.line == 7)
            && s.tools
                .debug
                .vars
                .iter()
                .any(|v| v.name == "second" && v.value == "42")
    });
    state.handle_command("/debug in");
    wait_for(&mut state, "step in", |s| {
        s.tools
            .debug
            .frames
            .first()
            .is_some_and(|f| f.name == "add")
    });
    state.handle_command("/debug eval a + b");
    wait_for(&mut state, "evaluate", |s| {
        s.tools.debug.console.iter().any(|l| l.text.trim() == "82")
    });
    state.handle_command("/debug continue");
    wait_for(&mut state, "the program to end", |s| {
        s.tools.debug.phase() == Some(Phase::Ended) || !s.tools.debug.live()
    });
    eprintln!(
        "debugpy timings: launch->stopped+stack {t_stop:?}, whole {:?}",
        total.elapsed()
    );
}

const LOOP_SOURCE: &str = "fn main() {\n    let mut sum = 0;\n    for i in 0..10 {\n        sum += i;\n    }\n    println!(\"sum {sum}\");\n}\n";

/// Compile `source` with debug info into `dir/target_prog`.
fn build(dir: &Path, source: &str) -> PathBuf {
    let rustc = std::env::var_os("LUMEN_DAP_RUSTC").unwrap_or_else(|| "rustc".into());
    let file = dir.join("target_prog.rs");
    fs::write(&file, source).expect("write source");
    let binary = dir.join("target_prog");
    let built = Command::new(&rustc)
        .args(["-g", "-C", "opt-level=0", "--edition", "2024", "-o"])
        .arg(&binary)
        .arg(&file)
        .output()
        .expect("run rustc");
    assert!(
        built.status.success(),
        "rustc: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    binary
}

/// A launch.json configuration, a conditional breakpoint, a watch and the thread list against
/// the real lldb-dap.
#[test]
#[ignore = "needs a real DAP adapter (LUMEN_DAP_BIN) and rustc"]
fn real_adapter_launch_json_conditional_breakpoint_watch_and_threads() {
    let Some(adapter) = adapter() else {
        eprintln!("no lldb-dap found: set LUMEN_DAP_BIN");
        return;
    };
    let dir = fresh_dir("real-dap-cfg");
    build(&dir, LOOP_SOURCE);
    fs::create_dir_all(dir.join(".lumen")).expect("dir");
    fs::write(
        dir.join(".lumen/launch.json"),
        "{\n // the loop\n \"configurations\": [{\"name\": \"loop\", \"type\": \"lldb-dap\", \"request\": \"launch\", \"program\": \"${workspaceFolder}/target_prog\", \"stopOnEntry\": false,}]\n}",
    )
    .expect("launch.json");

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(adapter, Vec::new());
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("target_prog.rs");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    // `sum += i;` is line 4; stop only when i is 5. Watch `sum`.
    state.handle_command("/debug break 4 if i == 5");
    state.handle_command("/debug watch sum");
    state.handle_command("/debug run loop");
    let t_stop = wait_for(&mut state, "the conditional stop", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped) && !s.tools.debug.frames.is_empty()
    });
    assert_eq!(state.tools.debug.frames[0].line, 4);
    wait_for(&mut state, "locals", |s| {
        s.tools
            .debug
            .vars
            .iter()
            .any(|v| v.name == "i" && v.value == "5")
    });
    wait_for(&mut state, "the watch value", |s| {
        s.tools
            .debug
            .watches
            .first()
            .is_some_and(|w| w.value == "10" && !w.error)
    });
    assert!(!state.tools.debug.threads.is_empty(), "the thread list");
    let view = state.debug_view().expect("panel");
    assert!(view.threads.iter().any(|t| t.id == view.thread));
    assert_eq!(
        state.editor_breakpoint_marks(),
        vec![(3, BpMark::Conditional)]
    );
    eprintln!("real lldb-dap launch.json + conditional stop: {t_stop:?}");

    // Restart runs the same session to the same stop.
    state.handle_command("/debug restart");
    wait_for(&mut state, "the stop after a restart", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped)
            && s.tools.debug.frames.first().is_some_and(|f| f.line == 4)
            && s.tools
                .debug
                .vars
                .iter()
                .any(|v| v.name == "i" && v.value == "5")
    });
    state.handle_command("/debug stop");
    assert!(!state.tools.debug.live());
}

/// Attach lldb-dap to a running process by pid.
#[test]
#[ignore = "needs lldb-dap and permission to attach (macOS: DevToolsSecurity / developer mode)"]
fn real_adapter_attaches_to_a_running_process() {
    let Some(adapter) = adapter() else {
        eprintln!("no lldb-dap found: set LUMEN_DAP_BIN");
        return;
    };
    let dir = fresh_dir("real-dap-attach");
    let binary = build(
        &dir,
        "fn main() {\n    let mut n = 0u64;\n    loop {\n        n = n.wrapping_add(1);\n        std::thread::sleep(std::time::Duration::from_millis(20));\n        if n == u64::MAX {\n            break;\n        }\n    }\n}\n",
    );
    let mut child = Command::new(&binary).spawn().expect("spawn target");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(adapter, Vec::new());
    *state.raw().cwd = dir.to_path_buf();
    state.handle_command(&format!("/debug attach lldb-dap {}", child.id()));
    wait_for(&mut state, "the attach to run", |s| {
        s.tools.debug.phase() == Some(Phase::Running)
    });
    state.handle_command("/debug pause");
    wait_for(&mut state, "the pause stack", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped) && !s.tools.debug.frames.is_empty()
    });
    state.handle_command("/debug disconnect");
    // The debugger reaps its attached child, so `try_wait` is no witness: ask the system.
    let alive = Command::new("kill")
        .args(["-0", &child.id().to_string()])
        .status()
        .is_ok_and(|s| s.success());
    let _ = child.kill();
    let _ = child.wait();
    assert!(alive, "a detach leaves the attached process running");
}

const LOOP_PY: &str = "total = 0\nfor i in range(10):\n    total += i\nprint('total', total)\n";

/// debugpy: a launch.json configuration, a conditional breakpoint and a watch.
#[test]
#[ignore = "needs debugpy importable by python3 and LUMEN_DEBUGPY=1"]
fn real_debugpy_launch_json_conditional_breakpoint_and_watch() {
    if std::env::var_os("LUMEN_DEBUGPY").is_none() {
        eprintln!("set LUMEN_DEBUGPY=1 (and PYTHONPATH) to run this");
        return;
    }
    let dir = fresh_dir("real-debugpy-cfg");
    fs::write(dir.join("loop.py"), LOOP_PY).expect("write source");
    fs::create_dir_all(dir.join(".vscode")).expect("dir");
    fs::write(
        dir.join(".vscode/launch.json"),
        "{\"version\": \"0.2.0\", \"configurations\": [{\"name\": \"loop\", \"type\": \"python\", \"request\": \"launch\", \"program\": \"${file}\", \"console\": \"internalConsole\", \"justMyCode\": false}]}",
    )
    .expect("launch.json");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(
        PathBuf::from("python3"),
        vec!["-m".into(), "debugpy.adapter".into()],
    );
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("loop.py");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    state.handle_command("/debug break 3 if i == 4");
    state.handle_command("/debug watch total * 2");
    state.handle_command("/debug run loop");
    wait_for(&mut state, "the conditional stop", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped)
            && s.tools.debug.frames.first().is_some_and(|f| f.line == 3)
            && s.tools
                .debug
                .vars
                .iter()
                .any(|v| v.name == "i" && v.value == "4")
    });
    wait_for(&mut state, "the watch", |s| {
        s.tools
            .debug
            .watches
            .first()
            .is_some_and(|w| w.value == "12" && !w.error)
    });
    assert!(!state.tools.debug.threads.is_empty());
    state.handle_command("/debug continue");
    wait_for(&mut state, "the program to end", |s| {
        s.tools.debug.phase() == Some(Phase::Ended) || !s.tools.debug.live()
    });
    let stdout: String = state
        .tools
        .debug
        .console
        .iter()
        .filter(|l| l.category == Category::Stdout)
        .map(|l| l.text.as_str())
        .collect();
    assert!(stdout.contains("total 45"), "{stdout:?}");
}

const SUBMAIN: &str = "import subprocess, sys\nprint('main')\nsubprocess.run([sys.executable, 'subchild.py'])\nprint('main done')\n";
const SUBCHILD: &str = "x = 1\ny = x + 1\nprint('child', y)\n";

/// Attach to a debugpy debug server started by `python -m debugpy --listen`.
#[test]
#[ignore = "needs debugpy importable by python3 and LUMEN_DEBUGPY=1"]
fn real_debugpy_attaches_to_a_listen_server_over_tcp() {
    if std::env::var_os("LUMEN_DEBUGPY").is_none() {
        eprintln!("set LUMEN_DEBUGPY=1 (and PYTHONPATH) to run this");
        return;
    }
    let dir = fresh_dir("real-debugpy-listen");
    fs::write(dir.join("prog.py"), PY_SOURCE).expect("write source");
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .expect("port")
        .local_addr()
        .expect("addr")
        .port();
    let mut server = Command::new("python3")
        .args([
            "-m",
            "debugpy",
            "--listen",
            &format!("127.0.0.1:{port}"),
            "--wait-for-client",
            "prog.py",
        ])
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn debugpy --listen");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("prog.py");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    state.toggle_breakpoint(5);
    let total = Instant::now();
    state.handle_command(&format!("/debug attach debugpy 127.0.0.1:{port}"));
    let t_stop = wait_for(&mut state, "the breakpoint stop and its stack", |s| {
        s.tools.debug.phase() == Some(Phase::Stopped) && !s.tools.debug.frames.is_empty()
    });
    assert_eq!(state.tools.debug.frames[0].line, 6);
    assert_eq!(state.editor_debug_line(), Some(5));
    wait_for(&mut state, "locals", |s| {
        s.tools
            .debug
            .vars
            .iter()
            .any(|v| v.name == "first" && v.value == "40")
    });
    state.handle_command("/debug continue");
    wait_for(&mut state, "the program to end", |s| {
        s.tools.debug.phase() == Some(Phase::Ended) || !s.tools.debug.live()
    });
    let _ = server.kill();
    let _ = server.wait();
    eprintln!(
        "debugpy --listen attach: stop {t_stop:?}, whole {:?}",
        total.elapsed()
    );
}

/// debugpy `subProcess` child sessions: the adapter's `startDebugging` request starts a second
/// DAP session on the same TCP adapter and stops in the child process.
#[test]
#[ignore = "needs debugpy importable by python3 and LUMEN_DEBUGPY=1"]
fn real_debugpy_subprocess_opens_a_child_session() {
    if std::env::var_os("LUMEN_DEBUGPY").is_none() {
        eprintln!("set LUMEN_DEBUGPY=1 (and PYTHONPATH) to run this");
        return;
    }
    let dir = fresh_dir("real-debugpy-sub");
    fs::write(dir.join("submain.py"), SUBMAIN).expect("write main");
    fs::write(dir.join("subchild.py"), SUBCHILD).expect("write child");
    fs::create_dir_all(dir.join(".lumen")).expect("dir");
    fs::write(
        dir.join(".lumen/launch.json"),
        r#"{"configurations": [{"name": "sub", "type": "python", "request": "launch",
            "program": "${workspaceFolder}/submain.py", "console": "internalConsole",
            "justMyCode": false, "subProcess": true}]}"#,
    )
    .expect("launch.json");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_debug_adapter_for_test(
        PathBuf::from("python3"),
        vec![
            "-m".into(),
            "debugpy.adapter".into(),
            "--port".into(),
            "{port}".into(),
        ],
    );
    *state.raw().cwd = dir.to_path_buf();
    state.open_file("subchild.py");
    wait_for(&mut state, "the viewer", |s| s.inspector().viewer.is_some());
    state.enter_edit_mode();
    state.toggle_breakpoint(1);
    state.handle_command("/debug run sub");
    wait_for(&mut state, "the child session to stop", |s| {
        s.debug_view().is_some_and(|v| v.sessions.len() == 2)
            && s.tools.debug.phase() == Some(Phase::Stopped)
            && s.tools
                .debug
                .frames
                .first()
                .is_some_and(|f| f.path.ends_with("subchild.py"))
    });
    let view = state.debug_view().expect("panel");
    assert_eq!(view.sessions.len(), 2, "{:?}", view.sessions);
    assert_eq!(view.active_session, 1, "{:?}", view.sessions);
    assert!(
        view.sessions[1].0.contains("Subprocess") || view.sessions[1].0.contains("subchild"),
        "{:?}",
        view.sessions
    );
    wait_for(&mut state, "the child locals", |s| {
        s.tools
            .debug
            .vars
            .iter()
            .any(|v| v.name == "x" && v.value == "1")
    });
    state.handle_command("/debug stop");
    assert!(!state.tools.debug.live());
}
