//! A dialog reports where the text of its focused field starts, for the pointer and the input
//! method. The report is summed by hand in several dialogs, so it is held against the drawn caret.

use super::rule_support::{SIZE, render};

/// One scene of every dialog and panel that reports a focused field.
const SCENES: &[&str] = &[
    "add-repo-clone",
    "add-repo-error",
    "automations-editor",
    "new-task",
    "new-workspace",
    "onboarding-folder",
    "quick-commands",
    "search",
    "search-structural",
    "settings-mcp",
    "settings-search",
    "workspace-board",
];

/// The drawn carets: bars 1.5 px wide.
fn carets(tree: &str) -> Vec<(f32, f32, f32)> {
    tree.lines()
        .filter_map(|line| {
            let start = line.rfind('[')?;
            let inner = line.get(start + 1..line.rfind(']')?)?;
            let (pos, size) = inner.split_once(' ')?;
            let (x, y) = pos.split_once(',')?;
            let (w, h) = size.split_once('x')?;
            let w: f32 = w.parse().ok()?;
            let bar = ((1.0..=2.0).contains(&w), h.parse::<f32>().ok()?);
            (bar.0 && (10.0..=24.0).contains(&bar.1))
                .then(|| Some((x.parse().ok()?, y.parse().ok()?, bar.1)))?
        })
        .collect()
}

#[test]
fn the_reported_text_origin_of_a_field_is_where_its_caret_is_drawn() {
    let root = lumen_common::testutil::short_temp_dir();
    let mut wrong = Vec::new();
    for scene in SCENES {
        let runtime = render(&root, scene, SIZE);
        let (x, y, _, _) = runtime
            .state()
            .focused_field_caret_rect()
            .unwrap_or_else(|| panic!("{scene}: no focused field"));
        let drawn = carets(runtime.tree_text());
        // The caret is pulled 1.5 px to the left, over the gap between two letters, and the tree
        // rounds to whole pixels.
        let hit = drawn
            .iter()
            .any(|(cx, cy, _)| (cx - x).abs() <= 2.5 && (cy - y).abs() <= 1.0);
        if !hit {
            wrong.push(format!("{scene}: reported {x},{y}, drawn {drawn:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
