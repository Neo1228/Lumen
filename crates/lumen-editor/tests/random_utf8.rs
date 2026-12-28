//! Every function that cuts file text at computed offsets, on random UTF-8: none may panic.

use lumen_editor::brackets::matching_pair;
use lumen_editor::fold::{brace_fold_ranges, fold_ranges};
use lumen_editor::indent::{
    IndentStyle, dedent_for_closer, indent_folds, newline_with_indent, toggle_comment,
};
use lumen_editor::lsp::markdown::parse_markdown;
use lumen_editor::mermaid::loads_remote;
use lumen_editor::notebook::{from_percent, notebook_to_markdown, parse};
use lumen_editor::search::{FindOptions, Finder, vim_to_regex};
use lumen_editor::structural::{Grammar, Rule, outline};
use lumen_editor::table::{TableFormat, parse_table};
use lumen_editor::table_edit::parse_editable;

const PIECES: &[&str] = &[
    "fn ", "let ", "def ", "class ", "{", "}", "(", ")", "[", "]", "<", ">", "\"", "'", "`", "```",
    "~~~", "#", "# %%", "%", "*", "**", "_", "|", "-", "---", ":", ";", ",", ".", "\\", "\\(", "/",
    "//", "/*", "*/", "\n", "\n", "\r\n", " ", "  ", "\t", "=", "!", "&", "@", "+", "?", "$", "^",
    "a", "0", "é", "e\u{301}", "변수", "名", "𝑓", "🙂", "İ", "ǅ", "\u{3000}", "\u{a0}", "\u{200b}",
    "\u{202e}", "\0", "<img", "url(", "](", "![",
];

#[test]
fn random_utf8_never_panics_the_text_functions() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = move |bound: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
    };
    for round in 0..3_000 {
        let text: String = (0..below(30))
            .map(|_| {
                if below(8) == 0 {
                    char::from_u32(below(0x11_0000) as u32)
                        .unwrap_or('\u{fffd}')
                        .to_string()
                } else {
                    PIECES[below(PIECES.len())].to_owned()
                }
            })
            .collect();
        let run = std::panic::catch_unwind(|| cut_everywhere(&text));
        assert!(run.is_ok(), "round {round}: {text:?}");
    }
}

fn cut_everywhere(text: &str) {
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    for language in ["rs", "py", "ts", "lua", "go", "md", "yaml", "txt"] {
        let _ = fold_ranges(language, &lines, 4);
        let _ = brace_fold_ranges(language, &lines);
    }
    let _ = indent_folds(&lines, 4);
    for caret in 0..=text.len() {
        let _ = matching_pair(text, caret);
        if text.is_char_boundary(caret) {
            let _ = newline_with_indent(text, caret, "    ", true);
            let _ = dedent_for_closer(&text[..caret], "    ");
        }
    }
    let _ = IndentStyle::detect(text, IndentStyle::Spaces(4));
    for leader in ["//", "#", "--"] {
        let _ = toggle_comment(text, leader);
    }
    let _ = parse_markdown(text);
    let _ = loads_remote(text);
    let _ = parse(text);
    let _ = notebook_to_markdown(text);
    let _ = from_percent(text, "{\"nbformat\":4,\"metadata\":{},\"cells\":[]}");
    let _ = vim_to_regex(text);
    if let Ok(finder) = Finder::new(text, FindOptions::default()) {
        let _ = finder.regex().find_all(text, 100);
    }
    for regex in [false, true] {
        let options = FindOptions {
            regex,
            ..FindOptions::default()
        };
        if let Ok(finder) = Finder::new("é|a", options) {
            for found in finder.regex().find_all(text, 100) {
                let _ = finder.expand(text, &found, "$0\\U$0é");
            }
        }
    }
    for grammar in [Grammar::Rust, Grammar::Python, Grammar::TypeScript] {
        let _ = outline(grammar, text);
        if let Ok(rule) = Rule::new(grammar, "$A($B)", Some("$B($A)")) {
            let _ = rule.find(text, 20);
            let _ = rule.apply(text);
        }
    }
    for format in [TableFormat::Csv, TableFormat::Tsv, TableFormat::Json] {
        let _ = parse_table(format, text);
        if let Ok(table) = parse_editable(format, text) {
            let _ = table.render();
        }
    }
}
