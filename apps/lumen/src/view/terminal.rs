//! The terminal pane: toolbar, scrolled cell grid (coloured runs per row), cursor, search bar and hints.

use crate::view::theme::{ALPHA_FADED, ICON_2XS, ICON_LG_PLUS, RADIUS_CARD, RADIUS_CHIP};
use crate::view::theme::{ICON_MD, ICON_SM, ICON_XS, RADIUS_LG, RADIUS_XS};
use lumen_state::{GridRect, RenameView, SearchBarView, TerminalGrid, TerminalView};

use crate::icons::{self, AppIcon};
use crate::state::CenterTab;
use crate::terminal::{CursorShape, Highlight, TerminalCell, Underline};
use crate::view::chat::select::selection_fill;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::terminal_chips::{recent_images_row_h, terminal_chip_row};
use crate::view::terminal_images::inline_image_el;
use crate::view::text::{fit_text, mono_width_family, shorten, text_width_px};
use crate::view::theme::{
    ALPHA_ROW_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_MD, RADIUS_SM, dim,
    divider, edges, muted, over, red, wash, yellow,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, fixed_label_medium, icon_button, is_hovered, pane_focus_rim,
    scroll_thumb, small_button, spacer, thumb_len,
};
use lumen_i18n::Arg;

mod content;
mod cursor;
mod history_picker;
mod rows;
mod search;
mod toolbar;
#[cfg(test)]
use content::paste_prompt_el;
pub(in crate::view) use content::terminal_title_tooltip;
pub(super) use content::{terminal_body, terminal_body_with};
pub(in crate::view) use cursor::CursorDraw;
use cursor::cursor_el;
use history_picker::history_picker_el;
use rows::{
    GRID_PAD_X, GRID_PAD_Y, LANE_W, half_px, mono_el, rule, terminal_family, terminal_font,
    terminal_row_h,
};
pub(super) use rows::{cell_width, terminal_cell_colors, terminal_row_el};
use search::search_bar;
#[cfg(test)]
use toolbar::TOOLBAR_LABELS;
use toolbar::terminal_toolbar;
pub(in crate::view) use toolbar::toolbar_tooltip;

const TERMINAL_TOOLBAR_H: f32 = 24.0;
/// Height of the status row under the grid; it shows only once the shell has exited.
const TERMINAL_EXIT_ROW_H: f32 = 24.0;
/// The card's own border. It is painted over the box edge and takes no layout space (the
/// geometry test pins this), so it narrows what is usable but does not move children.
const CARD_BORDER: f32 = 1.0;

