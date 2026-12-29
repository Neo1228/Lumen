//! Pointer input over the terminal grid: wheel scrolling, the scrollbar, selection by drag /
//! double / triple click, Cmd+click on links and mouse reports for programs that ask for them.
//!
//! The view reports the grid it drew ([`State::report_terminal_grid`]); everything here maps
//! window coordinates to cells through that geometry.

use std::path::Path;

use lumen_input::ChordMods;
use lumen_terminal::terminal::{
    Mods, MouseAction, MouseButton, MouseEvent, SelectKind, TerminalLink, TerminalSession,
    WheelEffect,
};

use super::view::TerminalGrid;
use crate::State;
use crate::status::StatusMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drag {
    /// Extending a selection.
    Select,
    /// Dragging the scrollbar thumb.
    Scrollbar,
    /// The program owns the mouse and gets motion reports.
    Report,
}

#[derive(Default)]
pub(crate) struct TerminalPointer {
    pub(super) drag: Option<Drag>,
    /// Last cell the pointer was over (`row`, `col`), to skip identical moves.
    last_cell: Option<(i32, u16)>,
    /// Wheel travel not yet worth a whole row.
    wheel_px: f32,
    /// Rows to scroll per tick while a selection is dragged past the top (+) or bottom (-).
    pub(super) autoscroll: i32,
    /// Where the last press landed in window coordinates (selection extends from there).
    last_press: Option<(f32, f32)>,
    /// Link under a plain single press and where it landed: a release at the same spot is a
    /// click on the link (Settings > Browser > Plain click).
    press_link: Option<(String, (f32, f32))>,
}

/// A pointer position as a cell: `row` may be outside the screen while dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CellHit {
    pub(super) row: i32,
    pub(super) col: u16,
    pub(super) right_half: bool,
}

pub(super) fn grid_cell(grid: &TerminalGrid, x: f32, y: f32) -> CellHit {
    let col = ((x - grid.x) / grid.cell_w).floor();
    let frac = ((x - grid.x) / grid.cell_w) - col;
    let max_col = f32::from(grid.cols.saturating_sub(1));
    CellHit {
        row: ((y - grid.y) / grid.row_h).floor() as i32,
        col: col.clamp(0.0, max_col) as u16,
        right_half: frac >= 0.5,
    }
}

fn mods_of(mods: ChordMods) -> Mods {
    Mods {
        shift: mods.shift,
        alt: mods.alt,
        ctrl: false,
    }
}

impl State {
    pub(crate) fn terminal_dragging(&self) -> bool {
        self.terms.term.pointer.drag.is_some()
    }

    fn terminal_grid_if_live(&self) -> Option<TerminalGrid> {
        self.terms.term.session.as_ref()?;
        self.reported_terminal_grid()
    }

    /// Scroll the history so the scrollbar thumb centres on window `y`.
    fn terminal_scrollbar_to(&mut self, grid: &TerminalGrid, y: f32) -> bool {
        let (Some(track), Some(session)) = (grid.track, self.terms.term.session.as_mut()) else {
            return false;
        };
        let history = session.history_len();
        let fraction = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
        let top_row = (fraction * (history + usize::from(grid.rows)) as f32) as usize;
        let target = history.saturating_sub(top_row.min(history));
        let delta =
            i64::try_from(target).unwrap_or(0) - i64::try_from(session.view_offset()).unwrap_or(0);
        session.scroll_view(i32::try_from(delta).unwrap_or(0));
        self.terms.term.hover = None;
        delta != 0
    }

    /// A primary-button press. True when it landed on the terminal and was handled there.
    pub(crate) fn terminal_pointer_down(
        &mut self,
        x: f32,
        y: f32,
        mods: ChordMods,
        clicks: u8,
    ) -> bool {
        self.sync_terminal_pane();
        let Some(grid) = self.terminal_grid_if_live() else {
            return false;
        };
        if grid.track.is_some_and(|track| track.contains(x, y)) {
            self.terms.term.pointer.drag = Some(Drag::Scrollbar);
            self.terminal_scrollbar_to(&grid, y);
            return true;
        }
        if !grid.area().contains(x, y) {
            return false;
        }
        let hit = grid_cell(&grid, x, y);
        let row = u16::try_from(hit.row).unwrap_or(0);
        self.terms.term.pointer.last_press = Some((x, y));
        self.terms.term.pointer.last_cell = Some((hit.row, hit.col));
        if mods.cmd
            && let Some(link) = self
                .terms
                .term
                .session
                .as_ref()
                .and_then(|s| s.link_at(row, hit.col))
        {
            self.terminal_open_link_with(&link.target, mods.shift);
            return true;
        }
        self.terms.term.pointer.press_link = if clicks == 1 {
            self.terms
                .term
                .session
                .as_ref()
                .and_then(|s| s.link_at(row, hit.col))
                .map(|link| (link.target, (x, y)))
        } else {
            None
        };
        let Some(session) = self.terms.term.session.as_ref() else {
            return false;
        };
        if session.modes().reports_mouse() && !mods.shift {
            session.report_mouse(MouseEvent {
                button: MouseButton::Left,
                action: MouseAction::Press,
                row,
                col: hit.col,
                mods: mods_of(mods),
            });
            self.terms.term.pointer.drag = Some(Drag::Report);
            return true;
        }
        if mods.shift && session.has_selection() {
            session.select_update(hit.row, hit.col, hit.right_half);
        } else {
            let kind = match clicks {
                2 => SelectKind::Word,
                3 => SelectKind::Line,
                _ if mods.alt => SelectKind::Block,
                _ => SelectKind::Simple,
            };
            session.select_start(row, hit.col, hit.right_half, kind);
        }
        self.terms.term.pointer.drag = Some(Drag::Select);
        self.terms.term.hover = None;
        true
    }

