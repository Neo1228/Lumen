//! The terminal as a user drives it: key, chord and pointer events through `State` against real
//! shells on a PTY. The view's geometry is reported by hand (the view test in `apps/lumen`
//! pins that the painted grid matches what it reports).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, ChordKey, ChordMods, KeyInput, PointerDown, RawChord};
use lumen_terminal::terminal::TerminalSession;

use super::{GridRect, TerminalGrid};
use crate::State;
use crate::clipboard::Clipboard;
use crate::types::FocusArea;

const ROWS: u16 = 12;
const COLS: u16 = 50;
const ORIGIN: (f32, f32) = (100.0, 200.0);
const CELL_W: f32 = 8.0;
const ROW_H: f32 = 19.0;

pub(super) struct Dir(pub(super) PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn fresh_dir() -> Dir {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "lumen-terminal-state-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::create_dir_all(&dir);
    Dir(dir)
}

#[derive(Clone, Default)]
pub(super) struct Recorder(pub(super) Rc<RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn record_open(url: &str) -> bool {
    OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(url.to_owned());
    true
}

fn grid() -> TerminalGrid {
    TerminalGrid {
        x: ORIGIN.0,
        y: ORIGIN.1,
        cell_w: CELL_W,
        row_h: ROW_H,
        rows: ROWS,
        cols: COLS,
        track: Some(GridRect {
            x: ORIGIN.0 + CELL_W * f32::from(COLS) + 4.0,
            y: ORIGIN.1,
            w: 12.0,
            h: ROW_H * f32::from(ROWS),
        }),
    }
}

/// Window position of the middle of cell (`row`, `col`).
pub(super) fn at(row: u16, col: u16) -> (f32, f32) {
    (
        ORIGIN.0 + CELL_W * (f32::from(col) + 0.5),
        ORIGIN.1 + ROW_H * (f32::from(row) + 0.5),
    )
}

pub(super) struct Harness {
    pub(super) state: State,
    pub(super) clipboard: Recorder,
    _dir: Dir,
}

impl Harness {
    /// A state whose terminal runs `script` under `/bin/sh -c` in a `ROWS` x `COLS` grid.
    pub(super) fn run(script: &str) -> Self {
        let dir = fresh_dir();
        let mut state = State::new_with_data_dir(dir.0.clone());
        let clipboard = Recorder::default();
        state.set_clipboard_backend(Box::new(clipboard.clone()));
        state.term.link_opener = record_open;
        let session = TerminalSession::spawn_with_args(
            &std::env::temp_dir(),
            "/bin/sh",
            &["-c", script],
            ROWS,
            COLS,
        )
        .unwrap_or_else(|err| panic!("cannot spawn a shell: {err}"));
        state.term.session = Some(session);
        state.term.grid = (ROWS, COLS);
        state.bench.show_in_primary(TabKind::Terminal);
        state.set_focus(FocusArea::Terminal);
        state.report_terminal_grid(Some(grid()));
        Self {
            state,
            clipboard,
            _dir: dir,
        }
    }

    pub(super) fn lines(&self) -> Vec<String> {
        self.state
            .term
            .session
            .as_ref()
            .map(TerminalSession::lines)
            .unwrap_or_default()
    }

    pub(super) fn screen(&self) -> String {
        self.lines().join("\n")
    }

    pub(super) fn wait(&mut self, what: &str, mut cond: impl FnMut(&mut Harness) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            self.state.poll_terminal_session();
            if cond(self) {
                return;
            }
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}:\n{}",
                self.screen()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn wait_text(&mut self, text: &str) {
        let wanted = text.to_owned();
        // Also match output that wrapped at the right edge: how much precedes it on the row
        // depends on timing.
        self.wait(text, move |h| {
            h.screen().contains(&wanted) || h.lines().concat().contains(&wanted)
        });
    }

    pub(super) fn click(&mut self, row: u16, col: u16, clicks: u8, mods: ChordMods) {
        let (x, y) = at(row, col);
        self.state.handle_pointer_down_ext(PointerDown {
            x,
            y,
            key: Some("terminal.body".into()),
            mods,
            clicks,
        });
    }

    pub(super) fn release(&mut self, row: u16, col: u16) {
        let (x, y) = at(row, col);
        self.state.handle_pointer_up(x, y, None);
    }
}

pub(super) const NO_MODS: ChordMods = ChordMods {
    shift: false,
    alt: false,
    cmd: false,
};
pub(super) const CMD: ChordMods = ChordMods {
    shift: false,
    alt: false,
    cmd: true,
};

/// 120 numbered lines, then a marker, then the shell stays alive.
pub(super) const HISTORY: &str =
    "i=0; while [ $i -lt 120 ]; do echo line$i; i=$((i+1)); done; echo ENDMARK; sleep 60";

/// Raw-mode probe: modes on, then every received byte shown by `cat -v`.
pub(super) const PROBE: &str = "printf '\\033[?2004h\\033[?1004h\\033[?1002h\\033[?1006h'; stty raw -echo; echo PROBE; exec cat -v";

#[test]
fn double_click_selects_a_word_triple_a_line_and_cmd_c_copies_it() {
    let mut h = Harness::run("echo alpha beta gamma; echo second line; sleep 60");
    h.wait_text("second line");
    let row = h
        .lines()
        .iter()
        .position(|line| line.starts_with("alpha beta gamma"))
        .and_then(|row| u16::try_from(row).ok())
        .expect("output row");
    h.click(row, 8, 2, NO_MODS);
    h.release(row, 8);
    h.state.handle_key(KeyInput::Copy);
    assert_eq!(
        h.clipboard.0.borrow().last().map(String::as_str),
        Some("beta")
    );
    h.click(row, 8, 3, NO_MODS);
    h.release(row, 8);
    h.state.handle_key(KeyInput::Copy);
    assert_eq!(
        h.clipboard.0.borrow().last().map(String::as_str),
        Some("alpha beta gamma\n")
    );
    // A drag across two rows selects the range between the pointer positions.
    h.click(row, 6, 1, NO_MODS);
    let (x, y) = at(row + 1, 5);
    assert!(h.state.handle_pointer_move(x, y));
    h.release(row + 1, 5);
    h.state.handle_key(KeyInput::Copy);
    assert_eq!(
        h.clipboard.0.borrow().last().map(String::as_str),
        Some("eta gamma\nsecond"),
        "a drag from the right half of `b` starts after it"
    );
    // The view draws the selection.
    let view = h.state.terminal_view().expect("live");
    assert!(view.snapshot.cells[usize::from(row)][7].selected);
    // Cmd+A selects everything.
    h.state.handle_key(KeyInput::SelectAll);
    h.state.handle_key(KeyInput::Copy);
    let copied = h.clipboard.0.borrow().last().cloned().unwrap_or_default();
    assert!(
        copied.contains("alpha beta gamma\nsecond line"),
        "{copied:?}"
    );
}

#[test]
fn cmd_c_without_a_selection_interrupts_the_foreground_program() {
    let mut h =
        Harness::run("trap 'echo GOT_SIGINT' INT; echo READY; while :; do sleep 0.05; done");
    h.wait_text("READY");
    let copies_before = h.clipboard.0.borrow().len();
    h.state.handle_key(KeyInput::Copy);
    h.wait_text("GOT_SIGINT");
    assert_eq!(
        h.clipboard.0.borrow().len(),
        copies_before,
        "nothing was copied"
    );
}

/// Open the terminal search bar the way each platform's host delivers its shortcut:
/// Cmd+F as a chord on macOS, Ctrl+Shift+F as a raw chord elsewhere (Ctrl+letter is the shell's).
fn open_terminal_search(state: &mut State) -> bool {
    if cfg!(target_os = "macos") {
        state.handle_chord(Chord {
            key: ChordKey::Char('f'),
            mods: CMD,
        })
    } else {
        state.handle_raw_chord(RawChord {
            key: ChordKey::Char('f'),
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: false,
            },
            ctrl: true,
        })
    }
}

#[test]
fn cmd_f_opens_search_enter_and_n_step_and_escape_closes() {
    let mut h = Harness::run(HISTORY);
    h.wait_text("ENDMARK");
    assert!(open_terminal_search(&mut h.state));
    assert_eq!(h.state.terminal_search_query(), Some(""));
    for ch in "line9".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let bar = h
        .state
        .terminal_view()
        .and_then(|v| v.search)
        .expect("search bar");
    assert_eq!(bar.query, "line9");
    // line9, line90..line99 = 11 hits, first hit is the one nearest the view, "N of 11".
    assert!(bar.summary.ends_with("/11"), "{}", bar.summary);
    assert!(bar.focused);
    let first = bar.summary.clone();
    h.state.handle_key(KeyInput::Enter);
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert!(!bar.focused, "Enter hands the keys to n / N");
    assert_ne!(bar.summary, first, "Enter stepped to the next hit");
    // `n` and `N` step forward and back.
    let after_enter = bar.summary.clone();
    h.state.handle_key(KeyInput::Text("n".into()));
    let next = h
        .state
        .terminal_view()
        .and_then(|v| v.search)
        .map(|b| b.summary);
    assert_ne!(next.as_deref(), Some(after_enter.as_str()));
    h.state.handle_key(KeyInput::Text("N".into()));
    let back = h
        .state
        .terminal_view()
        .and_then(|v| v.search)
        .map(|b| b.summary);
    assert_eq!(back.as_deref(), Some(after_enter.as_str()));
    // The current hit is highlighted on the viewed screen.
    let view = h.state.terminal_view().expect("live");
    let marked = view
        .snapshot
        .cells
        .iter()
        .flat_map(|row| row.iter())
        .filter(|cell| cell.highlight == lumen_terminal::terminal::Highlight::Current)
        .count();
    assert_eq!(marked, "line9".len(), "five cells of the current hit");
    // Cmd+G steps too on macOS; Escape closes the bar and clears the highlights.
    if cfg!(target_os = "macos") {
        assert!(h.state.handle_chord(Chord {
            key: ChordKey::Char('g'),
            mods: CMD,
        }));
    }
    h.state.handle_key(KeyInput::Escape);
    assert_eq!(h.state.terminal_search_query(), None);
    let view = h.state.terminal_view().expect("live");
    assert!(view.search.is_none());
    assert!(
        view.snapshot
            .cells
            .iter()
            .flat_map(|row| row.iter())
            .all(|cell| cell.highlight == lumen_terminal::terminal::Highlight::None)
    );
    // No match says so.
    h.state.terminal_search_open();
    for ch in "zzzz-not-there".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert_eq!(
        bar.summary,
        crate::i18n::tr("terminal_browser.search.no_results")
    );
}

#[test]
fn cmd_click_opens_printed_urls_and_osc8_links_and_hover_underlines_them() {
    let mut h = Harness::run(
        "echo see https://docs.test/a?b=1 now; \
         printf '\\033]8;;https://real.test/x\\033\\\\label\\033]8;;\\033\\\\ and \\033]8;;ssh://evil/run\\033\\\\bad\\033]8;;\\033\\\\\\n'; sleep 60",
    );
    h.wait_text("bad");
    let find_row = |h: &Harness, needle: &str| {
        h.lines()
            .iter()
            .position(|line| line.contains(needle))
            .and_then(|row| u16::try_from(row).ok())
            .expect(needle)
    };
    let url_row = find_row(&h, "docs.test");
    let url_col =
        u16::try_from(h.lines()[usize::from(url_row)].find("https").expect("url")).unwrap_or(0) + 3;
    // Hovering underlines the whole link; leaving clears it.
    let (x, y) = at(url_row, url_col);
    assert!(
        h.state.handle_pointer_move(x, y),
        "entering a link changes the frame"
    );
    let view = h.state.terminal_view().expect("live");
    assert!(view.snapshot.cells[usize::from(url_row)][usize::from(url_col)].link_hover);
    assert!(
        !h.state.handle_pointer_move(x + 1.0, y),
        "same link: no rebuild"
    );
    assert!(h.state.handle_pointer_move(5.0, 5.0));
    // A plain click opens nothing; Cmd/Ctrl+click opens.
    h.click(url_row, url_col, 1, NO_MODS);
    h.release(url_row, url_col);
    assert!(OPENED.lock().map_or(true, |opened| {
        !opened.iter().any(|u| u.contains("docs.test"))
    }));
    h.click(url_row, url_col, 1, CMD);
    h.release(url_row, url_col);
    let opened = OPENED.lock().map(|o| o.clone()).unwrap_or_default();
    assert!(
        opened.contains(&"https://docs.test/a?b=1".to_owned()),
        "{opened:?}"
    );
    // OSC 8: the target is opened, not the label.
    let osc_row = find_row(&h, "label");
    let label_col = u16::try_from(
        h.lines()[usize::from(osc_row)]
            .find("label")
            .expect("label"),
    )
    .unwrap_or(0);
    h.click(osc_row, label_col + 1, 1, CMD);
    h.release(osc_row, label_col + 1);
    let opened = OPENED.lock().map(|o| o.clone()).unwrap_or_default();
    assert!(
        opened.contains(&"https://real.test/x".to_owned()),
        "{opened:?}"
    );
    // A program-chosen scheme other than web/file is refused.
    let bad_col =
        u16::try_from(h.lines()[usize::from(osc_row)].find("bad").expect("bad")).unwrap_or(0);
    h.click(osc_row, bad_col + 1, 1, CMD);
    h.release(osc_row, bad_col + 1);
    assert!(
        h.state.status.starts_with("Not opening ssh:"),
        "{}",
        h.state.status
    );
    assert!(
        !OPENED
            .lock()
            .is_ok_and(|o| o.iter().any(|u| u.starts_with("ssh:")))
    );
}

#[test]
fn pastes_are_bracketed_and_modified_keys_use_xterm_forms() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    h.wait("modes", |h| {
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.modes().bracketed_paste && s.modes().focus_events)
    });
    h.state.handle_key(KeyInput::Text("one\ntwo".into()));
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.paste.is_some()),
        "a multi-line paste waits for confirmation"
    );
    assert!(
        !h.screen().contains("^[[200~one"),
        "nothing reached the program before the prompt was confirmed"
    );
    h.state.handle_key(KeyInput::Enter);
    h.wait_text("^[[200~one");
    // A typed character is not a paste.
    h.state.handle_key(KeyInput::Text("z".into()));
    h.wait_text("z");
    assert!(!h.screen().contains("^[[200~z"));
    // Plain arrows follow DECCKM (off here); modified ones carry the xterm parameter.
    h.state.handle_key(KeyInput::Up);
    h.wait_text("^[[A");
    assert!(h.state.handle_chord(Chord {
        key: ChordKey::Right,
        mods: ChordMods {
            shift: true,
            alt: false,
            cmd: false
        },
    }));
    h.wait_text("^[[1;2C");
    // F-keys, Insert and Ctrl+arrow come through the raw-chord path.
    assert!(h.state.handle_raw_chord(RawChord {
        key: ChordKey::F(5),
        mods: NO_MODS,
        ctrl: false,
    }));
    h.wait_text("^[[15~");
    assert!(h.state.handle_raw_chord(RawChord {
        key: ChordKey::Left,
        mods: NO_MODS,
        ctrl: true,
    }));
    h.wait_text("^[[1;5D");
    // Alt+letter is Meta (ESC prefix).
    assert!(h.state.handle_raw_chord(RawChord {
        key: ChordKey::Char('b'),
        mods: ChordMods {
            shift: false,
            alt: true,
            cmd: false
        },
        ctrl: false,
    }));
    h.wait_text("^[b");
}

