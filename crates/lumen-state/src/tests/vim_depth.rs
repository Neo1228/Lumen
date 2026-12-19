//! Vim through the real key path: `:w <file>` inside the workspace, and `H M L` and the page keys
//! on wrapped rows.

use std::fs;

use lumen_core::layout::VIEWER_ROW_H;
use lumen_core::textfield::code;
use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn open_in_vim(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.set_open_files_in_side_panel(true);
    fs::write(state.cwd.join("note.txt"), text).expect("write fixture");
    state.set_vim_mode(true);
    state.open_file("note.txt");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "note.txt")
    });
    state.enter_edit_mode();
    assert!(
        state.edit_mode && state.editor.is_some(),
        "{}",
        state.status
    );
    (state, dir)
}

fn keys(state: &mut State, input: &str) {
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let name: String = chars.clone().take_while(|c| *c != '>').collect();
            let key = match name.as_str() {
                "Esc" => Some(KeyInput::Escape),
                "CR" => Some(KeyInput::Enter),
                _ => None,
            };
            if let Some(key) = key {
                for _ in 0..=name.len() {
                    chars.next();
                }
                state.handle_key(key);
                continue;
            }
        }
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

fn message(state: &State) -> String {
    state.tools.vim_message.clone().unwrap_or_default()
}

fn line(state: &State) -> usize {
    state.editor.as_ref().map_or(0, |editor| {
        editor.text[..editor.cursor.min(editor.text.len())]
            .matches('\n')
            .count()
    })
}

