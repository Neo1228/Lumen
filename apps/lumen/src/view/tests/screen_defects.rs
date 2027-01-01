//! Screens that once said or placed a thing wrongly.

use super::rule_support::render;
use super::*;

fn scene(name: &str, size: (f32, f32)) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    // The editor scenes open this file; one module only, so "ap" matches no symbol.
    let source = dir.path().join("ws/crates/framework/src");
    std::fs::create_dir_all(&source).expect("workspace");
    std::fs::write(source.join("lib.rs"), "mod part;\n").expect("workspace");
    // As `--snap` draws it: a workspace of its own and the scene's background work finished.
    let runtime = render(dir.path(), name, size);
    (dir, runtime)
}

fn rect(runtime: &Runtime<State>, key: &str) -> (f32, f32, f32, f32) {
    tree_rect(runtime.tree_text(), &format!("key={key} "))
}

#[test]
fn the_accounts_panel_opens_beside_its_avatar() {
    let (_dir, runtime) = scene("accounts-popover", (1512.0, 948.0));
    let (avatar_x, avatar_y, avatar_w, avatar_h) = rect(&runtime, "rail.profile");
    let (x, y, _, height) = rect(&runtime, "accounts.panel");
    assert!(
        x >= avatar_x + avatar_w && x <= avatar_x + avatar_w + 24.0,
        "{x}"
    );
    assert!(
        y < avatar_y && y + height >= avatar_y + avatar_h,
        "{y} {height}"
    );
}

#[test]
fn a_tall_popover_ends_below_the_title_bar() {
    let (_dir, runtime) = scene("usage-popover", (900.0, 700.0));
    let (_, y, _, _) = rect(&runtime, "usage.panel");
    assert!(y >= crate::view::theme::TOPBAR_H, "{y}");
}

#[test]
fn a_media_file_has_one_footer_in_its_own_words() {
    for (name, words) in [
        ("viewer-media-audio", "Audio file"),
        ("viewer-media-video", "Video file"),
    ] {
        let (_dir, runtime) = scene(name, (1512.0, 948.0));
        let tree = runtime.tree_text();
        assert!(tree.contains(words), "{name}");
        for wrong in ["1 line", "binary hex", "Read-only", "key=viewer.copy "] {
            assert!(!tree.contains(wrong), "{name} shows {wrong}");
        }
    }
    let (_dir, runtime) = scene("viewer-pdf", (1512.0, 948.0));
    let tree = runtime.tree_text();
    assert!(tree.contains("key=viewer.pdf.bar"));
    assert!(
        !tree.contains("key=viewer.meta"),
        "the PDF has a second footer"
    );
}

#[test]
fn an_available_update_offers_to_download_it() {
    let (_dir, runtime) = scene("update-dialog", (1512.0, 948.0));
    assert!(runtime.tree_text().contains("key=update.download "));
}

#[test]
fn an_open_pull_request_reads_as_a_state_not_a_verb() {
    let (_dir, mut runtime) = scene("forge-pr", (1512.0, 948.0));
    runtime.state_mut().set_language(crate::state::Lang::Ko);
    runtime.mark_dirty();
    runtime.frame(0.0);
    let tree = runtime.tree_text();
    assert!(tree.contains("Text \"열림\""), "{tree}");
    assert!(!tree.contains("Text \"열기\""), "{tree}");
}

#[test]
fn go_to_symbol_says_when_nothing_matches() {
    let (_dir, runtime) = scene("editor-symbols", (1512.0, 948.0));
    assert!(runtime.tree_text().contains("No matching symbols"));
}
