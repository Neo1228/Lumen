//! The keymap corpus: ~3000 key sequences (about 1000 for the keymap, the rest for `it`/`at` tag
//! objects and visual selections on empty last lines, with seeded random tag soup) whose results were recorded from the real Vim
//! (`crates/lumen-editor/tests/vim/gen.py` runs `vim -es` and writes `corpus.json`). The engine
//! must produce the same text and cursor for every one of them, except the cases listed in
//! `KNOWN_DIFFERENCES`, each with the reason Lumen differs on purpose.

use serde_json::Value;

use super::support::Session;

const CORPUS: &str = include_str!("../../../tests/vim/corpus.json");

/// (case name, why Lumen differs from Vim 9.1).
const KNOWN_DIFFERENCES: &[(&str, &str)] = &[];

fn is_known(name: &str) -> bool {
    KNOWN_DIFFERENCES.iter().any(|(known, _)| *known == name)
}

#[test]
fn the_engine_matches_recorded_vim_behaviour() {
    let cases: Vec<Value> = serde_json::from_str(CORPUS).unwrap_or_default();
    assert!(
        cases.len() > 900,
        "corpus missing or truncated: {}",
        cases.len()
    );
    let mut failures = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap_or_default();
        if is_known(name) {
            continue;
        }
        let text = case["text"].as_str().unwrap_or_default();
        let keys = case["keys"].as_str().unwrap_or_default();
        let line = case["start"][0].as_u64().unwrap_or(1) as usize;
        let col = case["start"][1].as_u64().unwrap_or(1) as usize;
        let mut session = Session::new(text, line, col);
        if let Some(files) = case["files_in"].as_object() {
            for (name, body) in files {
                session
                    .host
                    .files
                    .insert(name.clone(), body.as_str().unwrap_or_default().to_owned());
            }
        }
        if let Some(regs) = case["regs"].as_object() {
            for (name, value) in regs {
                if let (Some(name), Some(value)) = (name.chars().next(), value.as_str()) {
                    session.set_register(name, value);
                }
            }
        }
        session.keys(keys);
        // Like the oracle: an insert or selection left open ends with Escape.
        if session.vim.mode() != super::super::Mode::Normal {
            session.keys("<Esc>");
        }
        let want_text = case["text_out"].as_str().unwrap_or_default();
        let want_cursor = (
            case["cursor_out"][0].as_u64().unwrap_or(0) as usize,
            case["cursor_out"][1].as_u64().unwrap_or(0) as usize,
        );
        let got_text = session.buf.text.clone();
        let got_cursor = session.cursor();
        // Vim always writes a final newline; an empty buffer reads back as one empty line.
        let same_text = got_text == want_text
            || (got_text.is_empty() && want_text == "\n")
            || (!got_text.ends_with('\n') && want_text.strip_suffix('\n') == Some(&got_text));
        let want_files: std::collections::BTreeMap<String, String> = case["files_out"]
            .as_object()
            .map(|files| {
                files
                    .iter()
                    .map(|(name, body)| {
                        (name.clone(), body.as_str().unwrap_or_default().to_owned())
                    })
                    .collect()
            })
            .unwrap_or_default();
        if session.host.files != want_files {
            failures.push(format!(
                "{name} [{keys}]\n   files want {want_files:?}\n   files got  {:?}",
                session.host.files
            ));
            continue;
        }
        if !(same_text && got_cursor == want_cursor) {
            failures.push(format!(
                "{name} [{keys}]\n   text {:?}\n   want {:?}\n   got  {:?}\n   cursor want {want_cursor:?} got {got_cursor:?}",
                text, want_text, got_text
            ));
        }
    }
    if let Ok(path) = lumen_core::proc::login_env::var("LUMEN_VIM_FAIL_DUMP") {
        let _ = std::fs::write(path, failures.join("\n"));
    }
    let shown: Vec<&String> = failures.iter().take(40).collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases differ from Vim:\n{}",
        failures.len(),
        cases.len(),
        shown
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}
