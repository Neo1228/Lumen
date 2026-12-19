//! Header of the inspector's file viewer: title row, mode controls and the `N lines · size` note.

use std::fmt::Write as _;

use crate::icons::AppIcon;
use crate::state::BarKind;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_bytes, mono_width, shorten, text_width_px};
use crate::view::theme::{FS_CAPTION, FS_LABEL, FS_SMALL, edges, fg_text, muted, sidebar_surface};
use crate::view::widgets::{
    fixed_label, icon_button, small_button, small_button_with_icon, spacer,
};
/// `N lines · size · flags` summary of the open file, as shown under its path.
pub(in crate::view) fn viewer_meta_note(state: &State) -> String {
    state
        .inspector()
        .viewer
        .as_ref()
        .map(|viewer| {
            let line_count = viewer.lines.len();
            let mut meta = if let Some(image_note) = state.viewer_image_note() {
                format!("{image_note} · {}", format_bytes(viewer.size))
            } else {
                tr_args(
                    "inspector.viewer.meta_lines",
                    &[
                        ("n", Arg::Usize(line_count)),
                        ("size", Arg::Str(&format_bytes(viewer.size))),
                    ],
                )
            };
            if let (Some(encoding), Some(eol)) = (viewer.encoding, viewer.eol)
                && (encoding != "UTF-8" || eol != "LF")
            {
                let _ = write!(meta, " · {encoding} · {eol}");
            }
            if viewer.is_binary && viewer.image_png.is_none() {
                meta.push_str(&tr("inspector.viewer.binary_hex"));
            }
            if viewer.truncated {
                meta.push_str(&tr("inspector.viewer.truncated"));
            }
            let diag_count = state.diagnostics_for(&viewer.path).len();
            if diag_count > 0 {
                let _ = meta.write_str(&tr_args(
                    "inspector.viewer.diag",
                    &[("n", Arg::Usize(diag_count))],
                ));
            }
            if !viewer.search.is_empty() {
                let _ = meta.write_str(&tr_args(
                    "inspector.viewer.search_line",
                    &[
                        ("query", Arg::Str(&shorten(&viewer.search, 12))),
                        ("n", Arg::Usize(viewer.search_matches.len())),
                        (
                            "hits",
                            Arg::Str(&if viewer.search_matches.is_empty() {
                                String::new()
                            } else {
                                tr("inspector.viewer.hits")
                            }),
                        ),
                    ],
                ));
            }
            meta
        })
        .unwrap_or_default()
}

pub(in crate::view) fn inspector_viewer_header(state: &State, width: f32) -> El {
    let controls_inset = if cfg!(not(target_os = "macos")) {
        132.0
    } else {
        0.0
    };
    let footer_note = viewer_meta_note(state);
    let preview_markdown = state.inspector().viewer.is_some_and(|viewer| {
        !viewer.is_binary && {
            let lower = viewer.path.to_lowercase();
            lower.ends_with(".md") || lower.ends_with(".markdown")
        }
    });
    let editable = state
        .inspector()
        .viewer
        .as_ref()
        .is_some_and(|viewer| !viewer.is_binary);
    let inner_w = (width - 20.0).max(80.0);
    let move_close = controls_inset > 0.0;
    let row1_avail = (inner_w - controls_inset).max(40.0);
    let show_table_button =
        editable && !state.inspector().edit_mode && state.viewer_table_available();
    let mode_buttons = if editable {
        if state.inspector().edit_mode || (preview_markdown && show_table_button) {
            3.0
        } else if preview_markdown || show_table_button {
            2.0
        } else {
            1.0
        }
    } else {
        0.0
    };
    let close_in_row1 = if move_close { 0.0 } else { 1.0 };
    let row1_children: f32 = 3.0 + mode_buttons + close_in_row1;
    let row1_gaps = (row1_children - 1.0).max(0.0) * 6.0;
    let mode_w = if editable {
        if state.inspector().edit_mode {
            54.0 + 26.0 + 26.0
        } else {
            let preview_w = if preview_markdown { 64.0 } else { 0.0 };
            let table_w = if show_table_button { 58.0 } else { 0.0 };
            preview_w + table_w + 48.0
        }
    } else {
        0.0
    };
    let close_w = if move_close { 0.0 } else { 26.0 };
    let path_budget = (row1_avail - 66.0 - mode_w - close_w - row1_gaps).max(0.0);
    let raw_path = state
        .inspector()
        .viewer
        .as_ref()
        .map_or("", |viewer| viewer.path.as_str());
    let (path_prefix, path_name) = header_path_parts(raw_path, path_budget, 12.5);
    let meta_label = if state.inspector().edit_mode {
        tr_args(
            "inspector.viewer.editing",
            &[("note", Arg::Str(&footer_note))],
        )
    } else {
        footer_note
    };
    let show_wide = width >= 290.0;
    let wide_w = inspector_wide_width(state, show_wide);
    let close2_w = if move_close { 26.0 } else { 0.0 };
    let row2_children: f32 =
        3.0 + if show_wide { 1.0 } else { 0.0 } + if move_close { 1.0 } else { 0.0 };
    let row2_gaps = (row2_children - 1.0).max(0.0) * 6.0;
    let meta_budget = (inner_w - 64.0 - wide_w - close2_w - row2_gaps - 2.0).max(40.0);
    let meta = fit_text(&meta_label, FS_CAPTION, meta_budget, false);
    let title_row = viewer_title_row(
        state,
        &path_prefix,
        &path_name,
        controls_inset,
        preview_markdown,
        show_table_button,
    );
    let meta_row = viewer_meta_row(state, &meta, show_wide, move_close);
    col()
        .size(Size::Grow(1.0), Size::Fixed(74.0))
        .gap(0.0)
        .clip()
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .fill(sidebar_surface())
                .padding(Edges::xy(10.0, 0.0))
                .align(Align::Center)
                .child(title_row),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .padding(edges(10.0, 4.0, 10.0, 4.0))
                .align(Align::Center)
                .child(meta_row),
        )
}

