//! The LSP client against the real rust-analyzer, on this very repository.
//!
//! Opt-in: it is `#[ignore]`d and needs the binary named by `LUMEN_RA_BIN` (else `rust-analyzer`
//! on `PATH`). `LUMEN_RA_ROOT` picks the workspace (default: the repository root). The first test
//! runs `initialize`, `didOpen`, hover, definition, completion and diagnostics; the second runs
//! references, the outline, workspace symbols, signature help, code actions and a rename planned
//! against the real files (nothing is written). Both print the time each took:
//!
//! ```text
//! LUMEN_RA_BIN=/path/to/rust-analyzer \
//!   cargo test -p lumen-editor --test real_rust_analyzer -- --ignored --nocapture
//! ```

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_editor::lsp::actions::{FileOp, parse_code_actions, parse_workspace_edit};
use lumen_editor::lsp::apply::plan;
use lumen_editor::lsp::inlay::parse_inlay_hints;
use lumen_editor::lsp::results::{parse_completion, parse_hover, parse_targets};
use lumen_editor::lsp::semantic::{SemanticClass, parse_semantic_tokens};
use lumen_editor::lsp::signature::parse_signature_help;
use lumen_editor::lsp::symbols::{parse_document_symbols, parse_workspace_symbols};
use lumen_editor::lsp::{Event, Kind, Session};
use serde_json::Value;
use serde_json::json;

/// A cold workspace load (cargo metadata, proc-macro build, indexing) can take a while.
const LOAD_LIMIT: Duration = Duration::from_secs(300);

fn binary() -> Option<PathBuf> {
    let candidate = std::env::var_os("LUMEN_RA_BIN")
        .map_or_else(|| PathBuf::from("rust-analyzer"), PathBuf::from);
    let runs = std::process::Command::new(&candidate)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    runs.then_some(candidate)
}

fn root() -> PathBuf {
    std::env::var_os("LUMEN_RA_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        PathBuf::from,
    )
}

/// Byte offset just after the first `needle` in `text`.
fn after(text: &str, needle: &str) -> usize {
    text.find(needle).map(|at| at + needle.len()).unwrap_or(0)
}

struct Rig {
    session: Session,
    diagnostics: Vec<(String, usize)>,
    responses: Vec<(Kind, u64, Result<Value, String>)>,
}

impl Rig {
    fn pump(&mut self) -> Result<(), String> {
        for event in self.session.poll() {
            match event {
                Event::Diagnostics { path, items } => self.diagnostics.push((path, items.len())),
                Event::Response {
                    kind,
                    token,
                    result,
                    ..
                } => self.responses.push((kind, token, result)),
                Event::Exited(reason) => return Err(format!("rust-analyzer died: {reason}")),
                Event::Ready(_) | Event::ApplyEdit { .. } => {}
            }
        }
        Ok(())
    }

