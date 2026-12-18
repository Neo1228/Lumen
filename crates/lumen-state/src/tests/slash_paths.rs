//! Slash commands that take paths understand quotes and escapes (one shared tokenizer), and
//! `/sessions` can open a session.

use std::fs;

use super::support::*;

#[test]
fn newfile_and_newdir_take_quoted_and_escaped_paths_with_spaces() {
    let (mut state, _dir) = fresh_state("paths-new");
    for command in [
        r#"/newfile "my notes.txt""#,
        "/newfile 'it''s here.txt'",
        r"/newfile esc\ aped.txt",
        "/newfile plain name.txt",
        r#"/newdir "my folder""#,
    ] {
        state.handle_command(command);
        settle(&mut state);
    }
    for made in [
        "my notes.txt",
        "its here.txt",
        "esc aped.txt",
        "plain name.txt",
    ] {
        assert!(state.cwd.join(made).is_file(), "{made}");
    }
    assert!(state.cwd.join("my folder").is_dir());
}

#[test]
fn mv_moves_between_paths_with_spaces_and_rejects_the_wrong_word_count() {
    let (mut state, _dir) = fresh_state("paths-mv");
    fs::write(state.cwd.join("a b.txt"), "x").unwrap();
    state.handle_command(r#"/mv "a b.txt" 'c d.txt'"#);
    settle(&mut state);
    assert!(!state.cwd.join("a b.txt").exists());
    assert_eq!(fs::read_to_string(state.cwd.join("c d.txt")).unwrap(), "x");

    state.handle_command("/mv only-one");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command("/mv a b c");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command(r#"/mv "unterminated b"#);
    assert!(last_system_text(&state).contains("unterminated"));
    assert!(
        state.cwd.join("c d.txt").exists(),
        "nothing moved on errors"
    );
}

#[test]
fn rm_takes_a_quoted_path_with_and_without_dash_r() {
    let (mut state, _dir) = fresh_state("paths-rm");
    fs::write(state.cwd.join("two words.txt"), "x").unwrap();
    fs::create_dir_all(state.cwd.join("my dir/inner")).unwrap();
    fs::write(state.cwd.join("my dir/inner/f"), "y").unwrap();
    state.handle_command(r#"/rm "two words.txt""#);
    settle(&mut state);
    assert!(!state.cwd.join("two words.txt").exists());
    state.handle_command(r#"/rm -r "my dir""#);
    settle(&mut state);
    assert!(!state.cwd.join("my dir").exists());
    state.handle_command("/rm");
    assert!(state.status.contains("Usage: /rm"), "{}", state.status);
}

#[test]
fn open_accepts_a_quoted_path() {
    let (mut state, _dir) = fresh_state("paths-open");
    fs::write(state.cwd.join("read me.txt"), "alpha\n").unwrap();
    state.handle_command(r#"/open "read me.txt""#);
    assert!(
        wait_until(|| {
            state.tick();
            state.viewer.is_some()
        }),
        "the quoted path opens"
    );
    assert!(
        state
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "read me.txt")
    );
}

#[test]
fn sessions_lists_with_a_marker_and_opens_by_number_id_or_title() {
    let (mut state, _dir) = fresh_state("sessions-open");
    state.new_session();
    state.handle_command("/rename Zebra plan");
    state.new_session();
    state.handle_command("/rename Zebra report");
    state.new_session();
    state.handle_command("/rename Apple");
    let report_id = state
        .sessions()
        .iter()
        .find(|session| session.title == "Zebra report")
        .map(|session| session.id.clone())
        .unwrap();
    let active_title = |state: &super::super::State| {
        state
            .active_session()
            .map(|session| session.title.clone())
            .unwrap_or_default()
    };

    state.handle_command("/sessions");
    let listing = last_system_text(&state);
    let marked = format!("*{:02} Apple", state.active_index());
    assert!(listing.contains(&marked), "{listing}");

    state.handle_command("/sessions 3");
    assert_eq!(state.active_index(), 3);
    state.handle_command(&format!("/sessions {report_id}"));
    assert_eq!(active_title(&state), "Zebra report");
    state.handle_command("/sessions apple");
    assert_eq!(active_title(&state), "Apple");

    let before = state.active_index();
    state.handle_command("/sessions zebra");
    assert!(last_system_text(&state).contains("2 sessions match 'zebra'"));
    assert_eq!(
        state.active_index(),
        before,
        "an ambiguous title opens nothing"
    );
    state.handle_command("/sessions nothing-like-this");
    assert!(last_system_text(&state).contains("No session matching"));
}

#[test]
fn usage_never_prints_negative_zero_and_new_takes_a_title() {
    let (mut state, _dir) = fresh_state("usage-new");
    state.handle_command("/usage");
    let text = last_system_text(&state);
    assert!(!text.contains("$-"), "{text}");
    assert!(
        text.contains("this session 0 tokens (0 cached) · $0.0000 cost"),
        "{text}"
    );
    state.handle_command("/new Release notes");
    assert_eq!(
        state.active_session().map(|session| session.title.as_str()),
        Some("Release notes")
    );
    state.handle_command("/new");
    assert_eq!(
        state.active_session().map(|session| session.title.as_str()),
        Some("New session")
    );
}
