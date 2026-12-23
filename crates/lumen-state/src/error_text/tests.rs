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
fn causes_are_translated_in_every_sink() {
    let raw = "cannot read manifest: No such file or directory (os error 2)";
    let korean = localize_in(Language::Ko, raw);
    assert!(!korean.contains("cannot read"), "{korean}");
    assert!(!korean.contains("No such file"), "{korean}");
    assert!(korean.contains('2'), "{korean}");
    assert_eq!(localize_in(Language::En, raw), raw);
    assert_eq!(localize_in(Language::Ko, "my-branch"), "my-branch");

    let before = crate::i18n::current();
    crate::i18n::set_current(Language::Ko);
    let status = crate::status::StatusMessage::error(raw.to_owned());
    let argument = crate::i18n::tr_args(
        "state.status.response_failed",
        &[("agent", Arg::Str("A")), ("detail", Arg::Str(raw))],
    );
    crate::i18n::set_current(before);
    assert_eq!(status.text(), korean);
    assert!(argument.contains(&korean), "{argument}");
}

#[test]
fn provider_companion_and_orchestration_causes_are_translated() {
    for raw in [
        "API error: HTTP 400: claude reported an error",
        "bind 127.0.0.1:8787: Address already in use (os error 48)",
        "cannot start agent 'codex': No such file or directory (os error 2)",
        "dependency failed",
    ] {
        let korean = localize_in(Language::Ko, raw);
        assert_ne!(korean, raw);
        assert!(!korean.contains("error:"), "{korean}");
    }
}

/// A field or load state that shows an error must take it through [`localize`].
#[test]
fn no_sink_field_takes_a_raw_error() {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut raw = Vec::new();
    for path in files {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let code = source
            .split("#[cfg(test)]\nmod ")
            .next()
            .unwrap_or_default();
        for (number, line) in code.lines().enumerate() {
            // Typed errors keep their variant; the view or an accessor renders them.
            let typed = line.contains("quick_symbol_error")
                || path.ends_with("ssh_dialog.rs")
                || path.ends_with("ports_dialogs.rs")
                || path.ends_with("quick_editor.rs");
            let direct = ["err", "error", "reason"].iter().any(|name| {
                [
                    format!("error = Some({name})"),
                    format!("error = Some({name}.clone())"),
                    format!("error = Some({name}.to_string())"),
                    format!("notice = Some({name}.clone())"),
                ]
                .iter()
                .any(|pattern| line.contains(pattern.as_str()))
            });
            if direct && !typed && !path.ends_with("tick/turn.rs") {
                raw.push(format!("{}:{}", path.display(), number + 1));
            }
        }
    }
    assert!(raw.is_empty(), "wrap with error_text::localize: {raw:?}");
}
