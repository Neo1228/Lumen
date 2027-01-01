//! No screen shows a message placeholder. A message with an argument that is looked up without it
//! prints the template itself, such as `Tokens: {value}`.

use super::*;
use lumen_i18n::{Language, catalog, set_current};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// Every argument name a catalogue message takes, as it would show up unfilled.
static UNFILLED: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let mut found = BTreeSet::new();
    for message in catalog() {
        for (at, _) in message.source.match_indices('{') {
            let rest = &message.source[at + 1..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let tail = &rest[end..];
            if end > 0 && (tail.starts_with('}') || tail.starts_with(',')) {
                found.insert(format!("{{{}", &rest[..=end]));
            }
        }
    }
    found
});

/// Variables the person types into a template of their own: the screens whose names end like this
/// explain or show them.
const TYPED: [(&str, &[&str]); 4] = [
    ("settings-repository", &["{date}", "{name}", "{user}"]),
    ("settings-saved-approvals", &["{date}", "{name}", "{user}"]),
    ("settings-git", &["{diff}"]),
    ("settings-git-ai", &["{diff}"]),
];

fn unfilled(scene: &str, text: &str) -> Option<&'static str> {
    let typed = TYPED
        .iter()
        .find(|(name, _)| scene.ends_with(name))
        .map_or(&[][..], |(_, marks)| marks);
    UNFILLED
        .iter()
        .find(|mark| text.contains(mark.as_str()) && !typed.contains(&mark.as_str()))
        .map(String::as_str)
}

const SHARDS: usize = 24;

fn shard(index: usize) {
    let mut found = Vec::new();
    crate::view::tests::skip_disk_flush();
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
        let state = State::desktop_in(data, Some(ws), true);
        let runtime = lumen_framework::render_scene(
            &crate::app_spec(),
            state,
            Some(name),
            (1512.0, 948.0),
            1.0,
        )
        .expect("scene renders");
        for line in runtime.tree_text().lines() {
            if let Some(mark) = unfilled(name, line) {
                found.push(format!("{name}: {mark} in {}", line.trim()));
            }
        }
        for hit in &runtime.scene().hits {
            let Some(key) = hit.key.as_deref() else {
                continue;
            };
            let tip = crate::view::widgets::tooltip::label(runtime.state(), key);
            let rich = crate::view::widgets::tooltip::rich(runtime.state(), key)
                .map(|(head, body)| format!("{head} {body}"));
            for text in tip.into_iter().chain(rich) {
                if let Some(mark) = unfilled(name, &text) {
                    found.push(format!("{name}: {mark} in the tooltip of {key}: {text}"));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} screen text(s) show a message placeholder; pass the argument:\n{}",
        found.len(),
        found.join("\n")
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
fn the_marks_are_argument_names_only() {
    assert_eq!(unfilled("home", "Tokens: {value}"), Some("{value}"));
    assert_eq!(unfilled("home", "struct A { value: u8 }"), None);
}
