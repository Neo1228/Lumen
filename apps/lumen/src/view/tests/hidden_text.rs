//! What a person decides on shows its hidden characters; ordinary writing stays as written.
//! A diagram that names remote content is drawn without it and offers to load it.

use super::*;

/// The accessibility labels and painted text of the `approval` scene running `command`.
fn approval_of(command: &str) -> String {
    let (_dir, mut state) = fresh("hidden-approval");
    assert!(state.apply_scene("approval"));
    state.set_waiting_command(command);
    tree(state, 1280.0, 860.0)
}

#[test]
fn a_reordered_command_is_spelled_out_on_the_approval_card() {
    let text = approval_of("cat notes\u{202E}txt.exe\u{200B}");
    assert!(text.contains("‹U+202E›"), "{text}");
    assert!(text.contains("‹U+200B›"), "{text}");
    assert!(!text.contains('\u{202E}'), "nothing reorders what is read");
    assert!(
        text.contains("Hidden or direction-changing characters"),
        "{text}"
    );
}

#[test]
fn ordinary_commands_get_no_marks_and_no_warning() {
    let command = "git commit -m '한글 설명 👨\u{200D}👩\u{200D}👧 שלום'";
    let text = approval_of(command);
    assert!(!text.contains("‹U+"), "{text}");
    assert!(!text.contains("Hidden or direction-changing"), "{text}");
}

#[test]
fn diff_and_code_lines_spell_out_hidden_characters() {
    let drawn = |line: &str| -> String {
        crate::view::chat::code::highlight_with_carry(line, "rust", Default::default())
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    };
    assert_eq!(
        drawn("if admin { // \u{202E} }"),
        "if admin { // ‹U+202E› }"
    );
    let ordinary = "let name = \"김 👩\u{200D}💻\";";
    assert_eq!(drawn(ordinary), ordinary);
}

#[test]
fn a_tool_row_and_a_decision_spell_out_hidden_characters() {
    let category = crate::icons::tool_category("run_command");
    let target = crate::view::chat::tools::tool_row_target(category, "run_command", "ls\u{2066}x");
    assert_eq!(target, "ls‹U+2066›x");
}

#[test]
fn a_diagram_with_remote_content_offers_to_load_it() {
    let remote = "flowchart TD\n  A@{ img: \"https://host.invalid/a.png\" }";
    let (_dir, mut state) = fresh("remote-diagram");
    state.preview_drawn_diagram(remote);
    assert!(state.mermaid_remote_blocked(remote));
    let mut runtime = runtime_for(state, (1280.0, 860.0));
    assert!(runtime.tree_text().contains("Remote content not loaded"));
    click(&mut runtime, "viewer.mermaid.load_remote");
    assert!(!runtime.state().mermaid_remote_blocked(remote));
    assert!(!runtime.tree_text().contains("Remote content not loaded"));
}

#[test]
fn a_diagram_without_remote_content_offers_nothing() {
    let local = "graph TD\n  A[See https://host.invalid/docs] --> B";
    let (_dir, mut state) = fresh("local-diagram");
    state.preview_drawn_diagram(local);
    let text = tree(state, 1280.0, 860.0);
    assert!(text.contains("viewer.mermaid.diagram"), "{text}");
    assert!(!text.contains("viewer.mermaid.load_remote"), "{text}");
}
