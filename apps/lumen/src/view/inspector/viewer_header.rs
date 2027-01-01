//! Header of the inspector's file viewer: title row, mode controls and the `N lines · size` note.

use crate::theme_tokens::SPACE_XL_PLUS;
use crate::view::theme::{ICON_MD, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::widgets::controls::IconButtonSpec;
use std::fmt::Write as _;

use crate::icons::{self, AppIcon};
use crate::state::BarKind;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_bytes, mono_width, shorten, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_ROW_HOVER, ALPHA_SOFT, FS_CAPTION, FS_SMALL, RADIUS_SM, accent, divider,
    edges, muted, over, sidebar_surface,
};
use crate::view::widgets::{
    badge_pill, fixed_label, hairline, icon_button, is_hovered, small_button,
    small_button_with_icon, spacer,
};
use lumen_editor::media_info::MediaKind;
use lumen_i18n::Arg;
/// The one footer line of a file shown as media, in the words of its type; `None` for a text or
/// hex view. A PDF says it in the bar under its pages, so its line here is empty.
fn media_note(state: &State) -> Option<String> {
    let size = format_bytes(state.inspector().viewer?.size);
    if state.viewer_pdf_active() {
        return Some(String::new());
    }
    let kind = match state.viewer_media().map(|media| media.kind) {
        Some(MediaKind::Audio) => tr("inspector.media.audio_file"),
        Some(MediaKind::Video) => tr("inspector.media.video_file"),
        None => state.viewer_image_note()?,
    };
    Some(format!("{kind} · {size}"))
}

/// `N lines · size · flags` summary of the open file, as shown under its path.
pub(in crate::view) fn viewer_meta_note(state: &State) -> String {
    if let Some(note) = media_note(state) {
        return note;
    }
    state
        .inspector()
        .viewer
        .as_ref()
        .map(|viewer| {
            let line_count = viewer.lines.len();
            let mut meta = tr_args(
                "inspector.viewer.meta_lines",
                &[
                    ("n", Arg::Usize(line_count)),
                    ("size", Arg::Str(&format_bytes(viewer.size))),
                ],
            );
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

/// Badge text when the open file cannot enter the editor.
pub(in crate::view) fn viewer_read_only_label(state: &State) -> Option<String> {
    if state.inspector().edit_mode || media_note(state).is_some() {
        return None;
    }
    let viewer = state.inspector().viewer?;
    if viewer.truncated {
        return Some(tr("inspector.viewer.read_only_large"));
    }
    if viewer.is_binary {
        return Some(tr("inspector.viewer.read_only_binary"));
    }
    // Generated views carry a `git ` command as their path.
    let generated = viewer.path.starts_with("git "); // i18n-ignore
    if generated {
        return Some(tr("inspector.viewer.read_only_generated"));
    }
    if viewer.size > 2 * 1024 * 1024 {
        return Some(tr("inspector.viewer.read_only_large"));
    }
    None
}

pub(in crate::view) fn inspector_viewer_header(state: &State, width: f32) -> El {
    viewer_header(state, width, false)
}

/// Height of the header above a buffer in the centre pane (31px row and its hairline).
pub(in crate::view) const CENTRE_HEADER_H: f32 = 32.0;
/// Height of the facts footer under a buffer shown for reading.
pub(in crate::view) const CENTRE_FOOTER_H: f32 = 28.0;

/// File facts (lines, size, encoding), the read-only chip and Copy under a buffer in the
/// centre pane; editing swaps it for the editor footer.
pub(in crate::view) fn centre_viewer_footer(state: &State, width: f32) -> El {
    let inner_w = (width - 24.0).max(80.0);
    let read_only_w = viewer_read_only_label(state).map_or(0.0, |label| {
        (text_width_px(&label, FS_CAPTION, false) + 16.0).ceil()
    });
    let meta_budget = (inner_w - 64.0 - read_only_w - 12.0).max(40.0);
    let meta = fit_text(&viewer_meta_note(state), FS_CAPTION, meta_budget, false);
    col()
        .size(Size::Grow(1.0), Size::Fixed(CENTRE_FOOTER_H))
        .gap(0.0)
        .child(hairline(divider(), 1.0))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CENTRE_FOOTER_H - 1.0))
                .padding(edges(SPACE_XL_PLUS, 0.0, SPACE_XL_PLUS, 0.0))
                .align(Align::Center)
                .child(viewer_meta_row(state, &meta, false, false, None)),
        )
}

