//! Ratchet: every saved preference and every switchable feature flag changes something. A field
//! that only its setter and its settings row mention is a control with no effect.

use std::fs;
use std::path::{Path, PathBuf};

use crate::FeatureFlag;

/// The preference structs, as (file under `crates/lumen-state/src`, struct name).
const PREF_STRUCTS: [(&str, &str); 3] = [
    ("settings/workflow.rs", "WorkflowPrefs"),
    ("settings/prefs.rs", "Prefs"),
    ("pane_prefs.rs", "PanePrefs"),
];

/// Preferences whose effect is inside the settings views themselves, so no other reader exists.
const VIEW_STATE: [&str; 4] = [
    // Privacy pane: whether its own detail lines are shown.
    "show_privacy_details",
    // Remote pane: whether its own dialog is open.
    "remote_dialog_open",
    // Plugins list: its own filter and sort order.
    "plugin_filter",
    "plugin_sort",
];

/// Functions that only store a value; reading the old value there is not an effect.
const WRITERS: [&str; 5] = ["set_", "step_", "reset_", "settings_set_", "settings_save_"];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(name.as_str(), "tests" | "i18n" | "scenes") {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") && !name.starts_with("tests") && !name.starts_with("scene")
        {
            out.push(path);
        }
    }
}

/// Code lines that can act on a preference: no settings views, tests, comments or setters.
fn effect_lines() -> Vec<String> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for root in ["apps", "crates"] {
        sources(&repo.join(root), &mut files);
    }
    let mut lines = Vec::new();
    for file in files {
        let shown = file.to_string_lossy().replace('\\', "/");
        if shown.contains("/view/settings/") || shown.contains("/target/") {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap_or_default();
        let code = text
            .split("#[cfg(test)]\nmod tests {")
            .next()
            .unwrap_or_default();
        let mut writer = false;
        for line in code.lines() {
            let line = line.trim();
            if let Some(at) = line.find("fn ") {
                let name = &line[at + 3..];
                writer = WRITERS.iter().any(|prefix| name.starts_with(prefix));
            }
            if !writer && !line.starts_with("//") {
                lines.push(line.to_owned());
            }
        }
    }
    lines
}

fn fields(file: &str, name: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
    let text = fs::read_to_string(path).unwrap_or_default();
    let body = text
        .split_once(&format!("pub struct {name} {{\n"))
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map_or("", |(body, _)| body);
    body.lines()
        .filter_map(|line| line.trim().strip_prefix("pub "))
        .filter_map(|line| line.split_once(':'))
        .map(|(field, _)| field.to_owned())
        .collect()
}

/// Whether `line` reads `.field` (an assignment to it is not a read).
fn reads(line: &str, field: &str) -> bool {
    let needle = format!(".{field}");
    line.match_indices(&needle).any(|(at, _)| {
        let rest = &line[at + needle.len()..];
        let same_word = rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        let rest = rest.trim_start();
        let assigned = rest.starts_with('=') && !rest.starts_with("==");
        !same_word && !assigned
    })
}

#[test]
fn every_preference_has_a_reader_outside_the_settings_views() {
    let lines = effect_lines();
    let mut dead = Vec::new();
    for (file, name) in PREF_STRUCTS {
        let fields = fields(file, name);
        assert!(!fields.is_empty(), "{name} was not found in {file}");
        for field in fields {
            if !VIEW_STATE.contains(&field.as_str())
                && !lines.iter().any(|line| reads(line, &field))
            {
                dead.push(format!("{name}.{field}"));
            }
        }
    }
    assert!(dead.is_empty(), "preferences nothing reads: {dead:#?}");
}

#[test]
fn every_feature_flag_is_backed_by_a_reader() {
    // These four are views of a preference, which the test above covers.
    let mirrored = [
        FeatureFlag::NativeMenu,
        FeatureFlag::Translucency,
        FeatureFlag::Pet,
        FeatureFlag::Hibernate,
    ];
    let lines = effect_lines();
    for flag in FeatureFlag::ALL {
        if mirrored.contains(&flag) {
            continue;
        }
        let call = format!("feature_enabled(FeatureFlag::{flag:?})");
        let crate_call = format!("feature_enabled(crate::FeatureFlag::{flag:?})");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&call) || line.contains(&crate_call)),
            "nothing checks the {flag:?} flag"
        );
    }
}