/// First header row: back button, path, and the edit/preview controls (plus the close button on
/// platforms where the window controls do not take its place).
/// Middle-ellipsis a monospace path so both its root and its file stay visible.
fn fit_mono_middle(text: &str, size: f32, max_width: f32) -> String {
    if mono_width(text, size) <= max_width {
        return text.to_owned();
    }
    let ell_w = mono_width("…", size);
    if max_width <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = mono_width(&chars[left].to_string(), size);
        if left_w + w > (max_width - ell_w) * 0.5 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = mono_width(&chars[right - 1].to_string(), size);
        if left_w + right_w + w + ell_w > max_width {
            break;
        }
        right_w += w;
        right -= 1;
    }
    let mut out: String = chars[..left].iter().collect();
    out.push('…');
    out.extend(chars[right..].iter());
    out
}

/// Split a path into a muted directory prefix and the file name, keeping the name
/// whole and cutting the prefix from the left when the budget is tight.
fn header_path_parts(path: &str, budget: f32, size: f32) -> (String, String) {
    if path.is_empty() {
        return (String::new(), String::new());
    }
    if mono_width(path, size) <= budget {
        if let Some((dir, name)) = path.rsplit_once('/') {
            return (format!("{dir}/"), name.to_owned());
        }
        return (String::new(), path.to_owned());
    }
    if let Some((dir, name)) = path.rsplit_once('/') {
        let name_w = mono_width(name, size);
        let prefix_budget = budget - name_w - 1.0;
        if prefix_budget > 1.0 {
            let prefix = fit_mono_middle(&format!("{dir}/"), size, prefix_budget);
            return (prefix, name.to_owned());
        }
        if name_w <= budget {
            return (String::new(), name.to_owned());
        }
    }
    (String::new(), fit_mono_middle(path, size, budget))
}