    /// Pointer motion: drags, hover underline of links, motion reports. True when the frame
    /// changes.
    pub(crate) fn terminal_pointer_move(&mut self, x: f32, y: f32) -> bool {
        let Some(grid) = self.terminal_grid_if_live() else {
            return false;
        };
        let hit = grid_cell(&grid, x, y);
        match self.terms.term.pointer.drag {
            Some(Drag::Scrollbar) => return self.terminal_scrollbar_to(&grid, y),
            Some(Drag::Select) => {
                self.terms.term.pointer.last_press = Some((x, y));
                let rows = i32::from(grid.rows);
                self.terms.term.pointer.autoscroll = if hit.row < 0 {
                    1
                } else if hit.row >= rows {
                    -1
                } else {
                    0
                };
                if let Some(session) = self.terms.term.session.as_ref() {
                    session.select_update(hit.row, hit.col, hit.right_half);
                }
                return true;
            }
            Some(Drag::Report) => {
                let cell = (hit.row.clamp(0, i32::from(grid.rows) - 1), hit.col);
                if self.terms.term.pointer.last_cell == Some(cell) {
                    return false;
                }
                self.terms.term.pointer.last_cell = Some(cell);
                if let Some(session) = self.terms.term.session.as_ref() {
                    session.report_mouse(MouseEvent {
                        button: MouseButton::Left,
                        action: MouseAction::Motion,
                        row: u16::try_from(cell.0).unwrap_or(0),
                        col: cell.1,
                        mods: Mods::NONE,
                    });
                }
                return false;
            }
            None => {}
        }
        let inside = grid.area().contains(x, y);
        if inside
            && self.pane_prefs().terminal_focus_follows_mouse
            && !self.terminal_input_active()
            && self.terms.term.pointer.drag.is_none()
        {
            self.set_focus(crate::types::FocusArea::Terminal);
        }
        let cell = inside.then_some((hit.row, hit.col));
        if self.terms.term.pointer.last_cell == cell {
            return false;
        }
        self.terms.term.pointer.last_cell = cell;
        let Some((row, col)) = cell else {
            return self.terms.term.hover.take().is_some();
        };
        let row = u16::try_from(row).unwrap_or(0);
        let Some(session) = self.terms.term.session.as_ref() else {
            return false;
        };
        if session.report_mouse(MouseEvent {
            button: MouseButton::None,
            action: MouseAction::Motion,
            row,
            col,
            mods: Mods::NONE,
        }) {
            // A program tracking bare motion draws its own hover feedback.
            return self.terms.term.hover.take().is_some();
        }
        let link: Option<TerminalLink> = session.link_at(row, col);
        let changed = self.terms.term.hover != link;
        self.terms.term.hover = link;
        changed
    }

