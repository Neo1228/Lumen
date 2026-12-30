use std::path::{Path, PathBuf};

use crate::Language;
use lumen_i18n::Arg;
use lumen_i18n::error_text::localize_in;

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

#[test]
fn causes_are_translated_in_every_sink() {
    let raw = "cannot read manifest: No such file or directory (os error 2)";
    let korean = localize_in(Language::Ko, raw);
    let before = lumen_i18n::current();
    lumen_i18n::set_current(Language::Ko);
    let status = crate::status::StatusMessage::error(raw.to_owned());
    let argument = lumen_i18n::tr_args(
        "state.status.response_failed",
        &[("agent", Arg::Str("A")), ("detail", Arg::Str(raw))],
    );
    lumen_i18n::set_current(before);
    assert_eq!(status.text(), korean);
    assert!(argument.contains(&korean), "{argument}");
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
                || (line.contains("open.error = Some(")
                    && (path.ends_with("port_forward.rs") || path.ends_with("quick_commands.rs")));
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
