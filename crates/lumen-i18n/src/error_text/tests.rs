use std::path::{Path, PathBuf};

use super::*;

const LOWER: &[&str] = &[
    "common",
    "lumen-agent-history",
    "lumen-agents",
    "lumen-bots",
    "lumen-companion",
    "lumen-computer",
    "lumen-editor",
    "lumen-integrations",
    "lumen-orchestration",
    "lumen-platform",
    "lumen-share",
    "lumen-terminal",
    "lumen-workspace",
    "provider",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Source text with string continuations joined and quote escapes removed.
fn unescaped(source: &str) -> String {
    let mut lines = source.split("\\\n");
    let mut joined = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        joined.push_str(line.trim_start());
    }
    joined.replace("\\\"", "\"").replace("\\'", "'")
}

#[test]
fn every_template_is_still_raised_by_a_lower_crate() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for name in LOWER {
        rust_files(&crates.join(name).join("src"), &mut files);
    }
    let sources: Vec<String> = files
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .map(|source| unescaped(&source))
        .collect();
    // `err.os.*` and `err.net.*` come from the standard library and the HTTP client.
    let stale: Vec<&str> = templates()
        .iter()
        .filter(|t| !t.id.starts_with("err.os.") && !t.id.starts_with("err.net."))
        .filter(|t| {
            !sources
                .iter()
                .any(|source| t.literals.iter().all(|literal| source.contains(literal)))
        })
        .map(|t| t.id)
        .collect();
    assert!(stale.is_empty(), "no lower crate raises: {stale:?}");
}

#[test]
fn causes_are_translated() {
    let raw = "cannot read manifest: No such file or directory (os error 2)";
    let korean = localize_in(Language::Ko, raw);
    assert!(!korean.contains("cannot read"), "{korean}");
    assert!(!korean.contains("No such file"), "{korean}");
    assert!(korean.contains('2'), "{korean}");
    assert_eq!(localize_in(Language::En, raw), raw);
    assert_eq!(localize_in(Language::Ko, "my-branch"), "my-branch");
}

#[test]
fn provider_companion_and_orchestration_causes_are_translated() {
    for raw in [
        "API error: HTTP 400: claude reported an error",
        "bind 127.0.0.1:8787: Address already in use (os error 48)",
        "cannot start agent 'codex': No such file or directory (os error 2)",
        "cannot start check command 'pytest': No such file or directory (os error 2)",
        "dependency failed",
    ] {
        let korean = localize_in(Language::Ko, raw);
        assert_ne!(korean, raw);
        assert!(!korean.contains("error:"), "{korean}");
    }
}

#[test]
fn a_refusal_of_the_git_guard_is_a_sentence_with_the_path() {
    let raw = "failed to run git: error: invalid key: lumen-cannot-check:not-a-file:/w/a.b/.git/config\nfatal: unable to parse command-line config";
    for language in [Language::En, Language::Ko] {
        let text = localize_in(language, raw);
        assert!(text.contains("/w/a.b/.git/config"), "{text}");
        assert!(
            !text.contains("lumen-cannot-check") && !text.contains("fatal"),
            "{text}"
        );
    }
    for why in ["unreadable", "too-many", "slow"] {
        let text = localize_in(Language::En, &format!("lumen-cannot-check:{why}:C:\\w"));
        assert!(
            text.starts_with("Not run: ") && text.contains("C:\\w"),
            "{text}"
        );
    }
}