    /// Ask until the server answers with something `good` accepts: while it loads the workspace it
    /// answers `null` or "content modified". Returns the value and the time it took.
    fn ask(
        &mut self,
        kind: Kind,
        file: &Path,
        offset: usize,
        extra: Value,
        good: impl Fn(&Value) -> bool,
    ) -> Result<(Value, Duration, usize), String> {
        let started = Instant::now();
        let mut attempts = 0;
        let mut token = 0;
        while started.elapsed() < LOAD_LIMIT {
            token += 1;
            attempts += 1;
            self.session
                .request(kind, file, offset, extra.clone(), token);
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_secs(60) {
                self.pump()?;
                if let Some(at) = self
                    .responses
                    .iter()
                    .position(|r| r.0 == kind && r.1 == token)
                {
                    let (_, _, result) = self.responses.remove(at);
                    match result {
                        Ok(value) if good(&value) => {
                            return Ok((value, started.elapsed(), attempts));
                        }
                        Ok(value) => println!(
                            "  {kind:?} try {attempts} at {:?}: not usable yet: {:.100}",
                            started.elapsed(),
                            value.to_string()
                        ),
                        Err(error) => println!(
                            "  {kind:?} try {attempts} at {:?}: error: {error}",
                            started.elapsed()
                        ),
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(format!(
            "{kind:?} never produced a usable answer in {LOAD_LIMIT:?}"
        ))
    }
}

#[test]
#[ignore = "needs rust-analyzer: set LUMEN_RA_BIN (see the module docs)"]
fn real_rust_analyzer_serves_this_repository() {
    let Some(binary) = binary() else {
        panic!("no runnable rust-analyzer: set LUMEN_RA_BIN");
    };
    let root = root().canonicalize().expect("workspace root");
    let file = root.join("crates/lumen-editor/src/lsp/session.rs");
    let text = std::fs::read_to_string(&file).expect("source file");

    let started = Instant::now();
    let session = Session::spawn(&binary, &[], &root).expect("spawn");
    let mut rig = Rig {
        session,
        diagnostics: Vec::new(),
        responses: Vec::new(),
    };
    let mut ready = None;
    while ready.is_none() && started.elapsed() < Duration::from_secs(60) {
        for event in rig.session.poll() {
            match event {
                Event::Ready(caps) => ready = Some((caps, started.elapsed())),
                Event::Exited(reason) => panic!("rust-analyzer died: {reason}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (caps, init_time) = ready.expect("initialize finished in 60 s");
    println!(
        "initialize: {init_time:?} server={:?} encoding={:?} sync={:?}",
        caps.name, caps.encoding, caps.sync
    );
    assert!(caps.hover && caps.definition, "{caps:?}");
    assert!(caps.completion.is_some(), "completion offered");

    rig.session.did_open(&file, "rust", &text);
    let open_at = Instant::now();

    // Hover on a method call, definition of a function in another module, completion after a dot.
    let hover_at = after(&text, "self.caps.encoding") - 3;
    let (hover, hover_time, hover_tries) = rig
        .ask(Kind::Hover, &file, hover_at, Value::Null, |v| {
            parse_hover(v).is_some()
        })
        .expect("hover answered");
    let hover_text = parse_hover(&hover).unwrap_or_default();
    println!(
        "hover: {:?} after {hover_tries} tries, since didOpen {:?}: {}",
        hover_time,
        open_at.elapsed(),
        hover_text.lines().next().unwrap_or("")
    );
    assert!(hover_text.contains("encoding") || hover_text.contains("PositionEncoding"));

    let def_at = after(&text, "incremental_change(") - 4;
    let (definition, def_time, def_tries) = rig
        .ask(Kind::Definition, &file, def_at, Value::Null, |v| {
            !parse_targets(v).is_empty()
        })
        .expect("definition answered");
    let targets = parse_targets(&definition);
    println!("definition: {def_time:?} after {def_tries} tries -> {targets:?}");
    assert!(
        targets.iter().any(|t| t.path.ends_with("lsp/change.rs")),
        "{targets:?}"
    );

    let completion_at = after(&text, "self.caps.");
    let (completion, completion_time, completion_tries) = rig
        .ask(Kind::Completion, &file, completion_at, Value::Null, |v| {
            !parse_completion(v).0.is_empty()
        })
        .expect("completion answered");
    let (items, incomplete) = parse_completion(&completion);
    println!(
        "completion: {completion_time:?} after {completion_tries} tries, {} items, incomplete={incomplete}",
        items.len()
    );
    assert!(items.iter().any(|item| item.label == "encoding"));

    // Diagnostics: break the in-memory text; the file on disk is not touched.
    let broken = text.replacen(
        "pub fn command(",
        "pub fn command( { let x: i32 = \"a\";",
        1,
    );
    let change_at = Instant::now();
    rig.session.did_change(&file, &broken);
    let mut found = None;
    while found.is_none() && change_at.elapsed() < Duration::from_secs(120) {
        rig.pump().expect("server alive");
        found = rig.diagnostics.iter().rev().find(|d| d.1 > 0).cloned();
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "diagnostics: {:?} after didChange: {found:?}",
        change_at.elapsed()
    );
    assert!(found.is_some(), "a syntax error produces diagnostics");

    let stopped = Instant::now();
    rig.session.shutdown();
    println!("shutdown: {:?}", stopped.elapsed());
}

fn start(binary: &Path, root: &Path) -> Result<Rig, String> {
    let started = Instant::now();
    let session = Session::spawn(binary, &[], root)?;
    let mut rig = Rig {
        session,
        diagnostics: Vec::new(),
        responses: Vec::new(),
    };
    while started.elapsed() < Duration::from_secs(60) {
        for event in rig.session.poll() {
            match event {
                Event::Ready(_) => return Ok(rig),
                Event::Exited(reason) => return Err(format!("rust-analyzer died: {reason}")),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Err("initialize did not finish in 60 s".into())
}

#[test]
#[ignore = "needs rust-analyzer: set LUMEN_RA_BIN (see the module docs)"]
fn real_rust_analyzer_finds_references_symbols_signatures_actions_and_plans_a_rename() {
    let Some(binary) = binary() else {
        panic!("no runnable rust-analyzer: set LUMEN_RA_BIN");
    };
    let root = root().canonicalize().expect("workspace root");
    let results = root.join("crates/lumen-editor/src/lsp/results.rs");
    let results_text = std::fs::read_to_string(&results).expect("results.rs");
    let session_file = root.join("crates/lumen-editor/src/lsp/session.rs");
    let session_text = std::fs::read_to_string(&session_file).expect("session.rs");
    let mut rig = start(&binary, &root).expect("rust-analyzer started");
    rig.session.did_open(&results, "rust", &results_text);
    rig.session.did_open(&session_file, "rust", &session_text);

    // References of a function used in other files.
    let name_at = results_text
        .find("pub fn parse_hover")
        .map(|at| at + "pub fn ".len())
        .expect("parse_hover");
    let (refs, took, _) = rig
        .ask(Kind::References, &results, name_at, Value::Null, |v| {
            parse_targets(v).len() >= 2
        })
        .expect("references answered");
    let targets = parse_targets(&refs);
    println!("references: {took:?} -> {} places", targets.len());
    assert!(
        targets.iter().any(|t| t.path == results),
        "the definition itself"
    );
    assert!(
        targets.iter().any(|t| t.path != results),
        "a use in another file: {targets:?}"
    );

    // Outline and workspace symbol search.
    let (outline, took, _) = rig
        .ask(Kind::DocumentSymbol, &results, 0, Value::Null, |v| {
            !parse_document_symbols(v).is_empty()
        })
        .expect("outline answered");
    let names: Vec<String> = parse_document_symbols(&outline)
        .into_iter()
        .map(|s| s.name)
        .collect();
    println!("outline: {took:?} -> {} symbols", names.len());
    assert!(names.iter().any(|n| n == "parse_hover"), "{names:?}");
    let (found, took, _) = rig
        .ask(
            Kind::WorkspaceSymbol,
            &results,
            0,
            json!("parse_hover"),
            |v| !parse_workspace_symbols(v).is_empty(),
        )
        .expect("workspace symbols answered");
    println!(
        "workspace symbols: {took:?} -> {}",
        parse_workspace_symbols(&found).len()
    );
    assert!(
        parse_workspace_symbols(&found)
            .iter()
            .any(|s| s.name == "parse_hover" && s.path.as_deref() == Some(results.as_path()))
    );

    // Signature help inside a call.
    let call_at = session_text
        .find("incremental_change(&doc.text")
        .map(|at| at + "incremental_change(".len())
        .expect("call");
    let (help, took, _) = rig
        .ask(
            Kind::SignatureHelp,
            &session_file,
            call_at,
            json!({"triggerKind": 2, "triggerCharacter": "(", "isRetrigger": false}),
            |v| parse_signature_help(v).is_some(),
        )
        .expect("signature answered");
    let help = parse_signature_help(&help).expect("help");
    println!(
        "signature: {took:?} -> {} active={:?}",
        help.label, help.active
    );
    assert!(help.label.contains("incremental_change"));
    assert!(help.active.is_some(), "the first parameter is marked");

    // Code actions over a selected expression (extract into variable and friends).
    let from = session_text.find("self.caps.encoding").expect("expr");
    let (actions, took, _) = rig
        .ask(
            Kind::CodeAction,
            &session_file,
            from,
            json!({"end": from + "self.caps.encoding".len(), "diagnostics": []}),
            |v| !parse_code_actions(v).is_empty(),
        )
        .expect("code actions answered");
    let titles: Vec<String> = parse_code_actions(&actions)
        .into_iter()
        .map(|a| a.title)
        .collect();
    println!("code actions: {took:?} -> {titles:?}");

    // A rename, validated first and planned (not written) against the real files.
    let const_at = session_text.find("const MAX_PENDING").expect("const") + "const ".len();
    let (prepared, took, _) = rig
        .ask(
            Kind::PrepareRename,
            &session_file,
            const_at,
            Value::Null,
            |v| !v.is_null(),
        )
        .expect("prepareRename answered");
    println!("prepareRename: {took:?} -> {prepared}");
    let (edit, took, _) = rig
        .ask(
            Kind::Rename,
            &session_file,
            const_at,
            json!("MAX_IN_FLIGHT"),
            |v| !v.is_null(),
        )
        .expect("rename answered");
    let ops = parse_workspace_edit(&edit).expect("ops");
    let edits: usize = ops
        .iter()
        .map(|op| match op {
            FileOp::Edit { edits, .. } => edits.len(),
            _ => 0,
        })
        .sum();
    let planned =
        plan(&ops, &root, rig.session.encoding(), None).expect("plan against the real files");
    println!(
        "rename: {took:?} -> {edits} edits in {} files; plan {} steps",
        planned.files,
        planned.steps.len()
    );
    assert!(edits >= 2, "the constant and its uses");
    assert_eq!(planned.edits, edits);
    rig.session.shutdown();
}

/// Inlay hints and semantic tokens from the real rust-analyzer on a repository file.
#[test]
#[ignore = "needs rust-analyzer: set LUMEN_RA_BIN (see the module docs)"]
fn real_rust_analyzer_serves_inlay_hints_and_semantic_tokens() {
    let Some(binary) = binary() else {
        panic!("no runnable rust-analyzer: set LUMEN_RA_BIN");
    };
    let root = root().canonicalize().expect("workspace root");
    let file = root.join("crates/lumen-editor/src/lsp/results.rs");
    let text = std::fs::read_to_string(&file).expect("results.rs");
    let mut rig = start(&binary, &root).expect("rust-analyzer started");
    let caps = rig.session.caps().clone();
    assert!(caps.inlay_hints, "rust-analyzer offers inlay hints");
    assert!(caps.semantic_tokens, "rust-analyzer offers semantic tokens");
    assert!(!caps.semantic_token_types.is_empty());
    let encoding = rig.session.encoding();
    let token_types = caps.semantic_token_types.clone();
    rig.session.did_open(&file, "rust", &text);
    let (hints, took, _) = rig
        .ask(Kind::InlayHint, &file, 0, Value::Null, |v| {
            !parse_inlay_hints(v, &text, encoding).is_empty()
        })
        .expect("inlay hints answered");
    let spans = parse_inlay_hints(&hints, &text, encoding);
    println!("inlay hints: {took:?} -> {}", spans.len());
    assert!(
        spans
            .iter()
            .any(|hint| hint.label.contains(':') || hint.label.contains("->")),
        "{:?}",
        &spans[..spans.len().min(5)]
    );
    let (tokens, took, _) = rig
        .ask(Kind::SemanticTokens, &file, 0, Value::Null, |v| {
            !parse_semantic_tokens(v, &text, encoding, &token_types).is_empty()
        })
        .expect("semantic tokens answered");
    let decoded = parse_semantic_tokens(&tokens, &text, encoding, &token_types);
    println!("semantic tokens: {took:?} -> {}", decoded.len());
    assert!(
        decoded
            .iter()
            .any(|span| span.class == SemanticClass::Keyword),
        "keywords are classified"
    );
    rig.session.shutdown();
}
