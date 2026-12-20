//! Engine behaviour the real-Vim corpus cannot record: macro recording, the clipboard seam,
//! host events, highlights, options and messages.

use super::support::Session;

#[test]
fn recording_a_macro_stores_the_keys_without_the_closing_q_and_plays_them_back() {
    let mut s = Session::new("a\nb\nc\nd\n", 1, 1);
    s.keys("qqA!<Esc>jq");
    s.keys("2@q");
    assert_eq!(s.buf.text, "a!\nb!\nc!\nd\n");
    s.keys("u");
    assert_eq!(s.buf.text, "a!\nb\nc\nd\n", "`2@q` is one undo step");
}

#[test]
fn yank_and_put_go_through_the_clipboard_when_unnamedplus_is_on() {
    let mut s = Session::new("one\ntwo\n", 1, 1);
    s.vim.options_mut().unnamed_plus = true;
    s.keys("yy");
    assert_eq!(s.host.clipboard.as_deref(), Some("one\n"));
    s.host.clipboard = Some("from outside".into());
    s.keys("jp");
    assert_eq!(s.buf.text, "one\ntfrom outsidewo\n");
    s.host.clipboard = Some("a\nb\n".into());
    s.keys("P");
    assert_eq!(
        s.buf.text, "one\na\nb\ntfrom outsidewo\n",
        "clipboard text ending in a newline pastes as lines"
    );
}

#[test]
fn search_highlight_follows_hlsearch_incsearch_and_noh() {
    let mut s = Session::new("foo bar foo\n", 1, 1);
    s.vim.options_mut().hlsearch = true;
    assert_eq!(s.vim.highlight_pattern(), None);
    s.keys("/ba");
    assert_eq!(
        s.vim.highlight_pattern().map(|p| p.0),
        Some("ba"),
        "incsearch previews the text typed so far"
    );
    s.keys("r<CR>");
    assert_eq!(s.vim.highlight_pattern().map(|p| p.0), Some("bar"));
    s.keys(":noh<CR>");
    assert_eq!(s.vim.highlight_pattern(), None);
    s.keys("n");
    assert_eq!(
        s.vim.highlight_pattern().map(|p| p.0),
        Some("bar"),
        "a new search shows highlights again"
    );
    s.keys(":set nohls<CR>");
    assert_eq!(s.vim.highlight_pattern(), None);
}

#[test]
fn a_macro_is_one_undo_step_and_never_recurses_forever() {
    let mut s = Session::new("1\n2\n3\n", 1, 1);
    s.vim.set_register('a', "A!\u{1b}j", &mut s.host);
    s.keys("2@a");
    assert_eq!(s.buf.text, "1!\n2!\n3\n");
    s.keys("u");
    assert_eq!(s.buf.text, "1\n2\n3\n");
    // A macro that calls itself stops instead of hanging.
    s.vim.set_register('b', "x@b", &mut s.host);
    s.keys("@b");
    assert!(
        s.vim
            .take_message()
            .is_some_and(|m| m.contains("recursive"))
    );
}

#[test]
fn escape_cancels_every_kind_of_pending_command() {
    let mut s = Session::new("abc\n", 1, 1);
    for keys in [
        "d<Esc>x",
        "2d<Esc>x",
        "\"a<Esc>x",
        "g<Esc>x",
        "f<Esc>x",
        "di<Esc>x",
        "r<Esc>x",
    ] {
        let mut s2 = Session::new("abc\n", 1, 1);
        s2.keys(keys);
        assert_eq!(s2.buf.text, "bc\n", "{keys}");
    }
    s.keys("d2<Esc>");
    assert!(s.vim.pending_keys().is_empty());
}

#[test]
fn visual_operators_repeat_with_dot_on_a_region_of_the_same_size() {
    let mut s = Session::new("abcdef\nabcdef\n", 1, 1);
    s.keys("vlld");
    assert_eq!(s.buf.text, "def\nabcdef\n");
    s.keys("j.");
    assert_eq!(s.buf.text, "def\ndef\n");
}

#[test]
fn substitute_with_c_asks_for_each_match_and_answers_y_n_a_q_l() {
    let mut s = Session::new("a a a a\n", 1, 1);
    s.keys(":s/a/X/gc<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("replace with X (y/n/a/q/l/^E/^Y)?")
    );
    s.keys("yn");
    assert_eq!(s.buf.text, "X a a a\n", "y replaces, n keeps the second");
    s.keys("y");
    assert_eq!(s.buf.text, "X a X a\n");
    s.keys("q");
    assert_eq!(s.buf.text, "X a X a\n", "q stops");
    s.keys("u");
    assert_eq!(
        s.buf.text, "a a a a\n",
        "the whole substitute is one undo step"
    );

    let mut all = Session::new("a a a\na\n", 1, 1);
    all.keys(":%s/a/X/gc<CR>a");
    assert_eq!(all.buf.text, "X X X\nX\n", "a replaces every match left");

    let mut last = Session::new("a a a\n", 1, 1);
    last.keys(":s/a/X/gc<CR>nl");
    assert_eq!(last.buf.text, "a X a\n", "l replaces this one and quits");
}

#[test]
fn at_colon_repeats_the_last_command_line_and_at_at_repeats_that() {
    let mut s = Session::new("1\n2\n3\n4\n", 1, 1);
    s.keys(":d<CR>@:@@");
    assert_eq!(s.buf.text, "4\n");
}

#[test]
fn ctrl_o_in_insert_mode_runs_one_normal_command_and_returns_to_typing() {
    let mut s = Session::new("abc\n", 1, 1);
    s.keys("ix<C-o>$y<Esc>");
    assert_eq!(
        s.buf.text, "xabcy\n",
        "after `$` typing goes on past the last character"
    );
    let mut t = Session::new("abc def\n", 1, 1);
    t.keys("A!<C-o>0?<Esc>");
    assert_eq!(t.buf.text, "?abc def!\n");
}