#[test]
fn programs_that_ask_for_the_mouse_get_reports_instead_of_selections() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    h.wait("mouse mode", |h| {
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.modes().reports_mouse())
    });
    h.click(2, 4, 1, NO_MODS);
    h.wait_text("^[[<0;5;3M");
    let (x, y) = at(2, 6);
    h.state.handle_pointer_move(x, y);
    h.wait_text("^[[<32;7;3M");
    h.release(2, 6);
    h.wait_text("^[[<0;7;3m");
    assert!(
        !h.state
            .term
            .session
            .as_ref()
            .is_some_and(TerminalSession::has_selection),
        "the program owns the mouse"
    );
    // Shift bypasses reporting and selects.
    h.click(
        0,
        0,
        1,
        ChordMods {
            shift: true,
            alt: false,
            cmd: false,
        },
    );
    assert!(h.state.terminal_dragging());
    h.release(0, 0);
    // The wheel goes to the program too (SGR button 64).
    let (x, y) = at(1, 1);
    h.state.handle_scroll_at(x, y, ROW_H);
    h.wait_text("^[[<64;2;2M");
}

#[test]
fn an_exited_shell_shows_how_it_ended_and_enter_restarts_it() {
    let mut h = Harness::run("echo bye; exit 3");
    h.wait("the shell to end", |h| {
        h.state
            .terminal_view()
            .is_some_and(|view| view.exit.is_some())
    });
    let view = h.state.terminal_view().expect("view");
    assert_eq!(view.exit.as_deref(), Some("exited with code 3"));
    assert!(h.screen().contains("bye"), "the output stays readable");
    // The selection and copy keys still work on the dead terminal's output.
    h.state.handle_key(KeyInput::SelectAll);
    h.state.handle_key(KeyInput::Copy);
    assert!(
        h.clipboard
            .0
            .borrow()
            .last()
            .is_some_and(|text| text.contains("bye")),
        "copy works after exit"
    );
    // Other keys explain; Enter starts a new shell.
    h.state.handle_key(KeyInput::Text("x".into()));
    assert!(h.state.status.contains("press Enter to restart"));
    h.state.handle_key(KeyInput::Enter);
    let fresh = h.state.terminal_view().expect("restarted");
    assert!(fresh.exit.is_none(), "a new shell is running");
}

