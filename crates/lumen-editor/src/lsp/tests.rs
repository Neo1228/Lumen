//! The session against a stub language server (`tests/lsp/stub_server.py`) and, when installed,
//! the real rust-analyzer.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::results::{parse_completion, parse_hover, parse_targets};
use super::*;

const STUB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/lsp/stub_server.py");

fn python() -> Option<&'static str> {
    let available = lumen_core::proc::command("python3")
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
    dir: lumen_common::testutil::TestDir,
    file: PathBuf,
    log: PathBuf,
}

impl Rig {
    fn start(tag: &str) -> Option<Self> {
        Self::start_with(tag, &[])
    }

    fn start_with(tag: &str, options: &[&str]) -> Option<Self> {
        let python = python()?;
        let dir = lumen_common::testutil::temp_dir(tag);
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

/// The server is told apart by its file name, so the stub runs behind a script of that name.
#[cfg(unix)]
#[test]
fn json_and_yaml_servers_download_no_schemas_unless_allowed() {
    use std::os::unix::fs::PermissionsExt;
    let Some(python) = python() else {
        return;
    };
    let dir = lumen_common::testutil::temp_dir("schemas");
    let initialize = |name: &str, remote: bool| {
        let server = dir.join(name);
        std::fs::write(&server, format!("#!/bin/sh\nexec {python} \"$@\"\n")).expect("script");
        std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let log = dir.join(format!("{name}-{remote}.log"));
        let args = vec![STUB.to_owned(), log.to_string_lossy().into_owned()];
        let mut session = Session::spawn_with(
            &server,
            &args,
            &dir,
            remote,
            &lumen_common::sandbox::Tools::unconfined(&dir),
        )
        .expect("spawn");
        let deadline = Instant::now() + Duration::from_secs(20);
        // The stub asks for configuration after the handshake; wait for our answer to it.
        let answered = loop {
            session.poll();
            let logged = std::fs::read_to_string(&log).unwrap_or_default();
            let messages: Vec<Value> = logged
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect();
            if messages.iter().any(|m| m["id"] == 9001) || Instant::now() > deadline {
                break messages;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        session.shutdown();
        answered
            .into_iter()
            .find(|m| m["method"] == "initialize")
            .expect("initialize logged")["params"]["initializationOptions"]
            .clone()
    };
    assert_eq!(
        initialize("vscode-json-language-server", false),
        json!({"handledSchemaProtocols": ["file"]})
    );
    assert_eq!(initialize("vscode-json-language-server", true), Value::Null);
    assert_eq!(initialize("yaml-language-server", false), Value::Null);
    let _ = std::fs::remove_dir_all(&*dir);
}

#[test]
fn a_change_while_the_server_starts_keeps_the_queued_save() {
    let Some(mut rig) = Rig::start("save-while-starting") else {
        return;
    };
    let file = rig.file.clone();
    rig.session.did_open(&file, "rust", "one\n");
    rig.session.did_save(&file);
    rig.session.did_change(&file, "two\n");
    rig.wait(|e| matches!(e, Event::Diagnostics { .. }).then_some(()))
        .expect("diagnostics");
    let deadline = Instant::now() + Duration::from_secs(20);
    let sent = loop {
        let sent: Vec<String> = rig
            .logged()
            .iter()
            .filter_map(|m| m["method"].as_str())
            .filter(|m| m.starts_with("textDocument/"))
            .map(str::to_owned)
            .collect();
        if sent.len() >= 2 || Instant::now() > deadline {
            break sent;
        }
        rig.session.poll();
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(sent, ["textDocument/didOpen", "textDocument/didSave"]);
}

#[test]
fn a_server_splitting_lines_as_specified_follows_changes_across_terminators() {
    let Some(mut rig) = Rig::start("terminators") else {
        return;
    };
    let file = rig.file.clone();
    rig.wait(|e| matches!(e, Event::Ready(_)).then_some(()))
        .expect("ready");
    let at = |rig: &mut Rig| {
        rig.wait(|e| match e {
            Event::Diagnostics { items, .. } => items.first().map(|d| (d.line, d.character)),
            _ => None,
        })
        .expect("diagnostic")
    };
    rig.session.did_open(&file, "rust", "a\rb\r\nTODO");
    assert_eq!(at(&mut rig), (2, 0));
    rig.session.did_change(&file, "a\rb\nTODO");
    assert_eq!(at(&mut rig), (2, 0));
    rig.session.did_change(&file, "a\r\nTODO");
    assert_eq!(at(&mut rig), (1, 0));
}

#[test]
fn the_yaml_server_is_configured_offline() {
    let items = json!({"items": [{"section": "yaml"}, {"section": "http"}, {"section": "editor"}]});
    let answer = |offline| {
        session::server_request_result(
            "workspace/configuration",
            Some(&items),
            Path::new("/w"),
            offline,
        )
    };
    assert_eq!(
        answer(true),
        Some(json!([
            {"schemaStore": {"enable": false}},
            {"proxy": "http://127.0.0.1:9", "proxyStrictSSL": true},
            null
        ]))
    );
    assert_eq!(answer(false), Some(json!([null, null, null])));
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
fn a_server_that_is_not_there_fails_to_start_with_a_clear_reason() {
    let error = Session::spawn(
        Path::new("/definitely/not/a/server"),
        &[],
        Path::new("/tmp"),
    )
    .err();
    assert!(error.is_some_and(|e| e.contains("failed to start language server")));
}

#[cfg(windows)]
#[allow(dead_code, reason = "only the unix process tests ask today")]
fn pid_alive(pid: &str) -> bool {
    lumen_core::proc::command("tasklist")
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
