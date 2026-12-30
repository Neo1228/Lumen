//! Editor hot paths on a 20,000-line Rust buffer: typing and fold scanning.

#[path = "../../lumen-core/benches/common/mod.rs"]
mod common;

use common::case;
use lumen_editor::editor::EditorState;
use lumen_editor::fold::{FoldScanner, fold_ranges};

const LINES: usize = 20_000;

/// Braced functions, so both indentation and brace folds exist.
fn source() -> Vec<String> {
    (0..LINES)
        .map(|i| match i % 4 {
            0 => format!("fn f{i}() {{"),
            1 => format!("    let v{i} = {i};"),
            2 => "    call(\"{\"); // }".to_owned(),
            _ => "}".to_owned(),
        })
        .collect()
}

fn main() {
    let mut lines = source();
    let text = lines.join("\n");

    let mut editor = EditorState::unsaved_file("bench.rs".to_owned(), text.clone());
    editor.cursor = text.find("fn f10000").unwrap_or(0);
    case("editor/type_and_erase_20k_lines", || {
        editor.insert_char('x');
        editor.backspace();
    });

    case("fold/first_scan_20k_lines", || {
        fold_ranges("rust", &lines, 4)
    });

    let mut scanner = FoldScanner::default();
    scanner.ranges("rust", &lines, 4);
    case("fold/keystroke_20k_lines", || {
        if let Some(line) = lines.get_mut(10_001) {
            if line.ends_with('x') {
                line.pop();
            } else {
                line.push('x');
            }
        }
        scanner.ranges("rust", &lines, 4)
    });
}
