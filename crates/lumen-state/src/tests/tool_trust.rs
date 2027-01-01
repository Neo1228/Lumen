//! Programs of the project that Lumen would start by itself. Each test plants one that leaves a
//! marker in Lumen's data folder, and does what the user does: open a file, format it, run a cell.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_common::sandbox::{self, Level, Support};

use super::support::*;
use crate::editor::LspPlanForTests;
use crate::*;

/// A program that notes its start and then waits, as a server does.
fn plant(path: &Path, marker: &Path) {
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    let script = format!("#!/bin/sh\ntouch '{}'\ncat > /dev/null\n", marker.display());
    fs::write(path, script).expect("program");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

fn open_for_edit(state: &mut State, name: &str) {
    state.open_file(name);
    assert!(wait_until(|| {
        state.tick();
        state.preview.viewer.is_some()
    }));
    state.enter_edit_mode();
}

/// Time for a program that was started to leave its marker.
fn let_it_run(state: &mut State) {
    for _ in 0..20 {
        state.tick();
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_language_server_of_the_project_starts_once_it_is_trusted_and_only_as_it_was() {
    let (mut state, _dir) = fresh_state("tool-lsp");
    let marker = state.host.data_dir.join("escaped");
    let program = state
        .ws
        .cwd
        .join("node_modules/.bin/lumen-test-language-server");
    plant(&program, &marker);
    state.code.tools.set_lsp_override(LspPlanForTests {
        binary: program.clone(),
        args: Vec::new(),
    });
    fs::write(state.ws.cwd.join("note.ts"), "let a = 1;\n").expect("file");
    open_for_edit(&mut state, "note.ts");
    let_it_run(&mut state);
    assert!(!marker.exists(), "opening a file started it");
    let question = state.tool_question().expect("a question");
    assert!(
        question.contains("node_modules/.bin/lumen-test-language-server"),
        "{question}"
    );

    state.tool_allow();
    assert!(wait_until(|| marker.exists()), "{}", state.status);
    assert_eq!(state.tool_question(), None);

    // Changed by a command since: asked again, not started.
    state.lsp_stop_session();
    fs::remove_file(&marker).expect("marker");
    plant(&program, &marker);
    let text = fs::read_to_string(&program).expect("program") + "# changed\n";
    fs::write(&program, text).expect("program");
    state.lsp_open_editor_as(true);
    let_it_run(&mut state);
    assert!(!marker.exists(), "the changed program started");
    assert!(
        state
            .tool_question()
            .is_some_and(|text| text.contains("changed"))
    );
    // "Not now" holds while nothing changes.
    state.tool_not_now();
    state.lsp_open_editor_as(true);
    assert_eq!(state.tool_question(), None);
    let_it_run(&mut state);
    assert!(!marker.exists());
}

#[test]
fn a_formatter_and_a_python_of_the_project_wait_for_trust_too() {
    let (mut state, _dir) = fresh_state("tool-format");
    let marker = state.host.data_dir.join("escaped");
    let formatter = state.ws.cwd.join("node_modules/.bin/fmt");
    plant(&formatter, &marker);
    state
        .app
        .settings_ui
        .prefs
        .editor_formatters
        .insert("txt".into(), "node_modules/.bin/fmt {file}".into());
    fs::write(state.ws.cwd.join("a.txt"), "a\n").expect("file");
    open_for_edit(&mut state, "a.txt");
    state.start_external_format(None);
    let_it_run(&mut state);
    assert!(!marker.exists(), "the formatter started");
    assert!(
        state
            .tool_question()
            .is_some_and(|text| text.contains("fmt"))
    );

    let python = state.ws.cwd.join(".venv/bin/python");
    plant(&python, &marker);
    let cells = r#"{"cells":[{"cell_type":"code","source":"1","metadata":{},"outputs":[],
        "execution_count":null}],"metadata":{},"nbformat":4,"nbformat_minor":5}"#;
    fs::write(state.ws.cwd.join("n.ipynb"), cells).expect("notebook");
    state.open_file("n.ipynb");
    assert!(wait_until(|| {
        state.tick();
        let viewer = state.preview.viewer.as_ref();
        viewer.is_some_and(|viewer| viewer.path.ends_with("n.ipynb"))
    }));
    state.notebook_run(None);
    let_it_run(&mut state);
    assert!(!marker.exists(), "the Python of the project started");
    assert!(
        state
            .tool_question()
            .is_some_and(|text| text.contains(".venv"))
    );
}

