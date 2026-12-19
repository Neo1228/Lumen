//! Chat depth UI: image lightbox, message attachment chips and the `@` mention popup.

use super::*;
use crate::state::Clipboard;
use crate::state::Msg;
use lumen_framework::KeyInput;
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (1512.0, 948.0);

#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}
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
fn a_single_image_has_no_step_buttons() {
    let state = staged_state("lightbox-single", &["only.png"]);
    let mut runtime = runtime_for(state, SIZE);
    click(&mut runtime, "composer.image.0");
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=lightbox.close"), "{text}");
    assert!(!text.contains("key=lightbox.prev"), "{text}");
}

#[test]
fn stored_message_images_show_chips_above_the_bubble() {
    let dir = temp_dir("lightbox-message");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        let mut msg = Msg::user("look at this");
        msg.images = vec![lumen_core::session::MsgImage {
            name: "shot.png".into(),
            media_type: "image/png".into(),
            sha256: "0".repeat(64),
            bytes: 1,
        }];
        session.messages.push(msg);
    }
    state.select_center_chat();
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=msg.image.0."), "{text}");
    let key = text
        .lines()
        .find_map(|line| {
            let at = line.find("key=msg.image.0.")?;
            let rest = &line[at + 4..];
            Some(rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())].to_owned())
        })
        .unwrap();
    click(&mut runtime, &key);
    assert!(runtime.state().image_lightbox_open());
    // The file is not in the store: the overlay says so instead of a picture.
    assert!(runtime.tree_text().contains("key=lightbox.error"));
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

fn tool_state(tag: &str, tools: Vec<crate::state::ToolNote>) -> State {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let session_id = state.raw().sessions.first().map(|s| s.id.clone()).unwrap();
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        session.messages.push(Msg::user("run it"));
        let mut reply = Msg::assistant("Done.");
        reply.tools = tools;
        session.messages.push(reply);
    }
    state.select_center_chat();
    state.toggle_details(format!("{session_id}:1"));
    state
}

fn note(name: &str, detail: &str, status: &str, result: &str) -> crate::state::ToolNote {
    crate::state::ToolNote {
        name: name.into(),
        detail: detail.into(),
        status: status.into(),
        result: result.into(),
    }
}

#[test]
fn expanded_bash_run_shows_exit_status_output_tail_and_copy_actions() {
    let output: String = (1..=12).map(|n| format!("line {n}\n")).collect();
    let mut state = tool_state(
        "tool-card-bash",
        vec![note(
            "bash",
            "cargo test",
            "done",
            &format!("exit code: 101\n{output}"),
        )],
    );
    let clipboard = Recorder::default();
    state.set_clipboard_backend(Box::new(clipboard.clone()));
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tool.card."), "{text}");
    assert!(text.contains("Exit 101"), "{text}");
    assert!(text.contains("4 earlier lines"), "{text}");
    assert!(
        text.contains("line 12") && !text.contains("line 4\n"),
        "{text}"
    );
    assert!(text.contains("key=tool.copy.cmd."), "{text}");
    let out_key = text
        .lines()
        .find_map(|line| {
            let at = line.find("key=tool.copy.out.")?;
            let rest = &line[at + 4..];
            Some(rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())].to_owned())
        })
        .expect("copy output button");
    click(&mut runtime, &out_key);
    let copied = clipboard.0.borrow().clone();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].starts_with("line 1\n"), "{copied:?}");
    assert!(runtime.state().copy_feedback(&out_key));
}

#[test]
fn successful_commands_show_exit_zero_and_tools_without_output_show_no_card() {
    let state = tool_state(
        "tool-card-ok",
        vec![
            note("bash", "true", "done", "exit code: 0\n"),
            note("read", "src/lib.rs", "done", ""),
            note("read", "README.md", "done", "# readme\nsecond"),
        ],
    );
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(text.contains("Exit 0"), "{text}");
    assert_eq!(text.matches("key=tool.card.").count(), 2, "{text}");
    assert!(text.contains("key=tool.copy.out."), "{text}");
    assert!(
        !text.contains("key=tool.copy.cmd.") || text.matches("key=tool.copy.cmd.").count() == 1
    );
}

#[test]
fn collapsed_runs_draw_no_cards() {
    let dir = temp_dir("tool-card-collapsed");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.clear();
        let mut reply = Msg::assistant("Done.");
        reply.tools = vec![note("bash", "ls", "done", "exit code: 0\nfile")];
        session.messages.push(reply);
    }
    state.select_center_chat();
    let text = tree(state, SIZE.0, SIZE.1);
    assert!(!text.contains("key=tool.card."), "{text}");
}
