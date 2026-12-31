//! Korean coverage ratchet: every scene is rendered with the Korean interface and no visible
//! text, label, placeholder or tooltip may be English-only unless a rule below excludes it or
//! `ko_allow.txt` lists it.
//!
//! The rules exclude what is not interface text: seeded scene content, code, paths, commands,
//! identifiers, product names and deliberate Latin translations. `ko_allow.txt` holds the reviewed
//! remainder, one text per line; it may only shrink. `KO_REPORT=<path>` writes every finding,
//! one file per shard, instead of failing. The renders themselves run on every system.

use super::*;
use lumen_i18n::{Language, catalog, set_current};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Words that stay Latin in Korean text: product, vendor, model, format and key names.
const NAMES: &str = include_str!("ko_names.txt");
const ALLOW: &str = include_str!("ko_allow.txt");

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return out,
            '\\' => match chars.next() {
                Some('n' | 't' | 'r') => out.push(' '),
                Some('u') => {
                    let code: String = chars
                        .by_ref()
                        .take_while(|c| *c != '}')
                        .filter(|c| *c != '{')
                        .collect();
                    out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                Some(other) => out.push(other),
                None => {}
            },
            other => out.push(other),
        }
    }
    out
}

/// One space between words, and the per-run temporary directory as `<tmp>`.
fn normalise(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    let mut rest = joined.as_str();
    while let Some(at) = rest.find("/tmp/hlts-") {
        out.push_str(&rest[..at]);
        out.push_str("<tmp>");
        let tail = &rest[at + "/tmp/hlts-".len()..];
        rest = tail.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
    }
    out.push_str(rest);
    out
}

fn seed_sources(dir: &Path, in_seed_dir: bool, out: &mut String) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path: PathBuf = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let seed = in_seed_dir
            || ["scene", "seed", "sample", "fixture"]
                .iter()
                .any(|part| name.contains(part));
        if path.is_dir() {
            if name != "i18n" && name != "tests" {
                seed_sources(&path, seed, out);
            }
        } else if seed
            && name.ends_with(".rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push_str(&text);
        }
    }
}

/// The text of the seed and scene sources: whatever a scene puts on screen as user data.
static SEEDS: LazyLock<String> = LazyLock::new(|| {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    seed_sources(
        &manifest.join("../../crates/lumen-state/src"),
        false,
        &mut out,
    );
    // Join the continuation lines of long literals so a seeded sentence matches.
    let mut joined = String::new();
    let mut rest = out.as_str();
    while let Some(at) = rest.find("\\\n") {
        joined.push_str(&rest[..at]);
        rest = rest[at + 2..].trim_start();
    }
    joined.push_str(rest);
    joined
});

/// Latin text the Korean catalog itself chooses, such as a product name.
static KOREAN_LATIN: LazyLock<HashSet<String>> = LazyLock::new(|| {
    catalog()
        .iter()
        .filter_map(|message| Language::Ko.translation(message.id))
        .filter(|text| !has_hangul(text))
        .map(normalise)
        .collect()
});

fn has_hangul(text: &str) -> bool {
    text.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c))
}