    /// Button release: ends a drag; a program that owns the mouse gets the release.
    pub(crate) fn terminal_pointer_up(&mut self, x: f32, y: f32) {
        let Some(drag) = self.terms.term.pointer.drag.take() else {
            return;
        };
        self.terms.term.pointer.autoscroll = 0;
        if drag == Drag::Select && self.app.settings_ui.prefs.terminal_copy_on_select() {
            let selected = self
                .terms
                .term
                .session
                .as_ref()
                .and_then(TerminalSession::selected_text);
            if let Some(text) = selected.filter(|text| !text.is_empty()) {
                let text = self.terminal_copy_payload(text);
                let count = text.chars().count();
                if self.clipboard_set(&text) {
                    self.status = StatusMessage::success(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.copied_count_characters",
                        &[(
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        )],
                    ));
                }
            }
        }
        if drag == Drag::Select {
            self.terminal_plain_click_link(x, y);
        }
        if drag != Drag::Report {
            return;
        }
        let (Some(grid), Some(session)) = (
            self.reported_terminal_grid(),
            self.terms.term.session.as_ref(),
        ) else {
            return;
        };
        let hit = grid_cell(&grid, x, y);
        session.report_mouse(MouseEvent {
            button: MouseButton::Left,
            action: MouseAction::Release,
            row: u16::try_from(hit.row.clamp(0, i32::from(grid.rows) - 1)).unwrap_or(0),
            col: hit.col,
            mods: Mods::NONE,
        });
    }

    /// Wheel at (`x`, `y`) with `delta` logical px (positive reveals older output). True when
    /// the pointer is over the terminal, which then owns the wheel.
    pub(crate) fn terminal_wheel(&mut self, x: f32, y: f32, delta: f32) -> bool {
        self.sync_terminal_pane();
        let Some(grid) = self.terminal_grid_if_live() else {
            return false;
        };
        if !grid.area().contains(x, y) && !grid.track.is_some_and(|track| track.contains(x, y)) {
            return false;
        }
        // Full-screen programs get the TUI multiplier, scrollback the normal one.
        let full_screen = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session| session.modes().alt_screen);
        let prefs = self.pane_prefs();
        let speed = if full_screen {
            prefs.terminal_scroll_tui_x100
        } else {
            prefs.terminal_scroll_normal_x100
        };
        let pointer = &mut self.terms.term.pointer;
        pointer.wheel_px += delta * f32::from(speed) / 100.0;
        let rows = (pointer.wheel_px / grid.row_h).trunc();
        if rows == 0.0 {
            return true;
        }
        pointer.wheel_px -= rows * grid.row_h;
        let hit = grid_cell(&grid, x, y);
        let row = u16::try_from(hit.row.clamp(0, i32::from(grid.rows) - 1)).unwrap_or(0);
        if let Some(session) = self.terms.term.session.as_mut()
            && session.wheel(rows as i32, row, hit.col, Mods::NONE) != WheelEffect::None
        {
            self.terms.term.hover = None;
            self.mark_dirty();
        }
        true
    }

    /// Scroll a selection that is being dragged past the edge by one row per tick.
    pub(super) fn terminal_autoscroll_tick(&mut self) -> bool {
        let step = self.terms.term.pointer.autoscroll;
        if step == 0 || self.terms.term.pointer.drag != Some(Drag::Select) {
            return false;
        }
        let (Some(grid), Some(session)) = (
            self.reported_terminal_grid(),
            self.terms.term.session.as_mut(),
        ) else {
            return false;
        };
        session.scroll_view(step);
        let edge_row = if step > 0 {
            0
        } else {
            i32::from(grid.rows) - 1
        };
        let (x, _) = self
            .terms
            .term
            .pointer
            .last_press
            .unwrap_or((grid.x, grid.y));
        let hit = grid_cell(&grid, x.max(grid.x), grid.y);
        session.select_update(edge_row, hit.col, hit.right_half);
        true
    }

    /// A release where a plain press landed on a link, without a drag: do what the Plain click
    /// setting says (actions menu, open the link, or nothing beyond the selection).
    fn terminal_plain_click_link(&mut self, x: f32, y: f32) {
        let Some((target, (px, py))) = self.terms.term.pointer.press_link.take() else {
            return;
        };
        if (x - px).abs() > 3.0 || (y - py).abs() > 3.0 {
            return;
        }
        match self.pane_prefs().browser_plain_click {
            0 => self.terminal_open_link_menu(x, y, target),
            1 => self.terminal_open_link_with(&target, false),
            _ => {}
        }
    }

    /// A middle click on a web link in the terminal (Settings > Browser > Middle click). True
    /// when it was handled; other middle clicks fall through to the tab handling.
    pub fn terminal_middle_click(&mut self, x: f32, y: f32) -> bool {
        let setting = self.pane_prefs().browser_middle_click;
        if setting >= 2 {
            return false;
        }
        self.sync_terminal_pane();
        let Some(grid) = self.terminal_grid_if_live() else {
            return false;
        };
        if !grid.area().contains(x, y) {
            return false;
        }
        let hit = grid_cell(&grid, x, y);
        let (Ok(row), Some(session)) = (u16::try_from(hit.row), self.terms.term.session.as_ref())
        else {
            return false;
        };
        if session.modes().reports_mouse() {
            return false;
        }
        let Some(target) = session.link_at(row, hit.col).map(|link| link.target) else {
            return false;
        };
        let lower = target.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            return false;
        }
        if setting == 0 {
            self.terminal_open_link_menu(x, y, target);
        } else {
            self.terminal_open_link_with(&target, false);
        }
        true
    }

    /// Open a clicked link: web links in the browser, `file://` in the Lumen viewer. Other
    /// schemes (a program can write any OSC 8 target) are refused.
    pub(crate) fn terminal_open_link(&mut self, target: &str) {
        self.terminal_open_link_with(target, false);
    }

    /// [`Self::terminal_open_link`] for a click made with Shift held (`shift_held`).
    pub(crate) fn terminal_open_link_with(&mut self, target: &str, shift_held: bool) {
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            // `localhost` printed by a remote shell means that machine, not this one.
            let origin = self
                .terminal_remote()
                .map(|remote| crate::remote_hosts::HostKey::of_terminal(&remote));
            self.set_remote_link_origin(origin);
            let opened = self.open_web_link(target, self.terms.term.link_opener, shift_held);
            if self.preview.browser_ui.link_ask.is_some() {
                // The "Ask each time" dialog is open; its answer reports the result.
                return;
            }
            self.status = StatusMessage::from(if opened {
                crate::i18n::tr_args(
                    "state.msg.opened_target",
                    &[(
                        "target",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&target)),
                    )],
                )
            } else {
                crate::i18n::tr_args(
                    "state.msg.could_not_open_target",
                    &[(
                        "target",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&target)),
                    )],
                )
            });
        } else if self.terminal_remote().is_some()
            && (target.starts_with("file://") || looks_like_path_line(target))
        {
            // The path names a file on the other machine; a local one would be a different file.
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.not_opening_a_file_link_to_another_host",
            ));
        } else if let Some(path) = target.strip_prefix("file://") {
            // `file://host/path` and `file:///path`: only local paths are opened.
            let path = path.strip_prefix("localhost").unwrap_or(path);
            if path.starts_with('/') {
                self.open_file(crate::util::local_url_path(&percent_decode(path)));
            } else {
                self.status = StatusMessage::error(crate::i18n::tr(
                    "state.msg.not_opening_a_file_link_to_another_host",
                ));
            }
        } else if looks_like_path_line(target) {
            let resolved = self.resolve_terminal_path(target);
            self.open_file(&resolved);
        } else {
            let scheme = target.split(':').next().unwrap_or("");
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.not_opening_scheme_links_from_a_terminal",
                &[(
                    "scheme",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&scheme)),
                )],
            ));
        }
    }

    /// Resolve a printed `path:line` relative to the shell's working directory when it is not
    /// absolute, so clicking a compiler diagnostic opens the file the command saw.
    fn resolve_terminal_path(&self, target: &str) -> String {
        let parts: Vec<&str> = target.rsplitn(3, ':').collect();
        let (path, suffix) = match parts.as_slice() {
            [last, middle, rest] if is_digits(last) && is_digits(middle) => {
                (*rest, format!(":{middle}:{last}"))
            }
            [last, rest] if is_digits(last) => (*rest, format!(":{last}")),
            _ => return target.to_owned(),
        };
        if Path::new(path).is_absolute() {
            return target.to_owned();
        }
        let Some(cwd) = self.terminal_cwd() else {
            return target.to_owned();
        };
        let joined = cwd.join(path);
        format!("{}{suffix}", joined.to_string_lossy())
    }
}

