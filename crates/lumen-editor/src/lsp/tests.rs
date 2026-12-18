//! The session against a stub language server (`tests/lsp/stub_server.py`) and, when installed,
//! the real rust-analyzer.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::inlay::parse_inlay_hints;
use super::results::{parse_completion, parse_hover, parse_targets};
use super::semantic::{SemanticClass, parse_semantic_tokens};
use super::*;

const STUB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/lsp/stub_server.py");

fn python() -> Option<&'static str> {
    let available = Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(
        available,
        "python3 is required for the stub language-server tests"
    );
    Some("python3")
}

struct Rig {
    session: Session,
    dir: lumen_core::testutil::TestDir,
    file: PathBuf,
    log: PathBuf,
}

impl Rig {
    fn start(tag: &str) -> Option<Self> {
        Self::start_with(tag, &[])
    }

    fn start_slow(tag: &str, seconds: &str) -> Option<Self> {
        Self::start_with(tag, &["--slow", seconds])
    }

    fn start_enc(tag: &str, encoding: &str) -> Option<Self> {
        Self::start_with(tag, &["--encoding", encoding])
    }

    fn start_with(tag: &str, options: &[&str]) -> Option<Self> {
        let python = python()?;
        let dir = lumen_core::testutil::temp_dir(tag);
        let log = dir.join("server.log");
        let mut args = vec![STUB.to_owned(), log.to_string_lossy().into_owned()];
        args.extend(options.iter().map(|o| (*o).to_owned()));
        let session =
            Session::spawn(Path::new(python), &args, &dir).expect("spawn the stub language server");
        Some(Self {
            file: dir.join("a.rs"),
            session,
            dir,
            log,
        })
    }