/// The same header above a buffer in the centre pane: the tab strip names the file and closes it,
/// so the back, close and widen controls stay out.
pub(in crate::view) fn centre_viewer_header(state: &State, width: f32) -> El {
    viewer_header(state, width, true)
}

fn viewer_header(state: &State, width: f32, centre: bool) -> El {
    let controls_inset = if !centre && cfg!(not(target_os = "macos")) {
        crate::view::theme::WINDOW_CONTROLS_W
    } else {
        0.0
    };
    let footer_note = viewer_meta_note(state);
    let preview_markdown = state.open_notebook().is_some()
        || state.inspector().viewer.is_some_and(|viewer| {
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
    let close_in_row1 = if move_close || centre { 0.0 } else { 1.0 };
    let back_w = if centre { 0.0 } else { 66.0 };
    let row1_children: f32 =
        if centre { 2.0 } else { 3.0 } + if editable { 1.0 } else { 0.0 } + close_in_row1;
    let row1_gaps = (row1_children - 1.0).max(0.0) * 6.0;
    let mode_w = if editable {
        if state.inspector().edit_mode {
            if state.open_notebook().is_some() {
                180.0
            } else {
                150.0
            }
        } else {
            let group_w = if preview_markdown { 98.0 } else { 50.0 };
            let table_w = if show_table_button { 32.0 } else { 0.0 };
            group_w + table_w + 32.0
        }
    } else {
        0.0
    };
    let close_w = if move_close || centre { 0.0 } else { 26.0 };
    // Only the centre header keeps the mode controls on the path row.
    let row1_mode_w = if centre { mode_w } else { 0.0 };
    let path_budget = (row1_avail - back_w - row1_mode_w - close_w - row1_gaps).max(0.0);
    let raw_path = state
        .inspector()
        .viewer
        .as_ref()
        .map_or("", |viewer| viewer.path.as_str());
    // A copy of a remote file is named by its host, not by where the copy lies.
    let remote = state.remote_file_label(raw_path);
    let shown_path = remote.as_deref().unwrap_or(raw_path);
    let (path_prefix, path_name) = header_path_parts(shown_path, path_budget, 12.5);
    let meta_label = if state.inspector().edit_mode {
        tr_args(
            "inspector.viewer.editing",
            &[("note", Arg::Str(&footer_note))],
        )
    } else {
        footer_note
    };
    let show_wide = !centre && width >= 290.0;
    let wide_w = inspector_wide_width(state, show_wide);
    let close2_w = if move_close { 26.0 } else { 0.0 };
    let row2_children: f32 =
        3.0 + if show_wide { 1.0 } else { 0.0 } + if move_close { 1.0 } else { 0.0 };
    let row2_gaps = (row2_children - 1.0).max(0.0) * 6.0;
    let read_only_w = viewer_read_only_label(state).map_or(0.0, |label| {
        (text_width_px(&label, FS_CAPTION, false) + 16.0).ceil()
    });
    let meta_budget = inner_w - mode_w - 26.0 - wide_w - close2_w - read_only_w - row2_gaps - 2.0;
    // Too little room for the facts: the controls keep the row.
    let meta = if meta_budget < 60.0 {
        String::new()
    } else {
        fit_text(&meta_label, FS_CAPTION, meta_budget, false)
    };
    let title_row = viewer_title_row(
        state,
        &path_prefix,
        &path_name,
        controls_inset,
        preview_markdown,
        show_table_button,
        centre,
    );
    if centre {
        // One 32px row: the path on the left, the mode controls on the right, a hairline below; the
        // file facts sit in the footer.
        return col()
            .size(Size::Grow(1.0), Size::Fixed(CENTRE_HEADER_H))
            .gap(0.0)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CENTRE_HEADER_H - 1.0))
                    .fill(t().editor_surface)
                    .padding(edges(SPACE_XL_PLUS, 0.0, SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(title_row),
            )
            .child(hairline(divider(), 1.0));
    }
    let modes = editable.then(|| viewer_mode_controls(state, preview_markdown, show_table_button));
    let meta_row = viewer_meta_row(state, &meta, show_wide, move_close, modes);
    col()
        .size(Size::Grow(1.0), Size::Fixed(74.0))
        .gap(0.0)
        .clip()
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .fill(sidebar_surface())
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(title_row),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .padding(edges(SPACE_LG, SPACE_XS, SPACE_LG, SPACE_XS))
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
    centre: bool,
) -> El {
    let move_close = controls_inset > 0.0;
    let mut row1 = row()
        .size(Size::Grow(1.0), Size::Fixed(30.0))
        .padding(edges(0.0, 0.0, controls_inset, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .then_if(!centre, |row_el| {
            row_el.child(
                small_button_with_icon(
                    state,
                    &tr("inspector.viewer.back"),
                    AppIcon::ChevronLeft,
                    "viewer.back",
                    66.0,
                )
                .label(tr("inspector.viewer.back_to_files"))
                .on_press(|s: &mut State| s.close_viewer()),
            )
        });
    // The path in 12px monospace, muted, normal weight.
    let mut path = row()
        .size(Size::Auto, Size::Fixed(18.0))
        .gap(0.0)
        .align(Align::Center);
    if !path_prefix.is_empty() {
        path = path.child(
            El::mono(path_prefix.to_owned(), FS_SMALL, muted())
                .key("viewer.path.prefix")
                .size(
                    Size::Fixed(mono_width(path_prefix, FS_SMALL).ceil()),
                    Size::Fixed(18.0),
                ),
        );
    }
    if !path_name.is_empty() {
        path = path.child(
            El::mono(path_name.to_owned(), FS_SMALL, muted())
                .key("viewer.path.name")
                .size(
                    Size::Fixed((mono_width(path_name, FS_SMALL) + 1.0).ceil()),
                    Size::Fixed(18.0),
                ),
        );
    }
    row1 = row1.child(path);
    row1 = row1.child(spacer()).then_if(
        centre
            && state
                .inspector()
                .viewer
                .as_ref()
                .is_some_and(|viewer| !viewer.is_binary),
        |row_el| {
            row_el.child(viewer_mode_controls(
                state,
                preview_markdown,
                show_table_button,
            ))
        },
    );
    row1.then_if(!move_close && !centre, |row_el| {
        row_el.child(inspector_close_button(state))
    })
}

/// Mode controls: a segmented source / edit / preview / split group plus wrap, table and save actions.
fn viewer_mode_controls(state: &State, preview_markdown: bool, show_table_button: bool) -> El {
    let cells = state.inspector().edit_mode && state.open_notebook().is_some();
    let cluster_w = if state.inspector().edit_mode {
        if cells { 180.0 } else { 150.0 }
    } else if preview_markdown {
        98.0 + if show_table_button { 32.0 } else { 0.0 } + 32.0
    } else {
        50.0 + if show_table_button { 32.0 } else { 0.0 } + 32.0
    };
    let mut cluster = row()
        .key("viewer.modes")
        .size(Size::Fixed(cluster_w), Size::Fixed(24.0))
        .gap(SPACE_SM)
        .align(Align::Center);
    if state.inspector().edit_mode {
        let dirty = state.inspector().editor.is_some_and(|editor| editor.dirty);
        return cluster
            .then_if(cells, |row_el| {
                row_el.child(
                    icon_button(
                        state,
                        AppIcon::Play,
                        "viewer.notebook.run_cell",
                        &tr("editor_files.notebook.run_cell"),
                        ICON_MD,
                        muted(),
                    )
                    .on_press(State::notebook_run_at_caret),
                )
            })
            .child(
                icon_button(
                    state,
                    AppIcon::Search,
                    "viewer.find",
                    &tr("inspector.viewer.find_in_file"),
                    ICON_MD,
                    muted(),
                )
                .on_press(|s: &mut State| s.open_editor_bar(BarKind::Find)),
            )
            .child(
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
            )
            .child(
                icon_button(
                    state,
                    AppIcon::Refresh,
                    "viewer.reload",
                    &tr("inspector.viewer.reload_file"),
                    ICON_MD,
                    muted(),
                )
                .on_press(|s: &mut State| s.reload_editor()),
            )
            .child(viewer_wrap_button(state));
    }
    let source_active = !state.inspector().viewer_preview
        && !state.inspector().viewer_split_preview
        && !state.viewer_table_active();
    let preview_active = state.inspector().viewer_preview;
    let split_active = state.inspector().viewer_split_preview;
    let mut group = row()
        .key("viewer.mode.group")
        .size(
            Size::Fixed(if preview_markdown { 98.0 } else { 50.0 }),
            Size::Fixed(26.0),
        )
        .fill(fg_u8(ALPHA_SOFT))
        .border(over(t().border, sidebar_surface()), 1.0)
        .radius(RADIUS_SM)
        .gap(0.0)
        .align(Align::Center);
    group = group.child(viewer_segment(
        state,
        "viewer.source",
        &tr("inspector.viewer.source"),
        AppIcon::FileCode,
        source_active,
        |s| s.show_viewer_source(),
    ));
    if preview_markdown {
        group = group
            .child(viewer_segment(
                state,
                "viewer.edit",
                &tr("inspector.viewer.edit"),
                AppIcon::Pencil,
                false,
                |s| s.enter_edit_mode(),
            ))
            .child(viewer_segment(
                state,
                "viewer.preview",
                &tr("inspector.viewer.preview"),
                AppIcon::Eye,
                preview_active,
                |s| {
                    if !s.inspector().viewer_preview {
                        s.toggle_viewer_preview();
                        if s.inspector().viewer_split_preview {
                            s.toggle_viewer_split_preview();
                        }
                    }
                },
            ))
            .child(viewer_split_segment(state, split_active));
    } else {
        group = group.child(viewer_segment(
            state,
            "viewer.edit",
            &tr("inspector.viewer.edit"),
            AppIcon::Pencil,
            false,
            |s| s.enter_edit_mode(),
        ));
    }
    cluster = cluster.child(group);
    if show_table_button {
        let table_on = state.viewer_table_active();
        let hovered = is_hovered(state, "viewer.table");
        cluster = cluster.child(
            crate::view::widgets::press::Pressable::new(
                "viewer.table",
                if table_on {
                    tr("inspector.viewer.raw")
                } else {
                    tr("inspector.viewer.table")
                },
            )
            .rest(if table_on {
                fg_u8(ALPHA_HOVER)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .label(if table_on {
                        tr("inspector.viewer.show_raw")
                    } else {
                        tr("inspector.viewer.show_as_table")
                    })
                    .checked(table_on)
                    .size(Size::Fixed(26.0), Size::Fixed(24.0))
                    .radius(RADIUS_SM)
                    .center()
                    .child(El::icon(
                        icons::svg(AppIcon::LayoutGrid),
                        ICON_MD,
                        if table_on { accent() } else { muted() },
                    )),
                |s: &mut State| s.toggle_table_view(),
            ),
        );
    }
    cluster.child(viewer_wrap_button(state))
}

/// One 26×24 segmented mode button in the viewer header.
fn viewer_segment(
    state: &State,
    key: &str,
    label: &str,
    icon: AppIcon,
    active: bool,
    press: fn(&mut State),
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(key, label, icons::svg(icon))
            .icon_size(ICON_MD)
            .ink(if active { accent() } else { muted() })
            .fill(if active {
                fg_u8(ALPHA_HOVER)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM),
        press,
    )
    .checked(active)
}

/// Split-preview segment (a two-column glyph, matching the other segmented buttons).
fn viewer_split_segment(state: &State, active: bool) -> El {
    let key = "viewer.split_preview";
    let hovered = is_hovered(state, key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            key,
            &tr("inspector.viewer.split_preview"),
            icons::svg(AppIcon::LayoutPanelLeft),
        )
        .icon_size(ICON_MD)
        .ink(if active { accent() } else { muted() })
        .fill(if active {
            fg_u8(ALPHA_HOVER)
        } else if hovered {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_SM),
        |s: &mut State| s.toggle_viewer_split_preview(),
    )
    .checked(active)
}

/// Toolbar word-wrap toggle for the file viewer and editor.
fn viewer_wrap_button(state: &State) -> El {
    let on = state.settings_ui().prefs().word_wrap();
    let label = if on {
        tr("state.prefs.word_wrap_on")
    } else {
        tr("state.prefs.word_wrap_off")
    };
    icon_button(
        state,
        AppIcon::WrapText,
        "viewer.wrap",
        &label,
        ICON_MD,
        if on { accent() } else { muted() },
    )
    .checked(on)
    .on_press(|s: &mut State| {
        let next = !s.settings_ui().prefs().word_wrap();
        s.set_word_wrap(next);
    })
}

fn inspector_close_button(state: &State) -> El {
    icon_button(
        state,
        AppIcon::Close,
        "inspector.close",
        &tr("inspector.files.close_inspector"),
        ICON_MD,
        muted(),
    )
    .on_press(|s: &mut State| s.toggle_inspector())
}

/// Second header row: file facts, copy, widen, and the close button when it moved here.
fn viewer_meta_row(
    state: &State,
    meta: &str,
    show_wide: bool,
    move_close: bool,
    modes: Option<El>,
) -> El {
    let compact = modes.is_some();
    let mut row2 = row()
        .size(Size::Grow(1.0), Size::Fixed(30.0))
        .gap(SPACE_SM)
        .align(Align::Center);
    if let Some(modes) = modes {
        row2 = row2.child(modes);
    }
    if !meta.is_empty() {
        row2 = row2.child(fixed_label(meta, FS_CAPTION, muted(), 16.0).key("viewer.meta"));
    }
    row2 = row2
        .child(spacer())
        .then_if(viewer_read_only_label(state).is_some(), |row_el| {
            let label = viewer_read_only_label(state).unwrap_or_default();
            row_el.child(
                badge_pill(
                    &label,
                    FS_CAPTION,
                    false,
                    muted(),
                    fg_u8(ALPHA_SOFT),
                    None,
                    SPACE_MD,
                    20.0,
                    RADIUS_SM,
                    None,
                )
                .key("viewer.readonly")
                .role("status")
                .label(label.clone()),
            )
        })
        // Copy takes the text of a file; a picture, a recording or a PDF has none.
        .then_if(media_note(state).is_none(), |row_el| {
            row_el.child(
                if compact {
                    icon_button(
                        state,
                        AppIcon::Copy,
                        "viewer.copy",
                        &tr("inspector.viewer.copy_file"),
                        ICON_MD,
                        muted(),
                    )
                } else {
                    small_button_with_icon(
                        state,
                        &tr("inspector.viewer.copy"),
                        AppIcon::Copy,
                        "viewer.copy",
                        64.0,
                    )
                    .label(tr("inspector.viewer.copy_file"))
                }
                .on_press(|s: &mut State| {
                    let content = s.viewer_content();
                    s.copy_text(&content, "file");
                }),
            )
        })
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