/// Digits only, non-empty.
fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit())
}

/// Whether `target` is a `path:line` or `path:line:column` reference (never a URL).
fn looks_like_path_line(target: &str) -> bool {
    if target.contains("://") {
        return false;
    }
    let mut rest = target;
    for _ in 0..2 {
        let Some((prefix, tail)) = rest.rsplit_once(':') else {
            return false;
        };
        if !is_digits(tail) {
            return false;
        }
        rest = prefix;
        if rest.contains('/') || rest.contains('.') {
            return true;
        }
    }
    rest.contains('/') || rest.contains('.')
}

fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(value)) => {
                out.push(value);
                index += 3;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/a%20b/c%2Fd"), "/a b/c/d");
        assert_eq!(percent_decode("/100%"), "/100%");
        assert_eq!(percent_decode("/%zz"), "/%zz");
    }

    #[test]
    fn cells_map_with_halves_and_clamping() {
        let grid = TerminalGrid {
            x: 10.0,
            y: 100.0,
            cell_w: 8.0,
            row_h: 20.0,
            rows: 5,
            cols: 10,
            track: None,
        };
        let hit = grid_cell(&grid, 10.0 + 8.0 * 3.0 + 5.0, 100.0 + 20.0 * 2.0 + 1.0);
        assert_eq!((hit.row, hit.col, hit.right_half), (2, 3, true));
        let above = grid_cell(&grid, 0.0, 70.0);
        assert_eq!(
            (above.row, above.col),
            (-2, 0),
            "dragging above the grid: negative row, clamped column"
        );
        assert_eq!(grid_cell(&grid, 500.0, 100.0).col, 9);
    }
}