#[test]
fn w_with_a_path_writes_that_workspace_file_and_leaves_the_open_buffer_alone() {
    let (mut state, dir) = open_in_vim("vim-w-copy", "one\ntwo\n");
    keys(&mut state, "dd");
    assert!(state.editor.as_ref().is_some_and(|editor| editor.dirty));
    keys(&mut state, ":w copy.txt<CR>");
    let copy = state.cwd.join("copy.txt");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "two\n");
    assert_eq!(
        fs::read_to_string(state.cwd.join("note.txt")).unwrap_or_default(),
        "one\ntwo\n",
        "the open file is untouched"
    );
    let editor = state.editor.as_ref().expect("editor");
    assert_eq!(editor.path, "note.txt", "the buffer keeps its own file");
    assert!(editor.dirty, "and its unsaved state");
    assert_eq!(message(&state), "\"copy.txt\" 1L, 4B written");

    // An existing file needs `!`.
    keys(&mut state, "ix<Esc>:w copy.txt<CR>");
    assert_eq!(message(&state), "E13: File exists (add ! to override)");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "two\n");
    keys(&mut state, ":w! copy.txt<CR>");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "xtwo\n");
    assert!(message(&state).ends_with("written"), "{}", message(&state));

    // The open file's own path is a plain `:w`.
    keys(&mut state, ":w note.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.cwd.join("note.txt")).unwrap_or_default(),
        "xtwo\n"
    );
    assert!(state.editor.as_ref().is_some_and(|editor| !editor.dirty));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn w_refuses_paths_outside_the_workspace_and_says_so() {
    let (mut state, dir) = open_in_vim("vim-w-outside", "one\n");
    let outside = dir.join("outside.txt");
    keys(&mut state, ":w ../outside.txt<CR>");
    assert!(
        message(&state).starts_with("E212: Can't write"),
        "{}",
        message(&state)
    );
    assert!(message(&state).contains("only writes inside the workspace"));
    assert!(!outside.exists());
    let absolute = format!(":w {}<CR>", outside.display());
    keys(&mut state, &absolute);
    assert!(
        message(&state).starts_with("E212: Can't write"),
        "{}",
        message(&state)
    );
    assert!(!outside.exists());
    // A missing directory and a directory are reported, nothing is created.
    keys(&mut state, ":w nope/sub.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!state.cwd.join("nope").exists());
    fs::create_dir_all(state.cwd.join("pkg")).expect("dir");
    keys(&mut state, ":w pkg<CR>");
    assert!(message(&state).starts_with("E502"), "{}", message(&state));
    // Ranges and `>>` are supported and still confined to the workspace.
    keys(&mut state, ":1,1w part.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.cwd.join("part.txt")).unwrap_or_default(),
        "one\n"
    );
    keys(&mut state, ":w >> part.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.cwd.join("part.txt")).unwrap_or_default(),
        "one\none\n"
    );
    keys(&mut state, ":1,1w ../part.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!dir.join("part.txt").exists());
    keys(&mut state, ":w >> ../more.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!dir.join("more.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn w_does_not_follow_a_symlink_out_of_the_workspace() {
    let (mut state, dir) = open_in_vim("vim-w-symlink", "one\n");
    let outside = dir.join("elsewhere");
    fs::create_dir_all(&outside).expect("dir");
    std::os::unix::fs::symlink(&outside, state.cwd.join("link")).expect("symlink");
    keys(&mut state, ":w link/escaped.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!outside.join("escaped.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// Wrapped rows a line takes in the editor view of `state` (its width: the inspector's).
fn rows_of(state: &State, text: &str) -> usize {
    let max_chars = code::max_chars_for(state.layout_widths().inspector);
    code::wrap_code_line_count_with(text, max_chars, &mut Vec::new()).max(1)
}

fn visible_rows(state: &State) -> usize {
    let view_h = (state.viewport.1
        - lumen_core::layout::APP_HEADER_H
        - lumen_core::layout::STATUS_H
        - 75.0
        - 16.0
        - 6.0
        - state.editor_chrome_height())
    .max(80.0);
    (view_h / VIEWER_ROW_H).floor() as usize
}

/// Lines of 100 characters (three rows at the inspector's width) and 10 short ones, 30 in all.
fn wrapped_buffer() -> String {
    (0..30)
        .map(|n| {
            if n % 3 == 0 {
                format!("{n:02} {}", "w".repeat(97))
            } else {
                format!("{n:02}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn l_h_and_m_count_wrapped_rows_not_logical_lines() {
    let text = wrapped_buffer();
    let (mut state, dir) = open_in_vim("vim-hml-wrapped", &text);
    state.viewport = (1400.0, 700.0);
    state.viewer_scroll = 0.0;
    let lines: Vec<&str> = text.lines().collect();
    let rows = visible_rows(&state);
    let heights: Vec<usize> = lines.iter().map(|l| rows_of(&state, l)).collect();
    assert!(heights.iter().any(|h| *h > 1), "the buffer must wrap");
    // The last line that fits whole in `rows` rows.
    let mut used = 0;
    let mut bottom = 0;
    for (index, height) in heights.iter().enumerate() {
        if used + height > rows {
            break;
        }
        used += height;
        bottom = index;
    }
    assert!(bottom + 1 < rows, "wrapping must shorten the window");
    keys(&mut state, "L");
    assert_eq!(
        line(&state),
        bottom,
        "L goes to the last whole line on screen"
    );
    keys(&mut state, "H");
    assert_eq!(line(&state), 0);
    keys(&mut state, "M");
    let middle = line(&state);
    let above: usize = heights[..middle].iter().sum();
    assert!(
        above <= rows.div_ceil(2) && above + heights[middle] >= rows.div_ceil(2).min(used),
        "M lands on the line holding the middle row: line {middle}, {above} rows above, {rows} rows"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_f_and_ctrl_d_move_over_screen_rows() {
    let text = wrapped_buffer();
    let (mut state, dir) = open_in_vim("vim-page-wrapped", &text);
    state.viewport = (1400.0, 700.0);
    state.viewer_scroll = 0.0;
    let lines: Vec<&str> = text.lines().collect();
    let heights: Vec<usize> = lines.iter().map(|l| rows_of(&state, l)).collect();
    let rows = visible_rows(&state);
    let over = |budget: usize| {
        let mut used = 0;
        let mut at = 0;
        while at + 1 < heights.len() && used + heights[at] <= budget {
            used += heights[at];
            at += 1;
        }
        at.max(1)
    };
    state.handle_key(KeyInput::PageDown);
    assert_eq!(
        line(&state),
        over(rows - 1),
        "a page is rows - 1 screen rows"
    );
    keys(&mut state, "gg");
    let chord = lumen_input::Chord {
        key: lumen_input::ChordKey::Char('d'),
        mods: lumen_input::ChordMods {
            shift: false,
            alt: false,
            cmd: false,
        },
    };
    assert!(state.handle_chord(chord));
    assert_eq!(line(&state), over(rows / 2), "half a page is rows / 2");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn zt_zz_and_zb_place_the_caret_by_wrapped_rows() {
    let text = wrapped_buffer();
    let (mut state, dir) = open_in_vim("vim-z-wrapped", &text);
    state.viewport = (1400.0, 700.0);
    state.viewer_scroll = 0.0;
    let lines: Vec<&str> = text.lines().collect();
    let row_of = |state: &State, target: usize| -> usize {
        lines[..target].iter().map(|l| rows_of(state, l)).sum()
    };
    let rows = visible_rows(&state);
    keys(&mut state, "12G");
    let caret_row = row_of(&state, 11);
    assert!(caret_row > 11, "lines above wrap, so row != line");
    state.viewer_scroll = 0.0;
    keys(&mut state, "zt");
    assert_eq!(state.viewer_scroll, caret_row as f32 * VIEWER_ROW_H, "zt");
    keys(&mut state, "zb");
    let bottom = (caret_row as f32 - (rows as f32 - 1.0)) * VIEWER_ROW_H;
    assert_eq!(state.viewer_scroll, bottom.max(0.0), "zb");
    keys(&mut state, "zz");
    let middle =
        caret_row as f32 * VIEWER_ROW_H - (rows as f32 * VIEWER_ROW_H - VIEWER_ROW_H) / 2.0;
    assert_eq!(state.viewer_scroll, middle.max(0.0), "zz");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn w_new_file_shows_in_the_tree_without_collapsing_it() {
    let (mut state, dir) = open_in_vim("vim-w-tree", "one\n");
    fs::create_dir_all(state.cwd.join("pkg")).expect("dir");
    fs::create_dir_all(state.cwd.join("other")).expect("dir");
    fs::write(state.cwd.join("pkg/old.txt"), "x").expect("file");
    state.reload_files();
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|r| r.path == "pkg")
    });
    state.toggle_dir("pkg");
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|r| r.path == "pkg/old.txt")
    });
    let paths =
        |s: &State| -> Vec<String> { s.file_rows().iter().map(|r| r.path.clone()).collect() };

    keys(&mut state, ":w fresh.txt<CR>");
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|r| r.path == "fresh.txt")
    });
    assert!(
        paths(&state).contains(&"pkg/old.txt".to_owned()),
        "the open folder stays open: {:?}",
        paths(&state)
    );

    keys(&mut state, ":w pkg/deeper.txt<CR>");
    wait_for(&mut state, |s| {
        s.file_rows().iter().any(|r| r.path == "pkg/deeper.txt")
    });
    assert!(state.expanded_dirs_contains("pkg"));
    assert!(paths(&state).contains(&"pkg/old.txt".to_owned()));
    // A folder the tree never listed is left alone.
    let epoch = state.tree.epoch;
    keys(&mut state, ":w other/new.txt<CR>");
    assert_eq!(state.tree.epoch, epoch, "no full rescan");
    assert!(!state.tree.dir_children.contains_key("other"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn closed_folds_fold_into_one_viewer_row() {
    let (mut state, dir) = open_in_vim("vim-fold-view", "one\ntwo\nthree\nfour\nfive\n");
    assert_eq!(state.viewer_total_rows(80, false), 5);
    keys(&mut state, ":1,3fold<CR>");
    assert_eq!(state.editor_folds(), vec![(0, 2)]);
    assert_eq!(
        state.viewer_total_rows(80, false),
        3,
        "placeholder plus two lines"
    );
    assert_eq!(state.viewer_line_at_row(0), (0, 0));
    assert_eq!(state.viewer_line_at_row(1), (3, 1));
    assert_eq!(state.viewer_line_at_row(2), (4, 2));
    let _ = fs::remove_dir_all(&dir);
}