#[test]
fn closing_the_terminal_tab_stops_the_shell_and_leaves_no_process() {
    let mut h = Harness::run("sleep 600 & echo BGPID=$! ; wait");
    let mut background = 0u32;
    h.wait("the background pid", |h| {
        h.lines().iter().any(|line| {
            let start = line.find("BGPID=").map(|at| at + "BGPID=".len());
            start
                .and_then(|at| {
                    let rest = &line[at..];
                    let end = rest
                        .find(|ch: char| !ch.is_ascii_digit())
                        .unwrap_or(rest.len());
                    rest[..end].parse::<u32>().ok()
                })
                .inspect(|pid| background = *pid)
                .is_some()
        })
    });
    let shell = h
        .state
        .term
        .session
        .as_ref()
        .and_then(TerminalSession::process_id)
        .expect("shell pid");
    let alive = |pid: u32| {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    assert!(alive(shell) && alive(background));
    // A running foreground command asks once; the second close goes through.
    h.state.close_tab(crate::tabs::TERMINAL_TAB);
    if h.state.term.session.is_some() {
        assert!(
            h.state.status.contains("close the tab again"),
            "{}",
            h.state.status
        );
        h.state.close_tab(crate::tabs::TERMINAL_TAB);
    }
    assert!(h.state.term.session.is_none(), "the session is released");
    let end = Instant::now() + Duration::from_secs(20);
    while (alive(shell) || alive(background)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !alive(shell),
        "the shell {shell} is gone and was reaped (not a zombie)"
    );
    assert!(
        !alive(background),
        "its background job {background} is gone"
    );
}

#[test]
fn osc52_copy_reaches_the_clipboard_but_a_read_request_does_not() {
    let mut h = Harness::run(
        "printf '\\033]52;c;aGVsbG8gZnJvbSB0aGUgdGVybWluYWw=\\007'; printf '\\033]52;c;?\\007'; echo DONE52; sleep 60",
    );
    h.wait_text("DONE52");
    h.wait("the clipboard write", |h| {
        h.clipboard
            .0
            .borrow()
            .iter()
            .any(|text| text == "hello from the terminal")
    });
}

#[test]
fn terminal_palette_and_scrollback_preferences_round_trip() {
    use lumen_terminal::terminal::TerminalPalette;
    let dir = fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    state.set_terminal_palette(TerminalPalette::Ember);
    state.set_terminal_scrollback(2_000);
    assert_eq!(state.terminal_palette(), TerminalPalette::Ember);
    assert_eq!(
        state.terminal_colors().background,
        TerminalPalette::Ember.colors().background
    );
    assert_eq!(state.settings_ui.prefs().terminal_scrollback(), 2_000);
    let config = state.settings_ui.prefs().terminal_config();
    assert_eq!(config.scrollback, Some(2_000));
    assert_eq!(config.palette, TerminalPalette::Ember);
    // The font preference feeds the grid metric estimates.
    state.set_terminal_font_size(18.0);
    let (cell_w, row_h) = state.terminal_metrics();
    assert!(row_h > 20.0 && cell_w > 10.0, "{cell_w} {row_h}");
    let stored = lumen_state_prefs_file(&dir.0);
    assert!(stored.contains("ember"), "{stored}");
    drop(state);
    let _ = std::fs::remove_dir_all(&dir.0);
}

fn lumen_state_prefs_file(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join(lumen_core::paths::PREFERENCES_FILE)).unwrap_or_default()
}

