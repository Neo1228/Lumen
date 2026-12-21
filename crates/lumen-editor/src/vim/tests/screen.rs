//! `H M L` and the page keys count wrapped screen rows, not logical lines.

use super::super::ViewInfo;
use super::support::Session;

/// Rows of 1, 3, 1, 2, 1 and 1 screen rows at 10 characters per row.
const WRAPPED: &str = "a\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\nc\ndddddddddddddddddd\ne\nf\n";

fn session(text: &str, top: usize, rows: usize, wrap: usize) -> Session {
    let mut s = Session::new(text, 1, 1);
    s.host.view = Some(ViewInfo { top, rows });
    s.host.wrap = wrap;
    s
}

fn line(s: &Session) -> usize {
    s.cursor().0
}

#[test]
fn h_m_l_without_wrapping_use_the_logical_lines_on_screen() {
    let text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    let mut s = session(text, 2, 6, 0);
    s.keys("H");
    assert_eq!(line(&s), 3, "H: first line on screen");
    s.keys("L");
    assert_eq!(line(&s), 8, "L: last line on screen");
    s.keys("M");
    assert_eq!(line(&s), 5, "M: third of six");
    s.keys("2H");
    assert_eq!(line(&s), 4);
    s.keys("2L");
    assert_eq!(line(&s), 7);
    s.keys("9H");
    assert_eq!(
        line(&s),
        8,
        "a count past the window stops at its last line"
    );
}

#[test]
fn operators_take_the_screen_motions_linewise() {
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("dL");
    assert_eq!(s.buf.text, "f\n", "a..e deleted, f stays");
}

#[test]
fn page_keys_move_by_screen_rows() {
    // A page is rows - 1 = 7 rows: a(1) b(3) c(1) d(2) = 7, e would make 8.
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("<C-f>");
    assert_eq!(line(&s), 5);
    s.keys("<C-b>");
    assert_eq!(
        line(&s),
        1,
        "back over e d c b = 1+2+1+3 = 7 rows, then a does not fit"
    );
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("<PageDown>");
    assert_eq!(line(&s), 5, "PageDown is Ctrl-F");
    // Half a page is rows / 2 = 4 rows: a(1) b(3), c would make 5.
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("<C-d>");
    assert_eq!(line(&s), 3);
    s.keys("<C-u>");
    assert_eq!(line(&s), 1);
}