fn viewer_title_row(
    state: &State,
    path_prefix: &str,
    path_name: &str,
    controls_inset: f32,
    preview_markdown: bool,
    show_table_button: bool,
) -> El {
    let move_close = controls_inset > 0.0;
    let mut row1 = row()
        .size(Size::Grow(1.0), Size::Fixed(30.0))
        .padding(edges(0.0, 0.0, controls_inset, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(
            small_button_with_icon(
                state,
                &tr("inspector.viewer.back"),
                AppIcon::ChevronLeft,
                "viewer.back",
                66.0,
            )
            .label(tr("inspector.viewer.back_to_files"))
            .on_press(|s: &mut State| s.close_viewer()),
        );
    if !path_prefix.is_empty() {
        row1 = row1.child(
            El::mono(path_prefix.to_owned(), FS_LABEL, muted())
                .key("viewer.path.prefix")
                .medium()
                .size(
                    Size::Fixed(mono_width(path_prefix, FS_LABEL)),
                    Size::Fixed(18.0),
                ),
        );
    }
    if !path_name.is_empty() {
        row1 = row1.child(
            El::mono(path_name.to_owned(), FS_LABEL, fg_text())
                .key("viewer.path.name")
                .medium()
                .size(
                    Size::Fixed(mono_width(path_name, FS_LABEL) + 1.0),
                    Size::Fixed(18.0),
                ),
        );
    }
    row1.child(spacer())
        .children(
            if state
                .inspector()
                .viewer
                .as_ref()
                .is_some_and(|viewer| !viewer.is_binary)
            {
                viewer_mode_controls(state, preview_markdown, show_table_button)
            } else {
                Vec::new()
            },
        )
        .then_if(!move_close, |row_el| {
            row_el.child(inspector_close_button(state))
        })
}

/// Find, save and reload while editing; otherwise the Markdown preview toggle (when it applies) and Edit.
fn viewer_mode_controls(state: &State, preview_markdown: bool, show_table_button: bool) -> Vec<El> {
    if state.inspector().edit_mode {
        let dirty = state.inspector().editor.is_some_and(|editor| editor.dirty);
        return vec![
            icon_button(
                state,
                AppIcon::Search,
                "viewer.find",
                &tr("inspector.viewer.find_in_file"),
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.open_editor_bar(BarKind::Find)),
            small_button(
                state,
                &if dirty {
                    tr("inspector.viewer.save")
                } else {
                    tr("inspector.viewer.saved")
                },
                "viewer.save",
                54.0,
            )
            .label(if dirty {
                tr("inspector.viewer.save_file")
            } else {
                tr("inspector.viewer.file_saved")
            })
            .on_press(|s: &mut State| s.save_editor(false)),
            icon_button(
                state,
                AppIcon::Refresh,
                "viewer.reload",
                &tr("inspector.viewer.reload_file"),
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.reload_editor()),
        ];
    }
    let mut controls = Vec::new();
    if preview_markdown {
        controls.push(
            small_button(
                state,
                &if state.inspector().viewer_preview {
                    tr("inspector.viewer.code")
                } else {
                    tr("inspector.viewer.preview")
                },
                "viewer.preview",
                64.0,
            )
            .label(if state.inspector().viewer_preview {
                tr("inspector.viewer.show_source")
            } else {
                tr("inspector.viewer.preview_markdown")
            })
            .on_press(|s: &mut State| s.toggle_viewer_preview()),
        );
    }
    if show_table_button {
        let table_on = state.viewer_table_active();
        controls.push(
            small_button(
                state,
                &if table_on {
                    tr("inspector.viewer.raw")
                } else {
                    tr("inspector.viewer.table")
                },
                "viewer.table",
                58.0,
            )
            .label(if table_on {
                tr("inspector.viewer.show_raw")
            } else {
                tr("inspector.viewer.show_as_table")
            })
            .on_press(|s: &mut State| s.toggle_table_view()),
        );
    }
    controls.push(
        small_button(state, &tr("inspector.viewer.edit"), "viewer.edit", 48.0)
            .label(tr("inspector.viewer.edit_file"))
            .on_press(|s: &mut State| s.enter_edit_mode()),
    );
    controls
}

fn inspector_close_button(state: &State) -> El {
    icon_button(
        state,
        AppIcon::Close,
        "inspector.close",
        &tr("inspector.files.close_inspector"),
        14.0,
        muted(),
    )
    .on_press(|s: &mut State| s.toggle_inspector())
}

/// Second header row: file facts, copy, widen, and the close button when it moved here.
fn viewer_meta_row(state: &State, meta: &str, show_wide: bool, move_close: bool) -> El {
    let mut row2 = row()
        .size(Size::Grow(1.0), Size::Fixed(30.0))
        .gap(6.0)
        .align(Align::Center)
        .child(fixed_label(meta, FS_CAPTION, muted(), 16.0).key("viewer.meta"))
        .child(spacer())
        .child(
            small_button_with_icon(
                state,
                &tr("inspector.viewer.copy"),
                AppIcon::Copy,
                "viewer.copy",
                64.0,
            )
            .label(tr("inspector.viewer.copy_file"))
            .on_press(|s: &mut State| {
                let content = s.viewer_content();
                s.copy_text(&content, "file");
            }),
        )
        .child(inspector_wide_button(state, show_wide));
    if move_close {
        row2 = row2.child(inspector_close_button(state));
    }
    row2
}

/// Smallest growth (px) that makes "Widen" worth showing.
const WIDEN_MIN_GAIN: f32 = 24.0;
/// The chat column keeps this much when the panel is widened
/// (window - 320 - occupied; mirrors `lumen-state` `layout_widths`).
const WIDEN_MAIN_MIN_W: f32 = 320.0;

/// Whether "Widen" would change anything: it takes everything the centre column can spare above
/// `WIDEN_MAIN_MIN_W`, so with (almost) nothing to spare the button would be a no-op.
/// "Restore" always works.
pub(in crate::view) fn can_widen(main_w: f32) -> bool {
    main_w - WIDEN_MAIN_MIN_W >= WIDEN_MIN_GAIN
}

fn widen_available(state: &State) -> bool {
    state.panels().inspector_wide || can_widen(state.layout_widths().main)
}

pub(in crate::view) fn inspector_wide_width(state: &State, show: bool) -> f32 {
    if !show || !widen_available(state) {
        return 0.0;
    }
    let label = if state.panels().inspector_wide {
        tr("inspector.viewer.restore")
    } else {
        tr("inspector.viewer.widen")
    };
    (text_width_px(&label, FS_SMALL, false) + 20.0).max(46.0)
}

pub(in crate::view) fn inspector_wide_button(state: &State, show: bool) -> El {
    if !show || !widen_available(state) {
        return row().size(Size::Fixed(0.0), Size::Fixed(0.0));
    }
    let (label, accessible) = if state.panels().inspector_wide {
        (
            tr("inspector.viewer.restore"),
            tr("inspector.viewer.restore_width"),
        )
    } else {
        (
            tr("inspector.viewer.widen"),
            tr("inspector.viewer.widen_inspector"),
        )
    };
    let width = inspector_wide_width(state, true);
    small_button(state, &label, "inspector.wide", width)
        .label(accessible)
        .on_press(|s: &mut State| s.toggle_inspector_wide())
}