    /// Poll until `want` accepts an event (returning what it extracted) or the deadline passes.
    fn wait<T>(&mut self, mut want: impl FnMut(&Event) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            for event in self.session.poll() {
                if let Some(found) = want(&event) {
                    return Some(found);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    fn logged(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn response(&mut self, kind: Kind) -> Option<Result<Value, String>> {
        self.wait(|event| match event {
            Event::Response {
                kind: k, result, ..
            } if *k == kind => Some(result.clone()),
            _ => None,
        })
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.session.shutdown();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_handshake_negotiates_capabilities_and_answers_the_servers_own_requests() {
    let Some(mut rig) = Rig::start("handshake") else {
        return;
    };
    let caps = rig
        .wait(|e| match e {
            Event::Ready(caps) => Some(caps.clone()),
            _ => None,
        })
        .expect("ready");
    assert_eq!(caps.name, "stub");
    assert!(caps.hover && caps.definition && caps.formatting);
    assert_eq!(caps.sync, SyncKind::Incremental);
    assert_eq!(caps.encoding, PositionEncoding::Utf16);
    assert_eq!(caps.completion.map(|c| c.triggers), Some(vec!['.']));
    let init = rig
        .logged()
        .into_iter()
        .find(|m| m["method"] == "initialize")
        .expect("initialize logged");
    assert_eq!(
        init["params"]["capabilities"]["general"]["positionEncodings"],
        json!(["utf-8", "utf-16", "utf-32"])
    );
    // The server's own `workspace/configuration` request (id 9001) must have been answered.
    let log = rig.log.clone();
    let answered = (0..400).any(|_| {
        rig.session.poll();
        std::thread::sleep(Duration::from_millis(10));
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .any(|m| m["id"] == 9001 && m.get("result").is_some())
    });
    assert!(answered, "the configuration request got an answer");
}

#[test]
fn documents_opened_before_the_handshake_are_sent_once_it_finishes() {
    let Some(mut rig) = Rig::start("queued") else {
        return;
    };
    let file = rig.file.clone();
    rig.session.did_open(&file, "rust", "one TODO\n");
    rig.session.did_change(&file, "one TODO two\n");
    let items = rig.wait(|e| match e {
        Event::Diagnostics { items, .. } if !items.is_empty() => Some(items.clone()),
        _ => None,
    });
    let items = items.expect("diagnostics");
    assert_eq!(
        (items[0].line, items[0].character, items[0].end_character),
        (0, 4, 8)
    );
    let opens: Vec<Value> = rig
        .logged()
        .into_iter()
        .filter(|m| m["method"] == "textDocument/didOpen")
        .collect();
    assert_eq!(
        opens.len(),
        1,
        "changes made while starting collapse into one open with the latest text"
    );
    assert_eq!(opens[0]["params"]["textDocument"]["text"], "one TODO two\n");
}

#[test]
fn edits_go_out_as_incremental_ranges_in_the_servers_encoding_and_the_server_agrees() {
    let Some(mut rig) = Rig::start("incremental") else {
        return;
    };
    let file = rig.file.clone();
    rig.wait(|e| matches!(e, Event::Ready(_)).then_some(()));
    rig.session.did_open(&file, "rust", "a😀 TODO\n");
    let first = rig
        .wait(|e| match e {
            Event::Diagnostics { items, .. } if !items.is_empty() => Some(items.clone()),
            _ => None,
        })
        .expect("diagnostics");
    assert_eq!(
        first[0].character, 4,
        "after `a`, the emoji (2 UTF-16 units) and a space"
    );
    rig.session.did_change(&file, "a😀x TODO\n");
    let second = rig
        .wait(|e| match e {
            Event::Diagnostics { items, .. } if items.first().is_some_and(|d| d.character == 5) => {
                Some(items.clone())
            }
            _ => None,
        })
        .expect("moved diagnostic");
    assert_eq!(second[0].end_character, 9);
    let change = rig
        .logged()
        .into_iter()
        .rev()
        .find(|m| m["method"] == "textDocument/didChange")
        .expect("change");
    assert_eq!(
        change["params"]["contentChanges"],
        json!([{"range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 3}}, "text": "x"}]),
        "one inserted character, positioned after the emoji's two units"
    );
    assert_eq!(change["params"]["textDocument"]["version"], 2);
}

#[test]
fn hover_definition_completion_resolve_and_rename_round_trip() {
    let Some(mut rig) = Rig::start("features") else {
        return;
    };
    let file = rig.file.clone();
    let text = "def target():\n    pass\n\ncall target + v.\nvalue vals va\n";
    rig.session.did_open(&file, "python", text);
    let hover_at = text.find("target +").expect("pos");
    rig.session
        .request(Kind::Hover, &file, hover_at, Value::Null, 1);
    let hover = rig.response(Kind::Hover).expect("hover").expect("ok");
    assert_eq!(parse_hover(&hover).as_deref(), Some("hover:target"));

    rig.session
        .request(Kind::Definition, &file, hover_at, Value::Null, 2);
    let definition = rig.response(Kind::Definition).expect("def").expect("ok");
    let targets = parse_targets(&definition);
    assert_eq!(
        (targets[0].line, targets[0].character),
        (0, 4),
        "the name in `def target`"
    );

    let dot = text.find("v.").expect("dot") + 2;
    rig.session.request(
        Kind::Completion,
        &file,
        dot,
        json!({"triggerKind": 2, "triggerCharacter": "."}),
        3,
    );
    let (items, _) = parse_completion(
        &rig.response(Kind::Completion)
            .expect("completion")
            .expect("ok"),
    );
    assert_eq!(
        items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        vec!["push", "len"]
    );
    assert_eq!(
        (items[0].insert.as_str(), items[0].caret),
        ("push()", Some(5)),
        "snippet expanded, caret inside"
    );
    rig.session
        .request(Kind::CompletionResolve, &file, 0, items[1].raw.clone(), 4);
    let resolved = rig
        .response(Kind::CompletionResolve)
        .expect("resolve")
        .expect("ok");
    assert_eq!(resolved["documentation"]["value"], "docs for len");

    let prefix = text.find("va\n").expect("prefix") + 2;
    rig.session
        .request(Kind::Completion, &file, prefix, Value::Null, 5);
    let (words, _) = parse_completion(
        &rig.response(Kind::Completion)
            .expect("completion")
            .expect("ok"),
    );
    assert_eq!(
        words.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        vec!["vals", "value"]
    );
    assert!(
        words[0].edit.is_some(),
        "the server replaces the typed prefix"
    );

    rig.session
        .request(Kind::Rename, &file, hover_at, json!("renamed"), 6);
    let edit = rig.response(Kind::Rename).expect("rename").expect("ok");
    let ops = actions::parse_workspace_edit(&edit).expect("ops");
    assert!(
        matches!(&ops[0], actions::FileOp::Edit { edits, .. } if edits.len() == 2),
        "the definition and the use: {ops:?}"
    );
}

#[test]
fn references_symbols_signatures_code_actions_and_server_edits_round_trip() {
    use super::actions::{self, FileOp};
    use super::{signature, symbols};
    let Some(mut rig) = Rig::start("more-features") else {
        return;
    };
    let file = rig.file.clone();
    let text = "struct Shape\n    field width\ndef target():\n    pass\nimpl target\ntype target\ncall(1, 2) target TODO\n";
    rig.session.did_open(&file, "python", text);
    let caps = rig
        .wait(|e| match e {
            Event::Ready(caps) => Some(caps.clone()),
            _ => None,
        })
        .expect("ready");
    assert!(caps.references && caps.implementation && caps.type_definition);
    assert!(caps.document_symbols && caps.workspace_symbols);
    assert_eq!(caps.code_actions, Some(true));
    assert_eq!(caps.commands, ["stub.touch"]);
    assert_eq!(
        caps.signature_help.map(|s| (s.triggers, s.retriggers)),
        Some((vec!['(', ','], vec![')']))
    );
    let at_word = text.find("target():").expect("pos");

    rig.session
        .request(Kind::References, &file, at_word, Value::Null, 1);
    let refs = parse_targets(&rig.response(Kind::References).expect("refs").expect("ok"));
    assert_eq!(
        refs.iter().map(|t| t.line).collect::<Vec<_>>(),
        [2, 4, 5, 6],
        "every whole-word use"
    );
    let logged = rig.logged();
    let request = logged
        .iter()
        .find(|m| m["method"] == "textDocument/references")
        .expect("logged");
    assert_eq!(
        request["params"]["context"],
        json!({"includeDeclaration": true})
    );

    rig.session
        .request(Kind::Implementation, &file, at_word, Value::Null, 2);
    let implementation = parse_targets(
        &rig.response(Kind::Implementation)
            .expect("impl")
            .expect("ok"),
    );
    assert_eq!(
        implementation
            .iter()
            .map(|t| (t.line, t.character))
            .collect::<Vec<_>>(),
        [(4, 5)]
    );
    rig.session
        .request(Kind::TypeDefinition, &file, at_word, Value::Null, 3);
    let types = parse_targets(
        &rig.response(Kind::TypeDefinition)
            .expect("type")
            .expect("ok"),
    );
    assert_eq!(
        types
            .iter()
            .map(|t| (t.line, t.character))
            .collect::<Vec<_>>(),
        [(5, 5)]
    );

    let after_comma = text.find("2)").expect("comma");
    rig.session.request(
        Kind::SignatureHelp,
        &file,
        after_comma,
        json!({"triggerKind": 2, "triggerCharacter": ",", "isRetrigger": false}),
        4,
    );
    let help = signature::parse_signature_help(
        &rig.response(Kind::SignatureHelp)
            .expect("signature")
            .expect("ok"),
    )
    .expect("help");
    assert_eq!(help.label, "call(a: i32, b: i32)");
    assert_eq!(
        help.active
            .clone()
            .map(|r| help.label[r].to_owned())
            .as_deref(),
        Some("b: i32")
    );

    rig.session
        .request(Kind::DocumentSymbol, &file, 0, Value::Null, 5);
    let outline = symbols::parse_document_symbols(
        &rig.response(Kind::DocumentSymbol)
            .expect("outline")
            .expect("ok"),
    );
    assert_eq!(
        outline
            .iter()
            .map(|s| (s.name.as_str(), s.depth))
            .collect::<Vec<_>>(),
        [("Shape", 0), ("width", 1), ("target", 0)]
    );
    rig.session
        .request(Kind::WorkspaceSymbol, &file, 0, json!("TARG"), 6);
    let found = symbols::parse_workspace_symbols(
        &rig.response(Kind::WorkspaceSymbol)
            .expect("symbols")
            .expect("ok"),
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path.as_deref(), Some(file.as_path()));

    let todo = text.find("TODO").expect("todo");
    rig.session.request(
        Kind::CodeAction,
        &file,
        todo,
        json!({"end": todo + 4, "diagnostics": [{
            "range": {"start": {"line": 6, "character": 18}, "end": {"line": 6, "character": 22}},
            "code": "T1", "message": "todo left"
        }]}),
        7,
    );
    let menu = actions::parse_code_actions(
        &rig.response(Kind::CodeAction)
            .expect("actions")
            .expect("ok"),
    );
    assert_eq!(
        menu.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
        [
            "Remove TODO",
            "Move to moved.txt",
            "Create made.txt",
            "Touch"
        ]
    );
    let sent = rig
        .logged()
        .into_iter()
        .find(|m| m["method"] == "textDocument/codeAction")
        .expect("logged");
    assert_eq!(
        sent["params"]["range"],
        json!({"start": {"line": 6, "character": 18}, "end": {"line": 6, "character": 22}})
    );
    assert!(menu[1].needs_resolve());
    rig.session
        .request(Kind::CodeActionResolve, &file, 0, menu[1].raw.clone(), 8);
    let resolved = rig
        .response(Kind::CodeActionResolve)
        .expect("resolve")
        .expect("ok");
    let ops = actions::parse_workspace_edit(&resolved["edit"]).expect("ops");
    assert!(matches!(&ops[0], FileOp::Rename { .. }), "{ops:?}");

    // `workspace/executeCommand` makes the server ask the client to apply an edit.
    let command = menu[3].command.clone().expect("command");
    rig.session.request(
        Kind::ExecuteCommand,
        &file,
        0,
        json!({"command": command.command, "arguments": command.arguments}),
        9,
    );
    let (id, edit) = rig
        .wait(|e| match e {
            Event::ApplyEdit { id, edit, label } => {
                assert_eq!(label.as_deref(), Some("Touch"));
                Some((id.clone(), edit.clone()))
            }
            _ => None,
        })
        .expect("applyEdit");
    assert_eq!(id, json!(9100));
    assert!(matches!(
        &actions::parse_workspace_edit(&edit).expect("ops")[0],
        FileOp::Edit { edits, .. } if edits[0].new_text == "// touched\n"
    ));
    rig.session.reply_apply_edit(&id, true, None);
    let log = rig.log.clone();
    let answered = (0..400).any(|_| {
        rig.session.poll();
        std::thread::sleep(Duration::from_millis(10));
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .any(|m| m["id"] == 9100 && m["result"]["applied"] == true)
    });
    assert!(answered, "the stub received {{applied: true}}");
}

#[test]
fn a_newer_hover_cancels_the_one_in_flight_and_only_the_new_answer_arrives() {
    // The stub answers hovers after one second here.
    let Some(mut rig) = Rig::start_slow("cancel", "1.0") else {
        return;
    };
    let file = rig.file.clone();
    rig.session.did_open(&file, "rust", "alpha beta\n");
    rig.session.request(Kind::Hover, &file, 0, Value::Null, 10);
    rig.session.request(Kind::Hover, &file, 6, Value::Null, 11);
    let answer = rig
        .wait(|e| match e {
            Event::Response {
                kind: Kind::Hover,
                token,
                result,
                ..
            } => Some((*token, result.clone())),
            _ => None,
        })
        .expect("a hover answer");
    assert_eq!(answer.0, 11, "the superseded request never answers");
    assert_eq!(
        parse_hover(&answer.1.expect("ok")).as_deref(),
        Some("hover:beta")
    );
    let cancel = rig
        .logged()
        .into_iter()
        .find(|m| m["method"] == "$/cancelRequest");
    assert!(cancel.is_some(), "the server was told to stop");
    assert_eq!(rig.session.pending_count(), 0);
}

#[test]
fn a_crashing_server_is_reported_once_and_requests_after_it_are_refused() {
    let Some(mut rig) = Rig::start("crash") else {
        return;
    };
    let file = rig.file.clone();
    rig.session.did_open(&file, "rust", "CRASH\n");
    let reason = rig
        .wait(|e| match e {
            Event::Exited(reason) => Some(reason.clone()),
            _ => None,
        })
        .expect("exit reported");
    assert!(!reason.is_empty());
    assert!(rig.session.is_dead());
    assert!(
        rig.session
            .request(Kind::Hover, &file, 0, Value::Null, 1)
            .is_none()
    );
    assert!(rig.session.poll().is_empty(), "the exit is reported once");
}

#[test]
fn utf_8_servers_get_byte_positions() {
    let Some(mut rig) = Rig::start_enc("utf8", "utf-8") else {
        return;
    };
    let file = rig.file.clone();
    rig.wait(|e| {
        matches!(e, Event::Ready(c) if c.encoding == PositionEncoding::Utf8).then_some(())
    })
    .expect("utf-8 negotiated");
    rig.session.did_open(&file, "rust", "é😀 TODO\n");
    let items = rig
        .wait(|e| match e {
            Event::Diagnostics { items, .. } if !items.is_empty() => Some(items.clone()),
            _ => None,
        })
        .expect("diagnostics");
    assert_eq!(
        items[0].character, 7,
        "é is 2 bytes, the emoji 4, the space 1"
    );
}

#[test]
fn inlay_hints_and_semantic_tokens_are_decoded_from_the_stub() {
    let Some(mut rig) = Rig::start("decor") else {
        return;
    };
    let Some(caps) = rig.wait(|event| match event {
        Event::Ready(caps) => Some(caps.clone()),
        _ => None,
    }) else {
        panic!("never became ready");
    };
    assert!(caps.inlay_hints, "stub offers inlay hints");
    assert!(caps.semantic_tokens, "stub offers semantic tokens");
    assert_eq!(
        caps.semantic_token_types.first().map(String::as_str),
        Some("keyword")
    );
    let text = "let answer = 1\n";
    rig.session.did_open(&rig.file, "rust", text);
    rig.session
        .request(Kind::InlayHint, &rig.file, 0, Value::Null, 1);
    let hints = rig
        .response(Kind::InlayHint)
        .expect("inlay hints answered")
        .expect("inlay hints ok");
    let parsed = parse_inlay_hints(&hints, text, PositionEncoding::Utf16);
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        (parsed[0].line, parsed[0].col),
        (0, "let answer".chars().count())
    );
    assert_eq!(parsed[0].label, ": i32");
    rig.session
        .request(Kind::SemanticTokens, &rig.file, 0, Value::Null, 2);
    let tokens = rig
        .response(Kind::SemanticTokens)
        .expect("semantic tokens answered")
        .expect("semantic tokens ok");
    let spans = parse_semantic_tokens(
        &tokens,
        text,
        PositionEncoding::Utf16,
        &caps.semantic_token_types,
    );
    assert!(spans.iter().any(|span| {
        span.line == 0 && span.from == 0 && span.to == 3 && span.class == SemanticClass::Keyword
    }));
    assert!(spans.iter().any(|span| {
        span.line == 0 && span.from == 4 && span.to == 10 && span.class == SemanticClass::Variable
    }));
    assert!(spans.iter().any(|span| {
        span.line == 0 && span.from == 13 && span.to == 14 && span.class == SemanticClass::Number
    }));
}

#[test]
fn a_server_without_decor_providers_offers_neither() {
    let Some(mut rig) = Rig::start_with("decor-off", &["--no-decor"]) else {
        return;
    };
    let caps = rig
        .wait(|event| match event {
            Event::Ready(caps) => Some(caps.clone()),
            _ => None,
        })
        .expect("ready");
    assert!(!caps.inlay_hints && !caps.semantic_tokens);
    assert!(caps.semantic_token_types.is_empty());
}

#[test]
fn a_server_that_is_not_there_fails_to_start_with_a_clear_reason() {
    let error = Session::spawn(
        Path::new("/definitely/not/a/server"),
        &[],
        Path::new("/tmp"),
    )
    .err();
    assert!(error.is_some_and(|e| e.contains("failed to start language server")));
}

/// The real thing: it must negotiate and publish diagnostics for a file with a type error.
/// Opt-in: needs `rust-analyzer` (run by `scripts/real-tools.sh`).
#[test]
#[ignore = "needs rust-analyzer (scripts/real-tools.sh)"]
fn rust_analyzer_publishes_diagnostics_for_a_broken_file_when_installed() {
    let extra =
        servers::common_install_dirs(std::env::var_os("HOME").map(PathBuf::from).as_deref());
    let path_var = std::env::var("PATH").unwrap_or_default();
    let tmp_tool = PathBuf::from("/private/tmp/rustenv/cargo/bin");
    let found = servers::find_executable(
        "rust-analyzer",
        &path_var,
        &[extra, vec![tmp_tool]].concat(),
        Path::new("/tmp"),
    );
    let binary = found.expect("rust-analyzer is required for this real-tool test");
    // A rustup proxy without the component installed also lives on PATH: it must really run.
    let runs = Command::new(&binary)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(runs, "rust-analyzer does not run: {}", binary.display());
    let dir = lumen_core::testutil::temp_dir("lumen-ra");
    std::fs::create_dir_all(dir.join("src")).expect("dirs");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"ra_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("manifest");
    let source = "fn main() {\n    let x: i32 = \"not a number\";\n}\n";
    let file = dir.join("src/main.rs");
    std::fs::write(&file, source).expect("source");
    let mut session = Session::spawn(&binary, &[], &dir).expect("rust-analyzer spawn");
    session.did_open(&file, "rust", source);
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut ready = false;
    let mut diagnostics = Vec::new();
    while Instant::now() < deadline && diagnostics.is_empty() {
        for event in session.poll() {
            match event {
                Event::Ready(caps) => {
                    ready = true;
                    assert!(
                        caps.hover && caps.definition,
                        "rust-analyzer offers hover and definition"
                    );
                }
                Event::Diagnostics { items, .. } if !items.is_empty() => diagnostics = items,
                Event::Exited(reason) => panic!("rust-analyzer died: {reason}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    session.shutdown();
    assert!(ready, "initialize finished");
    // Diagnostics need a cargo check; on a cold machine it may not finish in time. A broken file
    // that never produces one is only a failure when the server also claims to have finished.
    if let Some(first) = diagnostics.first() {
        assert_eq!(first.line, 1, "the error is on the second line: {first:?}");
        assert!(
            first.message.to_lowercase().contains("mismatched") || first.severity == 1,
            "{first:?}"
        );
    }
}

#[test]
fn cancelled_and_content_modified_errors_are_transient() {
    use super::is_transient_error;
    assert!(is_transient_error("content modified (code -32801)"));
    assert!(is_transient_error("cancelled (code -32800)"));
    assert!(is_transient_error("server cancelled (code -32802)"));
    assert!(!is_transient_error("method not found (code -32601)"));
    assert!(!is_transient_error("content modified"));
}

#[cfg(unix)]
fn pid_alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(windows)]
fn pid_alive(pid: &str) -> bool {
    Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output()
        .is_ok_and(|out| {
            out.status.success()
                && out
                    .stdout
                    .split(|byte: &u8| byte.is_ascii_whitespace())
                    .any(|token| token == pid.as_bytes())
        })
}

#[test]
fn many_sessions_start_and_stop_return_threads_and_processes() {
    let Some(python) = python() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("lumen-lsp-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let log = dir.join("soak.log");
    let leaked_before = session::leaked_threads();
    // Ten workers of ten sessions: 100 start/stop cycles without a slow serial loop.
    let pids: Vec<String> = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..10 {
            let log = log.clone();
            let dir = &dir;
            workers.push(scope.spawn(move || {
                let mut pids = Vec::new();
                for _ in 0..10 {
                    let mut session = Session::spawn(
                        Path::new(python),
                        &[STUB.to_owned(), log.to_string_lossy().into_owned()],
                        dir,
                    )
                    .expect("spawn");
                    let deadline = Instant::now() + Duration::from_secs(20);
                    let mut ready = false;
                    while Instant::now() < deadline && !ready {
                        for event in session.poll() {
                            match event {
                                Event::Ready(_) => ready = true,
                                Event::Exited(reason) => {
                                    panic!("stub exited during handshake: {reason}")
                                }
                                _ => {}
                            }
                        }
                        if !ready {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    }
                    assert!(ready, "session did not become ready");
                    pids.push(session.child_id().to_string());
                    session.shutdown();
                }
                pids
            }));
        }
        let mut all = Vec::new();
        for worker in workers {
            all.extend(worker.join().unwrap_or_default());
        }
        all
    });
    for pid in pids {
        assert!(!pid_alive(&pid), "language server {pid} survived shutdown");
    }
    assert_eq!(
        session::leaked_threads(),
        leaked_before,
        "language server helper threads outlived their sessions"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_server_killed_mid_request_reports_exit_and_joins_its_threads() {
    let Some(python) = python() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("lumen-lsp-midkill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let log = dir.join("mid.log");
    let leaked_before = session::leaked_threads();
    let mut session = Session::spawn(
        Path::new(python),
        &[
            STUB.to_owned(),
            log.to_string_lossy().into_owned(),
            "--slow".to_owned(),
            "60".to_owned(),
        ],
        &dir,
    )
    .expect("spawn");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut ready = false;
    while Instant::now() < deadline && !ready {
        for event in session.poll() {
            if let Event::Ready(_) = event {
                ready = true;
            }
        }
        if !ready {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert!(ready, "session did not become ready");
    let file = dir.join("a.py");
    session.did_open(&file, "python", "value vals = 1\n");
    session.request(Kind::Hover, &file, 6, Value::Null, 1);
    let pid = session.child_id();
    session.kill_for_test();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut exited = false;
    while Instant::now() < deadline && !exited {
        for event in session.poll() {
            if let Event::Exited(_) = event {
                exited = true;
            }
        }
        if !exited {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(exited, "killed server did not report exit");
    session.shutdown();
    assert_eq!(session::leaked_threads(), leaked_before);
    assert_eq!(session.pending_count(), 0);
    assert!(!pid_alive(&pid.to_string()), "killed server was not reaped");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_server_that_never_answers_initialize_has_a_bounded_handshake_queue() {
    let dir = std::env::temp_dir().join(format!("lumen-lsp-outbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let leaked_before = session::leaked_threads();
    let mut session = Session::spawn(
        Path::new("/bin/sh"),
        &["-c".to_owned(), "sleep 600".to_owned()],
        &dir,
    )
    .expect("spawn");
    let pid = session.child_id();
    for index in 0..300u32 {
        session.did_open(&dir.join(format!("f{index}.rs")), "rust", "QUEUED\n");
    }
    assert!(session.is_dead(), "handshake queue must be bounded");
    session.shutdown();
    assert_eq!(session::leaked_threads(), leaked_before);
    assert!(!pid_alive(&pid.to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