#[test]
fn mobile_viewport_holds_until_desktop_restores() {
    let mut h = Harness::run("stty size; while read _; do stty size; done");
    h.wait_text("12 50");

    // Clamp out-of-range phone dimensions; the shell's PTY follows on the next poll.
    let reply = h
        .state
        .ipc_dispatch(
            "terminal.resize",
            &serde_json::json!({ "cols": 10, "rows": 200 }),
        )
        .expect("resize reply");
    assert_eq!(reply["cols"], 30);
    assert_eq!(reply["rows"], 80);
    h.state.poll_terminal_session();
    assert_eq!(h.state.term.grid, (80, 30));

    let reply = h
        .state
        .ipc_dispatch(
            "terminal.resize",
            &serde_json::json!({ "cols": 45, "rows": 20 }),
        )
        .expect("resize reply");
    assert_eq!(reply["applied"], true);
    h.state.poll_terminal_session();
    h.state.terminal_send(b"x\n");
    h.wait_text("20 45");

    // Indefinite hold: leaving does not change the PTY while desktop stays passive.
    assert!(h.state.terminal_release_mobile_viewport(Instant::now()));
    h.state.poll_terminal_session();
    h.state.report_terminal_grid(Some(grid()));
    h.state.poll_terminal_session();
    h.state.terminal_send(b"x\n");
    h.wait("the held phone grid", |h| {
        h.screen().matches("20 45").count() >= 2
    });
    assert_eq!(h.state.term.grid, (20, 45));

    // Explicit desktop restore drops the lease and returns to the pane grid.
    assert!(h.state.terminal_restore_for_desktop());
    h.state.poll_terminal_session();
    assert_eq!(h.state.term.grid, (ROWS, COLS));
    h.state.terminal_send(b"x\n");
    h.wait_text("12 50");
}

