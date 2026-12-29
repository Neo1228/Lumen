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
        assert!(state.ws.cwd.join(made).is_file(), "{made}");
    }
    assert!(state.ws.cwd.join("my folder").is_dir());
}

#[test]
fn mv_moves_between_paths_with_spaces_and_rejects_the_wrong_word_count() {
    let (mut state, _dir) = fresh_state("paths-mv");
    fs::write(state.ws.cwd.join("a b.txt"), "x").unwrap();
    state.handle_command(r#"/mv "a b.txt" 'c d.txt'"#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("a b.txt").exists());
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("c d.txt")).unwrap(),
        "x"
    );

    state.handle_command("/mv only-one");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command("/mv a b c");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command(r#"/mv "unterminated b"#);
    assert!(last_system_text(&state).contains("unterminated"));
    assert!(
        state.ws.cwd.join("c d.txt").exists(),
        "nothing moved on errors"
    );
}

#[test]
fn rm_takes_a_quoted_path_with_and_without_dash_r() {
    let (mut state, _dir) = fresh_state("paths-rm");
    fs::write(state.ws.cwd.join("two words.txt"), "x").unwrap();
    fs::create_dir_all(state.ws.cwd.join("my dir/inner")).unwrap();
    fs::write(state.ws.cwd.join("my dir/inner/f"), "y").unwrap();
    state.handle_command(r#"/rm "two words.txt""#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("two words.txt").exists());
    state.handle_command(r#"/rm -r "my dir""#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("my dir").exists());
    state.handle_command("/rm");
    assert!(state.status.contains("Usage: /rm"), "{}", state.status);
}
