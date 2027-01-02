//! The diff header: file, split/inline toggle and change navigation.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, ICON_SM, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, dim, fg_text,
    inspector_surface, over,
};

/// Middle-ellipsis a directory prefix so its root and its last folder stay visible.
pub(in crate::view::inspector) fn fit_path_tail(text: &str, size: f32, max_width: f32) -> String {
    let text = &*lumen_core::visible::reveal(text);
    if text_width(text, size, false) <= max_width {
        return text.to_owned();
    }
    let ell_w = text_width("…", size, false);
    if max_width <= ell_w * 2.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = 0usize;
    let mut left_w = 0.0_f32;
    while left < chars.len() {
        let w = text_width(&chars[left].to_string(), size, false);
        if left_w + w > (max_width - ell_w) * 0.5 {
            break;
        }
        left_w += w;
        left += 1;
    }
    let mut right = chars.len();
    let mut right_w = 0.0_f32;
    while right > left {
        let w = text_width(&chars[right - 1].to_string(), size, false);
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

/// The button that goes to the next or the previous change, named with its chord.
fn change_button(state: &State, forward: bool, none: bool) -> El {
    let (glyph, key, label, action) = if forward {
        let action = "editor.nextChange"; // i18n-ignore
        let label = tr("inspector.diff.next_change");
        (AppIcon::ArrowDown, "scm.diff.next", label, action)
    } else {
        let action = "editor.previousChange"; // i18n-ignore
        let label = tr("inspector.diff.prev_change");
        (AppIcon::ArrowUp, "scm.diff.prev", label, action)
    };
    let label = crate::view::overlays::with_shortcut(state, label, action);
    let ink = if none { dim() } else { muted() };
    icon_button(state, glyph, key, &label, HEADER_ICON_PX, ink)
        .on_press(move |s: &mut State| s.diff_go_to_change(forward))
}

pub(super) fn header(state: &State, diff: &DiffView, width: f32) -> El {
    let all = matches!(diff.source, DiffSource::All(_));
    let all_name = tr_args(
        "editor_files.diff.file_count",
        &[("n", Arg::Usize(diff.files.len()))],
    );
    let (dir, name) = if all {
        ("", all_name.as_str())
    } else {
        diff.path
            .rsplit_once('/')
            .map_or(("", diff.path.as_str()), |(d, n)| (d, n))
    };
    let source = lumen_i18n::tr_source(&diff.source.label());
    let chip_w = text_width(&source, FS_CAPTION, false) + CHIP_PAD_X_PX;
    let name_budget = (width - 8.0 - 24.0 - 6.0 - chip_w - 12.0 - 8.0).max(40.0);
    let shown = fit_text(
        &lumen_core::visible::reveal(name),
        TITLE_FS_PX,
        name_budget,
        true,
    );
    let name_w = text_width(&shown, TITLE_FS_PX, true) + 1.0;
    let mut title = row()
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H_PX));
    let dir_budget = name_budget - name_w - HEADER_GAP_PX;
    if !dir.is_empty() && dir_budget > 30.0 {
        let prefix = fit_path_tail(&format!("{dir}/"), FS_CAPTION, dir_budget);
        title = title.child(fixed_label(
            &prefix,
            FS_CAPTION,
            muted(),
            SUBTITLE_LINE_H_PX,
        ));
    }
    title = title.child(
        El::text(shown, TITLE_FS_PX, fg_text())
            .medium()
            .size(Size::Fixed(name_w), Size::Fixed(TITLE_LINE_H_PX)),
    );
    let row1 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW1_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_GAP_PX)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::ChevronLeft,
                "scm.diff.back",
                &tr("inspector.diff.back"),
                HEADER_ICON_PX,
                muted(),
            )
            .on_press(|s: &mut State| s.close_diff()),
        )
        .child(title)
        .child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(CHIP_H_PX))
                .border(over(t().border, inspector_surface()), 1.0)
                .radius(RADIUS_SM)
                .center()
                .child(El::text(source.clone(), FS_CAPTION, muted()).size(
                    Size::Fixed(text_width(&source, FS_CAPTION, false) + 1.0),
                    Size::Fixed(LINE_H_SMALL),
                )),
        );
    let split = diff.shown_layout() == DiffLayout::Split;
    let changes = diff.change_count();
    let counter = match (diff.change_position(), changes) {
        (_, 0) => tr("inspector.diff.no_changes"),
        (Some(at), n) => format!("{at} / {n}"),
        (None, n) => tr_args("inspector.diff.change_count", &[("n", Arg::Usize(n))]),
    };
    let notes = state.scm().notes().count_for(&diff.path);
    let file_action = match diff.source {
        DiffSource::Staged => Some((tr("inspector.diff.unstage"), "scm.diff.stage-file")),
        DiffSource::Unstaged | DiffSource::Untracked => {
            Some((tr("inspector.diff.stage"), "scm.diff.stage-file"))
        }
        DiffSource::Branch(_)
        | DiffSource::Commit(_)
        | DiffSource::Range { .. }
        | DiffSource::Compare(_)
        | DiffSource::Turn(_)
        | DiffSource::All(_) => None,
    };
    let mut row2 = row()
        .size(Size::Fixed(width), Size::Fixed(HEADER_ROW2_H_PX))
        .padding(edges(HEADER_PAD_LEFT_PX, 0.0, HEADER_PAD_RIGHT_PX, 0.0))
        .gap(HEADER_ROW2_GAP_PX)
        .align(Align::Center)
        .child({
            let layout_label = if split {
                tr("inspector.diff.switch_inline")
            } else {
                tr("inspector.diff.switch_split")
            };
            glyph_button(
                state,
                "scm.diff.layout",
                if split { glyphs::ROWS } else { glyphs::COLUMNS },
                &layout_label,
                HEADER_ICON_PX,
                muted(),
            )
            .on_press(|s: &mut State| s.diff_toggle_layout())
        })
        .child(change_button(state, false, changes == 0))
        .child(change_button(state, true, changes == 0))
        .child({
            let counter_w = text_width(&counter, FS_CAPTION, false) + COUNTER_PAD_X_PX;
            El::text(counter, FS_CAPTION, muted())
                .size(Size::Fixed(counter_w), Size::Fixed(LINE_H_SMALL))
                .padding(edges(NOTE_PAD_X_PX, 0.0, 0.0, 0.0))
        })
        .child({
            let wrap_label = if diff.wrap {
                tr("inspector.diff.wrap_stop")
            } else {
                tr("inspector.diff.wrap_long")
            };
            glyph_button(
                state,
                "scm.diff.wrap",
                icons::svg(AppIcon::WrapText),
                &wrap_label,
                HEADER_ICON_PX,
                if diff.wrap { fg_text() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_toggle_wrap())
        })
        .children(
            (!matches!(
                diff.source,
                DiffSource::Untracked | DiffSource::Compare(_) | DiffSource::Turn(_)
            ))
            .then(|| {
                let label = if diff.ignore_ws {
                    tr("editor_files.diff.show_whitespace")
                } else {
                    tr("editor_files.diff.ignore_whitespace")
                };
                icon_button(
                    state,
                    AppIcon::EyeOff,
                    "scm.diff.whitespace",
                    &label,
                    HEADER_ICON_PX,
                    if diff.ignore_ws { fg_text() } else { muted() },
                )
                .on_press(|s: &mut State| s.diff_toggle_ignore_whitespace())
            }),
        )
        .children(
            (!all && !matches!(diff.source, DiffSource::Compare(_) | DiffSource::Turn(_))).then(
                || {
                    icon_button(
                        state,
                        AppIcon::Files,
                        "scm.diff.all",
                        &tr("editor_files.diff.show_all_files"),
                        HEADER_ICON_PX,
                        muted(),
                    )
                    .on_press(|s: &mut State| s.diff_show_all())
                },
            ),
        )
        .children((!all).then(|| {
            let full_label = if diff.full_file {
                tr("inspector.diff.full_file_on")
            } else {
                tr("inspector.diff.full_file_off")
            };
            glyph_button(
                state,
                "scm.diff.full-file",
                icons::svg(AppIcon::FileText),
                &full_label,
                HEADER_ICON_PX,
                if diff.full_file { fg_text() } else { muted() },
            )
            .on_press(|s: &mut State| s.diff_toggle_full_file())
        }))
        .child(spacer());
    if notes > 0 {
        let text = notes.to_string();
        let text_w = text_width(&text, FS_CAPTION, false) + NOTE_PAD_X_PX;
        row2 = row2
            .child(El::icon(
                icons::svg(AppIcon::MessageSquare),
                ICON_SM,
                muted(),
            ))
            .child(
                El::text(text, FS_CAPTION, muted())
                    .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
            );
    }
    if let Some((label, key)) = file_action {
        let hovered = is_hovered(state, key);
        let w = text_width(&label, FS_CAPTION, true) + 20.0;
        row2 = row2.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args(
                    "inspector.diff.file_action",
                    &[("action", Arg::Str(&label))],
                ),
            )
            .rest(if hovered {
                mix_alpha(t().wash, 50.0, t().wash.a)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                    .border(over(t().border_raised, inspector_surface()), 1.0)
                    .radius(RADIUS_MD)
                    .center()
                    .child(
                        El::text(label.clone(), FS_CAPTION, fg_text())
                            .medium()
                            .size(
                                Size::Fixed(text_width(&label, FS_CAPTION, false) + 1.0),
                                Size::Fixed(LINE_H_SMALL),
                            ),
                    ),
                |s: &mut State| s.diff_toggle_stage_file(),
            ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(header_height(diff, width)))
        .child(row1)
        .child(row2)
        .children(diff_author::bar(state, diff, width))
}

pub(super) fn header_height(diff: &DiffView, width: f32) -> f32 {
    HEADER_H + diff_author::bar_height(diff, width)
}