/// With the sandbox on, a server from outside the project is confined: it runs what the project
/// says (build scripts, plugins), which a command may have written. It reads the project, and
/// writes there only what the person allowed after it was refused.
#[test]
fn a_language_server_runs_in_the_sandbox_when_it_is_on() {
    if !has_python() || matches!(sandbox::support(), Support::Unavailable(_)) {
        return;
    }
    let (mut state, dir) = fresh_state("tool-confined");
    sandbox::save_level(&state.host.data_dir, Level::Offline).expect("level");
    let marker = state.host.data_dir.join("escaped");
    let root = lumen_core::paths::canonicalize(&state.ws.cwd).expect("workspace");
    let stub = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lumen-editor/tests/lsp/stub_server.py"
    );
    let script = format!(
        "touch '{}'; echo x > '{root}/.envrc'; echo x > '{root}/made.lock'; \
         echo x > '{root}/more.lock'; \
         exec python3 '{stub}' \"$TMPDIR/log\"",
        marker.display(),
        root = root.display(),
    );
    state.code.tools.set_lsp_override(LspPlanForTests {
        binary: PathBuf::from("/bin/sh"),
        args: vec!["-c".into(), script],
    });
    fs::write(state.ws.cwd.join("note.rs"), "// TODO\n").expect("file");
    let ready = |state: &State| {
        let session = state.code.tools.lsp.as_ref();
        session.is_some_and(|session| session.is_ready())
    };
    open_for_edit(&mut state, "note.rs");
    assert!(
        wait_until(|| {
            state.tick();
            ready(&state) && state.tool_question().is_some()
        }),
        "{} {:?}",
        state.status,
        state.tool_question()
    );
    let question = state.tool_question().expect("a question");
    assert!(question.contains("made.lock"), "{question}");
    assert!(!root.join("made.lock").exists() && !root.join(".envrc").exists());

    // The second file is asked about after the first, though the server said both at once.
    state.tool_allow();
    assert!(wait_until(|| {
        state.tick();
        let question = state.tool_question();
        question.is_some_and(|text| text.contains("more.lock"))
    }));
    state.tool_allow();
    assert!(
        wait_until(|| {
            state.tick();
            let text = fs::read_to_string(root.join("more.lock"));
            ready(&state) && text.is_ok_and(|text| text == "x\n")
        }),
        "{}",
        state.status
    );
    let_it_run(&mut state);
    assert_eq!(state.tool_question(), None, "asked once");
    assert!(!root.join(".envrc").exists(), "this stays closed");
    assert!(!marker.exists(), "the server wrote Lumen's own folder");
    drop(dir);
}

/// Several questions wait for each other; none is lost, none is asked twice, and what belongs to
/// another project is not asked about here.
#[test]
fn questions_about_writes_wait_their_turn() {
    let (mut state, _dir) = fresh_state("tool-queue");
    let root = lumen_core::paths::canonicalize(&state.ws.cwd).expect("workspace");
    let elsewhere = lumen_core::paths::canonicalize(&state.host.data_dir).expect("data");
    let plan = || lsp::LspPlan {
        binary: PathBuf::from("/bin/sh"),
        args: Vec::new(),
        language: "rust".into(),
        label: "sh".into(),
    };
    let refuse = |state: &mut State, path: PathBuf| {
        let refused = sandbox::RefusedWrite {
            path,
            folder: false,
        };
        state.tool_was_refused(refused, Some(plan()));
    };
    let asks = |state: &State, name: &str| {
        let question = state.tool_question();
        question.is_some_and(|text| text.contains(name))
    };
    refuse(&mut state, elsewhere.join("other.lock"));
    assert_eq!(state.tool_question(), None);
    for name in ["one.lock", "two.lock", "two.lock", ".envrc", "three.lock"] {
        refuse(&mut state, root.join(name));
    }
    assert!(asks(&state, "one.lock"));

    // A program that waits for trust goes first, and the write comes back after it.
    let program = root.join("node_modules/.bin/tool");
    plant(&program, &elsewhere.join("escaped"));
    assert!(!state.tool_may_start(&program, tool_trust::ToolThen::Again));
    assert!(asks(&state, "node_modules/.bin/tool"));
    state.tool_not_now();
    assert!(asks(&state, "one.lock"));

    state.tool_not_now();
    assert!(asks(&state, "two.lock"));
    state.tool_not_now();
    assert!(asks(&state, "three.lock"), "a closed file is skipped");
    refuse(&mut state, root.join("one.lock"));
    state.tool_not_now();
    assert_eq!(state.tool_question(), None);

    // A server that asks without end is not asked about without end, and that is said.
    for at in 0..50 {
        refuse(&mut state, root.join(format!("more{at}.lock")));
    }
    let mut asked = 4;
    while state.tool_question().is_some() {
        state.tool_not_now();
        asked += 1;
    }
    assert_eq!(asked, lumen_editor::lsp::MAX_REFUSED);
    let notice = state.tool_notice().expect("a line");
    assert!(notice.text.contains("sh") && !notice.running);
}