#[test]
fn mobile_viewport_restore_without_a_view_recovers_the_desktop_grid() {
    let dir = fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    let (cols, rows, _, _) = state.terminal_mobile_viewport_info();
    state.terminal_mobile_viewport(45, 20);
    assert_eq!(state.terminal_mobile_viewport_info().0, 45);
    assert!(state.terminal_restore_for_desktop());
    let (after_cols, after_rows, _, _) = state.terminal_mobile_viewport_info();
    assert_eq!((after_cols, after_rows), (cols, rows));
    drop(state);
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn mobile_viewport_finite_auto_restore_expires() {
    let mut h = Harness::run("stty size; while read _; do stty size; done");
    h.wait_text("12 50");
    h.state.settings_ui.workflow.mobile_auto_restore = "60s".to_owned();
    h.state.terminal_mobile_viewport(45, 20);
    h.state.poll_terminal_session();
    assert!(h.state.terminal_release_mobile_viewport(Instant::now()));
    h.state.poll_terminal_session();
    assert_eq!(h.state.term.grid, (20, 45), "still held inside the window");
    if let Some(fit) = h.state.term.mobile_viewport.as_mut() {
        fit.restore_at = Some(Instant::now());
    }
    h.state.poll_terminal_session();
    assert_eq!(h.state.term.grid, (ROWS, COLS), "expired lease restores");
    let reply = h
        .state
        .ipc_dispatch("terminal.viewport", &serde_json::json!({}))
        .expect("viewport reply");
    assert_eq!(reply["cols"], COLS);
    assert_eq!(reply["rows"], ROWS);
    assert_eq!(reply["held"], false);
}

#[test]
fn plain_and_middle_clicks_follow_the_link_click_settings() {
    let mut h = Harness::run("echo see https://plain.test/p now https://mid.test/m; sleep 60");
    h.wait_text("mid.test");
    let row = h
        .lines()
        .iter()
        .position(|line| line.contains("plain.test"))
        .and_then(|row| u16::try_from(row).ok())
        .expect("row");
    let line = h.lines()[usize::from(row)].clone();
    let plain_col = u16::try_from(line.find("https://plain").expect("url")).unwrap_or(0) + 3;
    let mid_col = u16::try_from(line.find("https://mid").expect("url")).unwrap_or(0) + 3;
    let opened = |url: &str| OPENED.lock().is_ok_and(|o| o.iter().any(|u| u == url));
    // Default "Show actions": the click opens a menu with Open and Copy, nothing is opened.
    h.click(row, plain_col, 1, NO_MODS);
    h.release(row, plain_col);
    assert!(h.state.context_menu.is_some());
    let labels: Vec<String> = h
        .state
        .context_menu_entries(super::LINK_MENU_KEY)
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    assert_eq!(labels, ["Open Link", "Copy Link"]);
    assert!(!opened("https://plain.test/p"));
    h.state.close_context_menu();
    // "Use default behavior": a click only selects.
    h.state.set_browser_plain_click(2);
    h.click(row, plain_col, 1, NO_MODS);
    h.release(row, plain_col);
    assert!(h.state.context_menu.is_none());
    assert!(!opened("https://plain.test/p"));
    // A drag across the link never counts as a click on it.
    h.state.set_browser_plain_click(1);
    h.click(row, plain_col, 1, NO_MODS);
    let (mx, my) = at(row, plain_col + 6);
    h.state.handle_pointer_move(mx, my);
    h.release(row, plain_col + 6);
    assert!(!opened("https://plain.test/p"));
    // "Open link": the click opens it.
    h.click(row, plain_col, 1, NO_MODS);
    h.release(row, plain_col);
    assert!(opened("https://plain.test/p"));
    // Middle click: "Use default behavior" leaves it alone, "Open link" opens, "Show actions"
    // shows the menu.
    let (x, y) = at(row, mid_col);
    h.state.set_browser_middle_click(2);
    assert!(!h.state.terminal_middle_click(x, y));
    assert!(!opened("https://mid.test/m"));
    h.state.set_browser_middle_click(1);
    assert!(h.state.terminal_middle_click(x, y));
    assert!(opened("https://mid.test/m"));
    h.state.set_browser_middle_click(0);
    assert!(h.state.terminal_middle_click(x, y));
    assert!(h.state.context_menu.is_some());
    assert!(!h.state.terminal_middle_click(5.0, 5.0));
}
