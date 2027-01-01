//! Every pressable node of every scene tree has a role, a name and a 24px pointer target.
//!
//! `pressables_allow.txt` lists the reviewed remainder, one `rule<TAB>key family` per line; a key
//! family folds digit runs to `#`. The list may only shrink: a finding outside it fails its shard,
//! and so does nothing else. Set `LUMEN_PRESSABLE_REPORT=<dir>` to write every finding of a shard
//! to that directory.

use super::*;
use lumen_framework::HitTarget;
use std::collections::{BTreeMap, BTreeSet};

/// WCAG 2.2 SC 2.5.8 minimum target, in logical px.
const TARGET_MIN: f32 = 24.0;
const SHARDS: usize = 12;
const ALLOW: &str = include_str!("pressables_allow.txt");

/// A key with indexes, ids and hashes folded to `#`.
fn family(key: &str) -> String {
    let mut out = String::new();
    for c in key.chars() {
        if c.is_ascii_digit() {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn rules(hit: &HitTarget) -> Vec<&'static str> {
    let mut broken = Vec::new();
    if hit.role.is_none() {
        broken.push("no-role");
    }
    if hit
        .label
        .as_deref()
        .is_none_or(|label| label.trim().is_empty())
    {
        broken.push("no-label");
    }
    // Links inside running text are exempt from the size rule (SC 2.5.8 "inline").
    let small = hit.shape.w < TARGET_MIN || hit.shape.h < TARGET_MIN;
    if small && hit.role.as_deref() != Some("link") {
        broken.push("small-target");
    }
    broken
}

fn sweep(name: &str, out: &mut Vec<(String, String)>) {
    let dir = temp_dir("pressables");
    let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
    if name == "skills" || name == "artifacts" {
        state.set_workspace(&dir);
    }
    if !state.apply_scene(name) {
        return;
    }
    let runtime = runtime_for(state, (1512.0, 982.0));
    for hit in &runtime.scene().hits {
        if !hit.press || hit.shape.w <= 0.0 || hit.shape.h <= 0.0 {
            continue;
        }
        let key = hit.key.as_deref().unwrap_or("-");
        for rule in rules(hit) {
            out.push((
                format!("{rule}\t{}", family(key)),
                format!("scene {name}: {key} {:.0}x{:.0}", hit.shape.w, hit.shape.h),
            ));
        }
    }
}

fn shard(index: usize) {
    let mut findings = Vec::new();
    for (name, _) in crate::state::scenes().iter().skip(index).step_by(SHARDS) {
        sweep(name, &mut findings);
    }
    if let Some(report) = lumen_common::proc::login_env::var_os("LUMEN_PRESSABLE_REPORT") {
        let lines: Vec<String> = findings
            .iter()
            .map(|(identity, detail)| format!("{identity}\t{detail}"))
            .collect();
        let path = std::path::Path::new(&report).join(format!("pressables-{index}.tsv"));
        std::fs::write(path, lines.join("\n")).expect("write pressable report");
    }
    let allow: BTreeSet<&str> = ALLOW
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    let mut failures = BTreeMap::new();
    for (identity, detail) in &findings {
        if !allow.contains(identity.as_str()) {
            failures.entry(identity).or_insert(detail);
        }
    }
    assert!(
        failures.is_empty(),
        "{} pressable(s) without role, name or 24px target:\n{}",
        failures.len(),
        failures
            .iter()
            .map(|(identity, detail)| format!("{identity}\t({detail})"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

macro_rules! pressable_shards {
    ($($name:ident => $index:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                shard($index);
            }
        )*
    };
}

pressable_shards!(
    pressables_0 => 0, pressables_1 => 1, pressables_2 => 2, pressables_3 => 3,
    pressables_4 => 4, pressables_5 => 5, pressables_6 => 6, pressables_7 => 7,
    pressables_8 => 8, pressables_9 => 9, pressables_10 => 10, pressables_11 => 11,
);
