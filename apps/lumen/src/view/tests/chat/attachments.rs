//! Chat depth UI: image lightbox, message attachment chips and the `@` mention popup.

use super::super::*;
use lumen_framework::KeyInput;

const SIZE: (f32, f32) = (1512.0, 948.0);

/// A 1x1 PNG.
const PNG_1X1: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50,
    0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn staged_state(tag: &str, names: &[&str]) -> State {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    for name in names {
        let path = dir.join(name);
        std::fs::write(&path, PNG_1X1).unwrap();
        assert!(state.attach_image_path(&path), "{name} attaches");
    }
    state
}

#[test]
fn pressing_a_composer_image_chip_opens_the_lightbox_and_close_dismisses_it() {
    let state = staged_state("lightbox-chip", &["a.png", "b.png"]);
    let mut runtime = runtime_for(state, SIZE);
    assert!(!runtime.tree_text().contains("key=lightbox.stage"));
    click(&mut runtime, "composer.image.1");
    let text = runtime.tree_text().to_owned();
    for key in [
        "key=lightbox.stage",
        "key=lightbox.image",
        "key=lightbox.prev",
        "key=lightbox.next",
        "key=lightbox.close",
    ] {
        assert!(text.contains(key), "missing {key}:\n{text}");
    }
    click(&mut runtime, "lightbox.prev");
    assert_eq!(runtime.state().image_lightbox().unwrap().name, "a.png");
    click(&mut runtime, "lightbox.close");
    assert!(!runtime.state().image_lightbox_open());
    assert!(!runtime.tree_text().contains("key=lightbox.stage"));
}

#[test]
fn mention_popup_lists_files_and_enter_inserts_the_selected_path() {
    let dir = temp_dir("mention-view");
    let workspace = dir.join("workspace");
    let _ = std::fs::create_dir_all(workspace.join("src"));
    let _ = std::fs::write(workspace.join("src/lib.rs"), "fn a() {}\n");
    let _ = std::fs::write(workspace.join("README.md"), "# a\n");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_workspace(&workspace);
    state.handle_key(KeyInput::Text("see @lib".into()));
    for _ in 0..2000 {
        state.tick();
        if !state.mention_popup_rows().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!state.mention_popup_rows().is_empty());
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=mention.popup"), "{text}");
    assert!(text.contains("key=mention.row.0"), "{text}");
    click(&mut runtime, "mention.row.0");
    assert_eq!(runtime.state().composer().draft, "see @src/lib.rs ");
    assert!(!runtime.tree_text().contains("key=mention.popup"));
}