/// Full bottom-row hint for the hover tooltip of a truncated hint.
pub(in crate::view) fn terminal_hint_tooltip(state: &State) -> String {
    // The keys come from the keymap; a dash stands for a command without one.
    let chord = |id: &str| {
        Some(state.shortcut_label(id))
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| "–".to_owned())
    };
    let (find, copy, close) = (chord("find"), chord("edit.copy"), chord("tab.close"));
    let stop = chord("run.stop");
    if let Some(exit) = state.terminal_view().and_then(|view| view.exit) {
        return tr_args("terminal.process_exited", &[("how", Arg::Str(&exit))]);
    }
    if state.panels().center_tab == CenterTab::Chat {
        tr_args(
            "terminal.hint.split_full",
            &[
                ("find", Arg::Str(&find)),
                ("copy", Arg::Str(&copy)),
                ("close", Arg::Str(&close)),
            ],
        )
    } else {
        tr_args(
            "terminal.hint.terminal_full",
            &[
                ("find", Arg::Str(&find)),
                ("copy", Arg::Str(&copy)),
                ("stop", Arg::Str(&stop)),
                ("close", Arg::Str(&close)),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use lumen_core::dock::SplitAxis;
    #[cfg(unix)]
    use lumen_core::tabs::TabKind;
    #[cfg(unix)]
    use lumen_framework::{Env, Runtime};

    use super::*;
    #[cfg(unix)]
    use crate::view::view;

    #[cfg(unix)]
    fn laid_out(state: State, size: (f32, f32)) -> Runtime<State> {
        let mut runtime = Runtime::new(state, view, size, Env::default());
        runtime.frame(0.0);
        runtime
    }

    #[cfg(unix)]
    fn assert_grid_matches(runtime: &Runtime<State>, key: &str) {
        let grid = runtime
            .state()
            .reported_terminal_grid()
            .expect("the terminal reported its grid");
        let painted = runtime.presented(key).expect("grid element laid out");
        assert!(
            (painted.x - grid.x).abs() < 0.6 && (painted.y - grid.y).abs() < 0.6,
            "{key}: painted at ({}, {}), reported ({}, {})",
            painted.x,
            painted.y,
            grid.x,
            grid.y
        );
        assert!((painted.w - f32::from(grid.cols) * grid.cell_w).abs() < 0.6);
        assert!((painted.h - f32::from(grid.rows) * grid.row_h).abs() < 0.6);
    }

    #[test]
    #[cfg(unix)]
    fn the_reported_grid_is_where_the_primary_terminal_is_painted() {
        for size in [(1568.0, 1005.0), (1200.0, 800.0), (1000.0, 700.0)] {
            let dir = lumen_common::testutil::temp_dir("term-view");
            let mut state = State::new_with_data_dir(dir.to_path_buf());
            state.handle_resize(size.0, size.1);
            assert!(
                state.seed_live_terminal(),
                "the PTY script spawned and printed its output in time"
            );
            let runtime = laid_out(state, size);
            assert_grid_matches(&runtime, "terminal.grid");
            let grid = runtime.state().reported_terminal_grid().expect("grid");
            assert!(grid.rows >= 4 && grid.cols >= 30, "{grid:?}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn the_reported_grid_is_where_a_split_pane_terminal_is_painted() {
        let dir = lumen_common::testutil::temp_dir("term-view-split");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.handle_resize(1400.0, 900.0);
        state.split_tab(TabKind::Terminal, SplitAxis::Horizontal);
        let runtime = laid_out(state, (1400.0, 900.0));
        let grid_key = (1..8u32)
            .map(|group| format!("dock.{group}.terminal.grid"))
            .find(|key| runtime.presented(key).is_some())
            .expect("a dock terminal grid is laid out");
        assert_grid_matches(&runtime, &grid_key);
    }

    #[test]
    fn dim_inverse_selection_and_search_colours_compose() {
        let default_fg = Color::rgb(200, 200, 200);
        let plain = TerminalCell::default();
        assert_eq!(terminal_cell_colors(&plain, default_fg), (default_fg, None));
        let inverse = TerminalCell {
            fg: Some((10, 20, 30)),
            bg: Some((40, 50, 60)),
            inverse: true,
            ..TerminalCell::default()
        };
        assert_eq!(
            terminal_cell_colors(&inverse, default_fg),
            (Color::rgb(40, 50, 60), Some(Color::rgb(10, 20, 30)))
        );
        let hidden = TerminalCell {
            bg: Some((1, 2, 3)),
            hidden: true,
            ..TerminalCell::default()
        };
        assert_eq!(
            terminal_cell_colors(&hidden, default_fg).0,
            Color::rgb(1, 2, 3)
        );
        let dim = TerminalCell {
            dim: true,
            ..TerminalCell::default()
        };
        assert_ne!(terminal_cell_colors(&dim, default_fg).0, default_fg);
        let current = TerminalCell {
            highlight: Highlight::Current,
            ..TerminalCell::default()
        };
        let found = TerminalCell {
            highlight: Highlight::Found,
            ..TerminalCell::default()
        };
        assert_ne!(
            terminal_cell_colors(&current, default_fg).1,
            terminal_cell_colors(&found, default_fg).1
        );
    }

    fn walk(el: &El, texts: &mut Vec<String>, nodes: &mut usize) {
        *nodes += 1;
        if let lumen_framework::NodeKind::Text(spec) = &el.kind {
            texts.push(spec.content.clone());
        }
        for child in &el.children {
            walk(child, texts, nodes);
        }
    }

    fn describe(el: &El) -> (Vec<String>, usize) {
        let (mut texts, mut nodes) = (Vec::new(), 0);
        walk(el, &mut texts, &mut nodes);
        (texts, nodes)
    }

    #[test]
    fn rows_group_cells_into_runs_and_decorate_them() {
        let default_fg = Color::rgb(200, 200, 200);
        let cell = |ch: char| TerminalCell {
            ch,
            ..TerminalCell::default()
        };
        let mut cells: Vec<TerminalCell> = "abcdef".chars().map(cell).collect();
        // Same style everywhere: one label, one node besides the row.
        let (texts, nodes) = describe(&terminal_row_el(
            &cells, None, 12.5, 19.0, 6, default_fg, None,
        ));
        assert_eq!(texts, ["abcdef"]);
        let plain_nodes = nodes;
        cells[2].underline = Underline::Curly;
        cells[3].underline = Underline::Curly;
        cells[4].strike = true;
        let (texts, nodes) = describe(&terminal_row_el(
            &cells, None, 12.5, 19.0, 6, default_fg, None,
        ));
        assert_eq!(
            texts,
            ["ab", "cd", "e", "f"],
            "runs split where the decoration changes"
        );
        assert!(
            nodes > plain_nodes + 4,
            "curly underline and strike add rectangles ({nodes})"
        );
        let wide = TerminalCell {
            ch: '한',
            width: 2,
            ..TerminalCell::default()
        };
        let spacer = TerminalCell {
            width: 0,
            ..TerminalCell::default()
        };
        let row_with_wide = [cell('a'), wide, spacer, cell('b')];
        let (texts, _) = describe(&terminal_row_el(
            &row_with_wide,
            None,
            12.5,
            19.0,
            4,
            default_fg,
            None,
        ));
        assert_eq!(texts, ["a한b"], "the spacer cell adds no text");
        // Blank default cells draw nothing at all.
        let blank = vec![TerminalCell::default(); 10];
        let (texts, nodes) = describe(&terminal_row_el(
            &blank, None, 12.5, 19.0, 10, default_fg, None,
        ));
        assert!(texts.is_empty());
        assert_eq!(nodes, 1, "only the row itself");
        // A cursor adds exactly one node.
        let cursor = CursorDraw {
            col: 2,
            shape: CursorShape::Beam,
            focused: true,
        };
        let (_, nodes) = describe(&terminal_row_el(
            &blank,
            Some(cursor),
            12.5,
            19.0,
            10,
            default_fg,
            None,
        ));
        assert_eq!(nodes, 2);
    }

    #[test]
    fn named_terminal_family_reaches_every_text_run_and_the_history_overlay_paints() {
        let default_fg = Color::rgb(200, 200, 200);
        let cells: Vec<TerminalCell> = "abc"
            .chars()
            .map(|ch| TerminalCell {
                ch,
                ..TerminalCell::default()
            })
            .collect();
        let el = terminal_row_el(&cells, None, 12.5, 19.0, 3, default_fg, Some("Menlo"));
        fn families(el: &El, out: &mut Vec<Option<String>>) {
            if let lumen_framework::NodeKind::Text(spec) = &el.kind {
                out.push(spec.family.as_deref().map(str::to_owned));
            }
            for child in &el.children {
                families(child, out);
            }
        }
        let mut found = Vec::new();
        families(&el, &mut found);
        assert!(
            !found.is_empty()
                && found
                    .iter()
                    .all(|family| family.as_deref() == Some("Menlo")),
            "{found:?}"
        );
        // The history palette uses the chosen family for command rows too.
        let picker = lumen_state::HistoryPickerView {
            query: "ec".into(),
            caret: 2,
            selected: 0,
            rows: vec!["echo one".into(), "echo two".into()],
            total: 2,
        };
        let panel = history_picker_el(&picker, 620.0, "", Some("Menlo"));
        let (texts, _) = describe(&panel);
        assert!(texts.iter().any(|text| text == "echo one"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "echo two"), "{texts:?}");
        assert!(panel.key.as_deref() == Some("terminal.history"));
        // The paste prompt shows the line count, preview and both actions.
        let dir = lumen_common::testutil::temp_dir("paste-view");
        let state = State::new_with_data_dir(dir.to_path_buf());
        let prompt = lumen_state::PastePromptView {
            lines: 3,
            preview: "one\ntwo\nthree".into(),
            truncated: false,
        };
        let panel = paste_prompt_el(&state, &prompt, 620.0, "");
        let (texts, _) = describe(&panel);
        assert!(
            texts.iter().any(|text| text.contains("Paste 3 lines")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|text| text.contains("one\ntwo\nthree")));
        assert!(texts.iter().any(|text| text == "Cancel"));
        assert!(texts.iter().any(|text| text == "Paste"));
    }
}

#[cfg(test)]
mod toolbar_tooltip_tests {
    use super::*;

    /// Every glyph of the terminal header says what it does, docked or not.
    #[test]
    fn every_header_glyph_has_a_tooltip() {
        for (suffix, _) in TOOLBAR_LABELS {
            for key in [suffix.to_owned(), format!("dock.1.{suffix}")] {
                assert!(
                    toolbar_tooltip(&key).is_some_and(|text| !text.is_empty()),
                    "{key}"
                );
            }
        }
        assert_eq!(toolbar_tooltip("terminal.cwd"), None);
    }
}
