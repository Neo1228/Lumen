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
fn l_stops_at_the_last_line_that_fits_whole() {
    // Rows: a=1, b=3, c=1, d=2 (seven rows); a window of 6 shows d only in part.
    let mut s = session(WRAPPED, 0, 6, 10);
    s.keys("L");
    assert_eq!(line(&s), 3, "d does not fit in six rows");
    let mut s = session(WRAPPED, 0, 7, 10);
    s.keys("L");
    assert_eq!(line(&s), 4, "d fits in seven rows");
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("L");
    assert_eq!(line(&s), 5, "e fits in eight rows");
    s.keys("2L");
    assert_eq!(line(&s), 4);
}

#[test]
fn m_goes_to_the_line_at_the_middle_row() {
    let mut s = session(WRAPPED, 0, 8, 10);
    s.keys("M");
    assert_eq!(line(&s), 2, "row 4 of 8 lies inside the three-row line");
    // Text ends before the window does: only the used rows count.
    let mut s = session("a\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\nc\n", 0, 40, 10);
    s.keys("M");
    assert_eq!(
        line(&s),
        2,
        "five used rows: the middle one belongs to the second line"
    );
    // Windows starting below the top of the file.
    let mut s = session(WRAPPED, 2, 6, 10);
    s.keys("H");
    assert_eq!(line(&s), 3);
    s.keys("M");
    assert_eq!(line(&s), 4, "rows c=1 d=2 e=1 f=1: row 3 is in d");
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

#[test]
fn page_keys_without_wrapping_count_lines_and_stay_inside_the_text() {
    let text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    let mut s = session(text, 0, 5, 0);
    s.keys("<C-f>");
    assert_eq!(line(&s), 5, "rows - 1 lines");
    s.keys("<C-f><C-f>");
    assert_eq!(line(&s), 10, "stops on the last line");
    s.keys("<C-d>");
    assert_eq!(line(&s), 10);
    s.keys("<C-u>");
    assert_eq!(line(&s), 8, "half a window of five is two lines");
    s.keys("<C-b><C-b><C-b>");
    assert_eq!(line(&s), 1);
}

#[test]
fn a_line_taller_than_the_page_still_moves_one_line() {
    let long = "x".repeat(200);
    let text = format!("a\n{long}\nb\n");
    let mut s = session(&text, 0, 6, 10);
    s.keys("<C-f>");
    assert_eq!(
        line(&s),
        2,
        "the tall line is next but does not fit; move one line"
    );
    s.keys("<C-f>");
    assert_eq!(line(&s), 3);
}