/// A token that reads as code, a path, a command, an identifier, a number or a name.
fn is_literal_token(token: &str, names: &HashSet<String>) -> bool {
    let bare = token.trim_matches(|c: char| !c.is_alphanumeric());
    if bare.len() < 2 || names.contains(&bare.to_lowercase()) {
        return true;
    }
    if !bare.is_ascii() && !bare.chars().any(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    let marks = [
        "/", "\\", "_", "::", "()", "{", "}", "=", "<", ">", "$", "@", "#", "~", "`", "|",
    ];
    if marks.iter().any(|mark| token.contains(mark)) || token.starts_with('-') {
        return true;
    }
    // `file.rs`, `lumen.app`, `v1.2`; `x-y` and `a:b` identifiers; digits; camelCase.
    bare.contains('.')
        || bare.contains(':')
        || bare.chars().any(|c| c.is_ascii_digit())
        || (bare.contains('-') && bare.chars().all(|c| !c.is_ascii_uppercase()))
        || bare.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

/// Product names made of ordinary words.
const PHRASES: [&str; 4] = [
    "Claude Code",
    "Visual Studio Code",
    "VS Code",
    "Neon Terminal",
];

/// True when `text` is not interface wording, by rule.
fn excluded(text: &str, names: &HashSet<String>) -> bool {
    if has_hangul(text) || KOREAN_LATIN.contains(text) {
        return true;
    }
    // A source comment, or a product name.
    // A machine line (`key=value`) is cut where the temporary path ends, so it is a rule too.
    if text.starts_with("//") || text.starts_with("workspace=") || PHRASES.contains(&text) {
        return true;
    }
    if text
        .split_whitespace()
        .all(|token| is_literal_token(token, names))
    {
        return true;
    }
    // Seeded content, whole or cut short by the layout.
    let head = text.trim_end_matches(['…', '.']).trim();
    head.len() >= 3 && SEEDS.contains(head)
}

fn record(text: &str, at: &str, names: &HashSet<String>, found: &mut BTreeSet<(String, String)>) {
    let text = normalise(text);
    let words = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| word.len() >= 2);
    if words && !excluded(&text, names) && !found.iter().any(|(known, _)| *known == text) {
        found.insert((text, at.to_owned()));
    }
}

const SHARDS: usize = 24;

fn shard(index: usize) {
    // Every system renders every scene: a view that panics on Korean text, such as one that cuts
    // a label inside a letter, fails here. Only the findings wait for the systems that report
    // them, because where lines are cut depends on the platform font stack.
    let look_for_english = pixel_checks_run("KO_REPORT");
    let names: HashSet<String> = NAMES.split_whitespace().map(str::to_lowercase).collect();
    let allow: HashSet<&str> = ALLOW.lines().filter(|line| !line.is_empty()).collect();
    let mut found = BTreeSet::new();
    skip_disk_flush();
    let root = lumen_common::testutil::short_temp_dir();
    for (name, _) in crate::state::scenes().iter().skip(index).step_by(SHARDS) {
        let ws = root.join("ws");
        let data = root.join("data");
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(ws.join("src")).expect("workspace");
        std::fs::write(ws.join("README.md"), "# gate\n").expect("workspace");
        std::fs::write(ws.join("src/main.rs"), "fn main() {}\n").expect("workspace");
        set_current(Language::En);
        let mut state = State::desktop_in(data, Some(ws), true);
        state.set_language(crate::state::Lang::Ko);
        set_current(Language::Ko);
        let runtime = lumen_framework::render_scene(
            &crate::app_spec(),
            state,
            Some(name),
            (1512.0, 948.0),
            2.0,
        )
        .expect("scene renders");
        // A scene that shows another language on purpose.
        if runtime.state().lang() != Language::Ko {
            continue;
        }
        assert!(has_hangul(runtime.tree_text()), "{name} is not in Korean");
        if !look_for_english {
            continue;
        }
        // Rows of a live shell are program output, which differs between machines.
        let mut grid = None;
        for line in runtime.tree_text().lines() {
            let body = line.trim_start();
            let depth = line.len() - body.len();
            if grid.is_some_and(|root| depth > root) {
                continue;
            }
            grid = (body.contains("terminal.grid ") && body.contains("key=")).then_some(depth);
            for marker in ["Text \"", "Input \""] {
                if let Some(rest) = body.strip_prefix(marker) {
                    record(&unescape(rest), name, &names, &mut found);
                }
            }
            if let Some((_, rest)) = body.split_once(" label=\"") {
                record(&unescape(rest), name, &names, &mut found);
            }
        }
        for hit in &runtime.scene().hits {
            let Some(key) = hit.key.as_deref() else {
                continue;
            };
            if let Some(label) = crate::view::widgets::tooltip::label(runtime.state(), key) {
                record(&label, name, &names, &mut found);
            }
            if let Some((head, body)) = crate::view::widgets::tooltip::rich(runtime.state(), key) {
                record(&head, name, &names, &mut found);
                record(&body, name, &names, &mut found);
            }
        }
    }
    if let Ok(path) = lumen_common::proc::login_env::var("KO_REPORT") {
        let report: String = found
            .iter()
            .map(|(text, scene)| format!("{text}\t{scene}\n"))
            .collect();
        std::fs::write(format!("{path}.{index}"), report).expect("report is writable");
        return;
    }
    let new: Vec<String> = found
        .iter()
        .filter(|(text, _)| !allow.contains(text.as_str()))
        .map(|(text, scene)| format!("{text:?} (scene {scene})"))
        .collect();
    assert!(
        new.is_empty(),
        "{} English text(s) on the Korean interface; route them through the catalog:\n{}",
        new.len(),
        new.join("\n")
    );
}

macro_rules! shards {
    ($($name:ident => $index:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                shard($index);
            }
        )*
    };
}

shards!(
    shard_00 => 0, shard_01 => 1, shard_02 => 2, shard_03 => 3, shard_04 => 4, shard_05 => 5,
    shard_06 => 6, shard_07 => 7, shard_08 => 8, shard_09 => 9, shard_10 => 10, shard_11 => 11,
    shard_12 => 12, shard_13 => 13, shard_14 => 14, shard_15 => 15, shard_16 => 16,
    shard_17 => 17, shard_18 => 18, shard_19 => 19, shard_20 => 20, shard_21 => 21,
    shard_22 => 22, shard_23 => 23,
);

#[test]
fn the_rules_exclude_code_and_names_but_not_wording() {
    let names: HashSet<String> = NAMES.split_whitespace().map(str::to_lowercase).collect();
    for text in [
        "src/main.rs",
        "cargo --offline",
        "Claude Code",
        "feat/ds-ia-l10n",
    ] {
        assert!(excluded(text, &names), "{text}");
    }
    for word in ["Delete", "results", "found"] {
        assert!(!is_literal_token(word, &names), "{word}");
    }
}
