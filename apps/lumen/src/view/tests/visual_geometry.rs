//! Geometry regressions for repeated alignment defects: right-aligned section counts, compact
//! card actions, centred monogram/code chips, tab label budgets and toast close placement.

use super::*;

fn scene(name: &str) -> Runtime<State> {
    let dir = temp_dir(name);
    let mut state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    assert!(state.apply_scene(name), "unknown scene {name}");
    runtime_for(state, (1512.0, 982.0))
}

fn rect_of(line: &str) -> (f32, f32, f32, f32) {
    let end = line.rfind(']').expect("rect end");
    let start = line[..end].rfind('[').expect("rect start");
    let mut parts = line[start + 1..end].split_whitespace();
    let mut pos = parts.next().expect("pos").split(',');
    let x: f32 = pos.next().expect("x").parse().expect("x number");
    let y: f32 = pos.next().expect("y").parse().expect("y number");
    let mut size = parts.next().expect("size").split('x');
    let w: f32 = size.next().expect("w").parse().expect("w number");
    let h: f32 = size.next().expect("h").parse().expect("h number");
    (x, y, w, h)
}

fn line_with<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle}"))
}

fn center((x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32) {
    (x + w * 0.5, y + h * 0.5)
}

#[test]
fn section_count_is_flush_right() {
    let runtime = scene("home");
    let text = runtime.tree_text();
    let header = rect_of(line_with(text, "key=section.sessions "));
    let count_line = text
        .lines()
        .skip_while(|line| !line.contains("key=section.sessions "))
        .find(|line| line.contains(" total\""))
        .expect("session total text");
    let count = rect_of(count_line);
    let right_gap = (header.0 + header.2) - (count.0 + count.2);
    assert!(
        right_gap.abs() <= 2.5,
        "session count is not flush right: gap {right_gap}"
    );
}

#[test]
fn empty_bots_card_uses_compact_xs_buttons() {
    let runtime = scene("home");
    let text = runtime.tree_text();
    let new_bot = rect_of(line_with(text, "key=sidebar.bots.empty.new "));
    let skip = rect_of(line_with(text, "key=sidebar.bots.empty.skip "));
    assert_eq!(new_bot.1, skip.1, "buttons share a baseline row");
    assert_eq!(new_bot.3, 24.0, "xs button height");
    assert_eq!(skip.3, 24.0, "xs button height");
    let gap = skip.0 - (new_bot.0 + new_bot.2);
    assert!((gap - 6.0).abs() <= 0.5, "action gap {gap}");
    assert!(new_bot.2 <= 80.0, "icon xs button width {}", new_bot.2);
    assert!(skip.2 <= 48.0, "text xs button width {}", skip.2);
}

#[test]
fn monogram_letters_are_centred_in_their_badge() {
    let runtime = scene("workspaces");
    let text = runtime.tree_text();
    let badge = rect_of(line_with(text, "key=workspaces.repo.badge.0 "));
    let line = text
        .lines()
        .skip_while(|line| !line.contains("key=workspaces.repo.badge.0 "))
        .find(|line| line.contains("Text \"LU\""))
        .expect("monogram text");
    let (bx, by) = center(badge);
    let (tx, ty) = center(rect_of(line));
    assert!((bx - tx).abs() <= 0.75, "monogram x: {bx} vs {tx}");
    assert!((by - ty).abs() <= 0.75, "monogram y: {by} vs {ty}");
}

#[test]
fn inline_code_text_is_centred_in_its_chip() {
    let runtime = scene("agents");
    let text = runtime.tree_text();
    let chip = rect_of(line_with(text, "label=\"Open file stream.ts\""));
    let label = rect_of(line_with(text, "Text \"stream.ts\""));
    let (cx, cy) = center(chip);
    let (lx, ly) = center(label);
    assert!((cx - lx).abs() <= 0.75, "chip text x: {cx} vs {lx}");
    assert!((cy - ly).abs() <= 0.75, "chip text y: {cy} vs {ly}");
}

#[test]
fn active_tab_still_fits_its_full_title_after_width_accounting() {
    let dir = temp_dir("editor-tabs-geometry");
    for path in ["crates/framework/src/lib.rs", "docs/guide/files.md"] {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("scene dirs");
        }
        std::fs::write(&full, "fn scene() {}\n").expect("scene file");
    }
    let mut state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    assert!(state.apply_scene("editor-tabs"));
    let runtime = runtime_for(state, (1512.0, 982.0));
    let text = runtime.tree_text();
    let tab = rect_of(line_with(text, "key=tab.editor.docs/guide/files.md "));
    let needed = 60.0 + tab_title_width("files.md", true);
    assert!(
        tab.2 >= needed - 0.01,
        "tab width {} < needed {needed}",
        tab.2
    );
    assert!(
        text.lines().any(|line| line.contains("Text \"files.md\"")),
        "title was clipped"
    );
}

#[test]
fn approval_diff_file_and_hunk_actions_share_right_edge() {
    let runtime = scene("approval-diff");
    let text = runtime.tree_text();
    let file_allow = text
        .lines()
        .find(|line| line.contains("key=approval.file.") && line.contains(".allow "))
        .expect("file allow button");
    let hunk_allow = text
        .lines()
        .find(|line| line.contains("key=approval.hunk.") && line.contains(".allow "))
        .expect("hunk allow button");
    let file = rect_of(file_allow);
    let hunk = rect_of(hunk_allow);
    let file_right = file.0 + file.2;
    let hunk_right = hunk.0 + hunk.2;
    assert!(
        (file_right - hunk_right).abs() <= 0.5,
        "action columns misaligned: file {file_right} vs hunk {hunk_right}"
    );
}

#[test]
fn toast_close_button_sits_on_the_corner_by_42_percent() {
    let runtime = scene("toasts");
    let text = runtime.tree_text();
    let close_line = line_with(text, "key=toast.dismiss.");
    let id = close_line
        .split("key=toast.dismiss.")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("toast id");
    let close = rect_of(close_line);
    let card = rect_of(line_with(text, &format!("key=toast.card.{id} ")));
    assert_eq!(close.2, 24.0, "close width");
    assert_eq!(close.3, 24.0, "close height");
    assert!(
        (close.0 - (card.0 - 24.0 * 0.42)).abs() <= 0.75,
        "close x {} vs card x {}",
        close.0,
        card.0
    );
    assert!(
        (close.1 - (card.1 - 24.0 * 0.42)).abs() <= 0.75,
        "close y {} vs card y {}",
        close.1,
        card.1
    );
}
