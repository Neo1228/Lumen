//! Engine behaviour the real-Vim corpus cannot record: macro recording, the clipboard seam,
//! host events, highlights, options and messages.

use super::super::{Mode, ScrollTo, VimEvent, VisualKind};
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
fn a_recorded_macro_is_a_register_pasteable_as_text() {
    let mut s = Session::new("x\n", 1, 1);
    s.keys("qwix<Esc>q\"wp");
    assert!(
        s.buf.text.contains("ix\u{1b}"),
        "register w holds the keys: {:?}",
        s.buf.text
    );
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
fn the_plus_register_reads_and_writes_the_clipboard_even_without_unnamedplus() {
    let mut s = Session::new("one\ntwo\n", 1, 1);
    s.keys("\"+yw");
    assert_eq!(s.host.clipboard.as_deref(), Some("one"));
    s.keys("j\"+P");
    assert_eq!(s.buf.text, "one\nonetwo\n");
    s.host.clipboard = None;
    s.keys("\"+p");
    assert_eq!(
        s.buf.text, "one\nonetwo\n",
        "an unreadable clipboard pastes nothing"
    );
}

#[test]
fn ex_commands_that_only_the_host_can_do_become_events() {
    let mut s = Session::new("a\n", 1, 1);
    s.keys(":w<CR>:w other.txt<CR>:w! other.txt<CR>:wq<CR>:q<CR>:q!<CR>:e next.rs<CR>:e!<CR>ZZZQ");
    assert_eq!(
        s.events,
        vec![
            VimEvent::Write {
                path: None,
                force: false
            },
            VimEvent::Write {
                path: Some("other.txt".into()),
                force: false
            },
            VimEvent::Write {
                path: Some("other.txt".into()),
                force: true
            },
            VimEvent::WriteQuit,
            VimEvent::Quit { force: false },
            VimEvent::Quit { force: true },
            VimEvent::Edit {
                path: Some("next.rs".into()),
                force: false
            },
            VimEvent::Edit {
                path: None,
                force: true
            },
            VimEvent::WriteQuit,
            VimEvent::Quit { force: true },
        ]
    );
}

#[test]
fn zz_zt_zb_ask_the_host_to_scroll() {
    let mut s = Session::new("a\n", 1, 1);
    s.keys("zzztzb");
    assert_eq!(
        s.events,
        vec![
            VimEvent::Scroll(ScrollTo::Center),
            VimEvent::Scroll(ScrollTo::Top),
            VimEvent::Scroll(ScrollTo::Bottom)
        ]
    );
}

#[test]
fn modes_labels_and_pending_keys_are_reported() {
    let mut s = Session::new("abc def\n", 1, 1);
    assert_eq!(s.vim.mode_label(), "NORMAL");
    s.keys("\"a2d");
    assert_eq!(s.vim.pending_keys(), "\"a2d");
    s.keys("<Esc>i");
    assert_eq!(s.vim.mode(), Mode::Insert);
    s.keys("<Esc>v");
    assert_eq!(s.vim.mode(), Mode::Visual(VisualKind::Char));
    assert_eq!(s.vim.mode_label(), "VISUAL");
    s.keys("<Esc>V");
    assert_eq!(s.vim.mode_label(), "VISUAL LINE");
    s.keys("<Esc><C-v>");
    assert_eq!(s.vim.mode_label(), "VISUAL BLOCK");
    s.keys("<Esc>R");
    assert_eq!(s.vim.mode_label(), "REPLACE");
    s.keys("<Esc>:");
    assert_eq!(s.vim.command_line(), Some((':', "")));
    s.keys("se<Esc>");
    assert_eq!(s.vim.command_line(), None);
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
fn selection_reports_the_painted_spans_for_every_visual_kind() {
    let mut s = Session::new("abcd\nefgh\nijkl\n", 1, 2);
    s.keys("vl");
    assert_eq!(
        s.vim.selection(&s.buf).map(|sel| sel.spans),
        Some(std::iter::once(1..3).collect())
    );
    s.keys("<Esc>jV");
    assert_eq!(
        s.vim.selection(&s.buf).map(|sel| sel.spans),
        Some(std::iter::once(5..10).collect())
    );
    s.keys("<Esc><C-v>jl");
    let spans = s.vim.selection(&s.buf).map(|sel| sel.spans);
    assert_eq!(spans, Some(vec![7..9, 12..14]));
    s.keys("<Esc>");
    assert_eq!(s.vim.selection(&s.buf), None);
}

#[test]
fn set_reports_and_rejects_options() {
    let mut s = Session::new("a\n", 1, 1);
    s.keys(":set sw=2 ts=8 noet ic<CR>");
    let o = s.vim.options();
    assert_eq!(
        (o.shiftwidth, o.tabstop, o.expandtab, o.ignore_case),
        (2, 8, false, true)
    );
    s.keys(":set sw?<CR>");
    assert_eq!(s.vim.take_message().as_deref(), Some("shiftwidth=2"));
    s.keys(":set bogus<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("E518: Unknown option: bogus")
    );
    s.keys(":set sw=99<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("E474: Invalid argument: 99")
    );
    s.keys(":nosuchcmd<CR>");
    assert!(s.vim.take_message().is_some_and(|m| m.starts_with("E492")));
}

#[test]
fn messages_report_what_a_big_command_did() {
    let mut s = Session::new("a\nb\nc\nd\ne\n", 1, 1);
    s.keys("4yy");
    assert_eq!(s.vim.take_message().as_deref(), Some("4 lines yanked"));
    s.keys("3dd");
    assert_eq!(s.vim.take_message().as_deref(), Some("3 fewer lines"));
    s.keys(":%s/x/y/<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("E486: Pattern not found: x")
    );
    s.keys("u");
    assert_eq!(s.vim.take_message().as_deref(), Some("1 change undone"));
    s.keys("u");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("Already at oldest change")
    );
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
fn clamping_keeps_the_cursor_in_range_for_hostile_input() {
    let mut s = Session::new("", 1, 1);
    s.keys("xddpPJu<C-r>.~DX<Del>gJ>><<==gUUg??ddyyp");
    assert!(s.buf.text.trim().is_empty());
    s.keys("ihello<Esc>");
    s.keys("99999999999999999999x");
    assert!(s.buf.cursor <= s.buf.text.len());
    let mut s = Session::new("é😀x\n", 1, 1);
    s.keys("lx");
    assert_eq!(s.buf.text, "éx\n", "a character is deleted whole");
    s.keys("u<C-r>u");
    assert_eq!(s.buf.text, "é😀x\n");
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
fn a_substitute_may_join_and_split_lines() {
    let mut s = Session::new("a\nb\nc\n", 1, 1);
    s.keys(":%s/\\n/,/<CR>");
    assert_eq!(s.buf.text.trim_end_matches('\n'), "a,b,c,");
    let mut t = Session::new("a b c\n", 1, 1);
    t.keys(":s/ /\\r/g<CR>");
    assert_eq!(t.buf.text, "a\nb\nc\n");
    let mut u = Session::new("one\ntwo\nthree\n", 1, 1);
    u.keys(":%s/e\\nt/_/<CR>");
    assert_eq!(u.buf.text, "on_wo\nthree\n");
}

#[test]
fn zf_makes_a_closed_fold_that_j_steps_over_and_the_host_can_read() {
    let mut s = Session::new("a\nb\nc\nd\n", 1, 1);
    s.keys("zfj");
    assert_eq!(s.buf.folds(), vec![(0, 1, true)]);
    s.keys("j");
    assert_eq!(s.cursor(), (3, 1), "j skips the closed fold");
    s.keys("kdd");
    assert_eq!(s.buf.text, "c\nd\n", "dd takes the whole fold");
    assert!(s.buf.folds().is_empty(), "the fold went with its lines");
    s.keys("zfjzo");
    assert_eq!(s.buf.folds(), vec![(0, 1, false)]);
}

#[test]
fn capital_u_restores_the_line_and_again_brings_the_changes_back() {
    let mut s = Session::new("hello world\nsecond\n", 1, 1);
    s.keys("xw");
    s.keys("x");
    assert_eq!(s.buf.text, "ello orld\nsecond\n");
    s.keys("U");
    assert_eq!(s.buf.text, "hello world\nsecond\n");
    s.keys("U");
    assert_eq!(s.buf.text, "ello orld\nsecond\n");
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

#[test]
fn gn_operates_on_the_match_and_dot_goes_to_the_next_one() {
    let mut s = Session::new("foo bar foo bar foo\n", 1, 1);
    s.keys("/foo<CR>cgnX<Esc>..");
    assert_eq!(
        s.buf.text, "X bar X bar X\n",
        "the third `.` wrapped to the first match"
    );
    let mut t = Session::new("a foo b foo\n", 1, 1);
    t.keys("/foo<CR>dgn");
    assert_eq!(t.buf.text, "a  b foo\n");
}

#[test]
fn nrformats_can_be_changed_with_set() {
    let mut s = Session::new("0x0f 007\n", 1, 1);
    s.keys(":set nf-=hex<CR><C-a>");
    assert_eq!(s.buf.text, "1x0f 007\n", "without hex only the 0 counts");
    let mut t = Session::new("a\n", 1, 1);
    t.keys(":set nf=alpha<CR><C-a>");
    assert_eq!(t.buf.text, "b\n");
    t.keys(":set nf?<CR>");
    assert_eq!(t.vim.take_message().as_deref(), Some("nrformats=alpha"));
}

#[test]
fn jumps_and_changes_walk_their_lists() {
    let mut s = Session::new("1\n2\n3\n4\n5\n", 1, 1);
    s.keys("3G5G<C-o>");
    assert_eq!(s.cursor(), (3, 1));
    s.keys("<C-o>");
    assert_eq!(s.cursor(), (1, 1));
    s.keys("<Tab>");
    assert_eq!(s.cursor(), (3, 1), "Tab is CTRL-I");
    let mut c = Session::new("a\nb\nc\nd\n", 1, 1);
    c.keys("xjjx");
    c.keys("g;");
    assert_eq!(c.cursor().0, 3, "g; goes to the last change");
    c.keys("g;");
    assert_eq!(c.cursor().0, 1, "and then the one before");
}

#[test]
fn register_gets_delete_history_and_dot_walks_it() {
    let mut s = Session::new("a\nb\nc\nd\n", 1, 1);
    s.keys("dddddd\"1p..");
    assert_eq!(s.buf.text, "d\nc\nb\na\n");
}

#[test]
fn write_and_read_work_on_ranges_and_append() {
    let mut s = Session::new("a\nb\nc\n", 1, 1);
    s.keys(":1w >> new.txt<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("E212: Can't open file for writing")
    );
    assert!(
        s.host.files.is_empty(),
        "appending to a file that does not exist needs !"
    );
    s.keys(":2,3w out.txt<CR>:1w >> out.txt<CR>");
    assert_eq!(
        s.host.files.get("out.txt").map(String::as_str),
        Some("b\nc\na\n")
    );
    s.keys(":$r out.txt<CR>");
    assert_eq!(s.buf.text, "a\nb\nc\nb\nc\na\n");
    s.keys(":r missing.txt<CR>");
    assert_eq!(
        s.vim.take_message().as_deref(),
        Some("E484: Can't open file missing.txt")
    );
}

#[test]
fn insert_keys_cover_ctrl_v_ctrl_y_and_cursor_keys_restart_the_insert() {
    let mut s = Session::new("abc\n\n", 1, 1);
    s.keys("jA<C-y><C-y><Esc>");
    assert_eq!(s.buf.text, "abc\nab\n", "CTRL-Y copies from the line above");
    let mut t = Session::new("abc\n", 1, 1);
    t.keys("i<C-v>065<C-v>u00e9<Esc>");
    assert_eq!(t.buf.text, "Aéabc\n");
    let mut u = Session::new("abc\n", 1, 1);
    u.keys("iab<Left>X<Esc>.");
    assert_eq!(u.buf.text, "aXXbabc\n");
}
