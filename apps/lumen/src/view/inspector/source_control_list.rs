//! The windowed list of changed files with its section headers, and the review notes shelf
//! under it.

use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_SMALL,
    RADIUS_MD, RADIUS_SM, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
    divider_strong, edges, fg_text, inspector_surface, muted,
};
use std::borrow::Cow;

use super::fit_path::fit_middle;
use super::fit_path::text_width;
use super::source_control::{git_color, glyph_button};
use super::source_control_icons as glyphs;
use crate::icons::{self, AppIcon};
use crate::state::{DiffSource, ScmArea, ScmEntry, ScmKind, ScmRow};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px_weight};
use crate::view::widgets::{
    ScrollThumb, fixed_label, hairline, icon_button, is_hovered, scroll_thumb, thumb_len,
};
use lumen_i18n::Arg;

/// Height of the notes shelf header.
const SHELF_HEAD_H: f32 = CONTROL_LARGE;
const NOTE_ROW_H: f32 = CONTROL_COMPACT;
const SHELF_ROWS: usize = 5;

pub(super) fn row_hovered(state: &State, key: &str) -> bool {
    state.input().hovered.is_some_and(|h| {
        h == key
            || h.strip_prefix(key)
                .is_some_and(|rest| rest.starts_with('|'))
    })
}

fn extension_icon(path: &str) -> AppIcon {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some(
            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "java" | "c" | "cpp"
            | "h" | "css" | "html" | "sh" | "bash" | "zsh" | "sql",
        ) => AppIcon::FileCode,
        Some("md" | "txt" | "toml" | "json" | "yaml" | "yml" | "lock") => AppIcon::FileText,
        _ => AppIcon::File,
    }
}

/// The scrolling file list under the commit box.
pub(super) fn file_list(state: &State, width: f32, height: f32) -> El {
    let rows = state.scm_rows();
    let total: f32 = rows.iter().map(ScmRow::height).sum::<f32>() + 8.0;
    state.report_scm_extent(total, height);
    let scroll = state.scm().scroll().clamp(0.0, (total - height).max(0.0));
    let mut list = col().size(Size::Fixed(width), Size::Fixed(height)).clip();
    if rows.is_empty() {
        let message = if state.scm().is_loading() {
            tr("scm.reading_repo")
        } else {
            tr("scm.no_changes")
        };
        return list.child(
            El::text(&message, FS_CAPTION, muted())
                .size(Size::Fixed(width - 24.0), Size::Fixed(LINE_H_SMALL))
                .absolute(24.0, 12.0),
        );
    }
    let mut y = 0.0_f32;
    let open = state.diff().map(|d| (d.path.as_str(), &d.source));
    for item in &rows {
        let h = item.height();
        if y + h > scroll && y < scroll + height {
            let el = match item {
                ScmRow::Section {
                    area,
                    count,
                    collapsed,
                } => section_header(state, width, *area, *count, *collapsed),
                ScmRow::Dir {
                    area,
                    path,
                    depth,
                    collapsed,
                } => dir_row(state, width, *area, path, *depth, *collapsed),
                ScmRow::Entry { entry, depth } => entry_row(state, width, entry, open, *depth),
                ScmRow::More { hidden, .. } => El::text(
                    tr_args(
                        "a11y_i18n.plural.scm.more_files",
                        &[("n", Arg::Usize(*hidden))],
                    ),
                    FS_CAPTION,
                    muted(),
                )
                .size(Size::Fixed(width - 40.0), Size::Fixed(h)),
            };
            let x = if matches!(item, ScmRow::More { .. }) {
                24.0
            } else {
                0.0
            };
            list = list.child(el.absolute(x, y - scroll));
        }
        y += h;
    }
    if total > height {
        let track = (height - 16.0).max(1.0);
        let thumb = thumb_len(track, height, total).round();
        let travel = (total - height).max(1.0);
        list = list.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            8.0,
            track,
            thumb,
            (track - thumb) * (scroll / travel),
        ));
    }
    list
}

fn section_header(state: &State, width: f32, area: ScmArea, count: usize, collapsed: bool) -> El {
    let key = format!("scm.section.{area:?}");
    let hovered = row_hovered(state, &key);
    let inner_w = width - 4.0 - 12.0;
    let mut actions = row()
        .gap(0.0)
        .align(Align::Center)
        .size(Size::Auto, Size::Fixed(CONTROL_COMPACT));
    let action = |suffix: &str, glyph: &'static str, label: &str| {
        glyph_button(
            state,
            &format!("{key}|{suffix}"),
            glyph,
            label,
            ICON_MD,
            muted(),
        )
    };
    match area {
        ScmArea::Staged => {
            actions = actions.child(
                action(
                    "unstage-all",
                    icons::svg(AppIcon::Minus),
                    &tr("scm.action.unstage_all"),
                )
                .on_press(|s: &mut State| s.scm_unstage_all()),
            );
        }
        ScmArea::Changes => {
            actions = actions
                .child(
                    action("discard-all", glyphs::UNDO, &tr("scm.action.discard_all"))
                        .on_press(|s: &mut State| s.scm_request_discard_area(ScmArea::Changes)),
                )
                .child(
                    action(
                        "stage-all",
                        icons::svg(AppIcon::Plus),
                        &tr("scm.action.stage_all"),
                    )
                    .on_press(|s: &mut State| s.scm_stage_area(ScmArea::Changes)),
                );
        }
        ScmArea::Untracked => {
            actions = actions
                .child(
                    action("delete-all", glyphs::TRASH, &tr("scm.action.delete_all"))
                        .on_press(|s: &mut State| s.scm_request_discard_area(ScmArea::Untracked)),
                )
                .child(
                    action(
                        "stage-all",
                        icons::svg(AppIcon::Plus),
                        &tr("scm.action.stage_all"),
                    )
                    .on_press(|s: &mut State| s.scm_stage_area(ScmArea::Untracked)),
                );
        }
        ScmArea::Conflicts => {
            actions = actions.child(
                action(
                    "stage-all",
                    icons::svg(AppIcon::Plus),
                    &tr("scm.action.stage_all"),
                )
                .on_press(|s: &mut State| s.scm_stage_area(ScmArea::Conflicts)),
            );
        }
        ScmArea::Branch => {}
    }
    let actions_w = match area {
        ScmArea::Staged | ScmArea::Conflicts => 24.0,
        ScmArea::Changes | ScmArea::Untracked => 48.0,
        ScmArea::Branch => 0.0,
    };
    let area_label = state.scm_area_label(area);
    let label = area_label.to_uppercase();
    let label_w = text_width(&label, FS_SMALL, true) + 2.0;
    let count_text = count.to_string();
    let count_w = medium_width(&count_text, FS_CAPTION) + 1.0;
    let chev_key = format!("scm.section.chev.{key}");
    let toggle = crate::view::widgets::press::Pressable::new(key, area_label).build(
        row()
            .checked(!collapsed)
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .padding(edges(SPACE_MD, 0.0, 0.0, 0.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(
                El::text(label, FS_SMALL, mix_alpha(fg_text(), 70.0, 255))
                    .semibold()
                    .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(count_text, FS_CAPTION, mix_alpha(fg_text(), 70.0, 255))
                    .medium()
                    .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(crate::view::widgets::disclosure_chevron(
                chev_key,
                !collapsed,
                ICON_MD,
                mix_alpha(fg_text(), 70.0, 255),
            )),
        move |s: &mut State| s.scm_toggle_section(area),
    );
    let head = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_COMPACT))
        .fill(if hovered {
            t().selected
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .padding(edges(0.0, 0.0, SPACE_XS, 0.0))
        .align(Align::Center)
        .child(toggle)
        .child(actions.size(Size::Fixed(actions_w), Size::Fixed(CONTROL_COMPACT)));
    col()
        .size(Size::Fixed(width), Size::Fixed(crate::state::SECTION_H))
        .padding(edges(SPACE_XS, SPACE_LG, SPACE_LG, SPACE_XS))
        .child(head)
}

fn open_area(source: &DiffSource, area: ScmArea) -> bool {
    matches!(
        (source, area),
        (DiffSource::Staged, ScmArea::Staged)
            | (DiffSource::Unstaged, ScmArea::Changes)
            | (DiffSource::Untracked, ScmArea::Untracked)
            | (
                DiffSource::Branch(_)
                    | DiffSource::Commit(_)
                    | DiffSource::Range { .. }
                    | DiffSource::Turn(_),
                ScmArea::Branch
            )
    )
}

fn dir_row(
    state: &State,
    width: f32,
    area: ScmArea,
    path: &str,
    depth: usize,
    collapsed: bool,
) -> El {
    let key = format!("scm.dir.{area:?}.{path}");
    let hovered = row_hovered(state, &key);
    let name = path.rsplit('/').next().unwrap_or(path);
    let indent = 8.0 + depth as f32 * 12.0;
    let label_path = path.to_owned();
    // Hover actions apply to every file under the folder (stage, unstage, discard).
    let mut actions = row()
        .gap(0.0)
        .align(Align::Center)
        .size(Size::Auto, Size::Fixed(CONTROL_COMPACT));
    let mut actions_w = 0.0;
    if hovered {
        let folder = path.to_owned();
        let btn = |suffix: &str, glyph: &'static str, label: String| {
            glyph_button(
                state,
                &format!("{key}|{suffix}"),
                glyph,
                &label,
                ICON_MD,
                muted(),
            )
        };
        match area {
            ScmArea::Staged => {
                actions = actions.child(
                    btn(
                        "unstage-folder",
                        icons::svg(AppIcon::Minus),
                        tr("scm.action.unstage_folder"),
                    )
                    .on_press(move |s: &mut State| s.scm_unstage_dir(&folder)),
                );
                actions_w = 24.0;
            }
            ScmArea::Changes | ScmArea::Untracked => {
                let (discard_folder, stage_folder) = (folder.clone(), folder);
                actions = actions
                    .child(
                        btn(
                            "discard-folder",
                            glyphs::UNDO,
                            tr("scm.action.discard_folder"),
                        )
                        .on_press(move |s: &mut State| {
                            s.scm_request_discard_dir(area, &discard_folder)
                        }),
                    )
                    .child(
                        btn(
                            "stage-folder",
                            icons::svg(AppIcon::Plus),
                            tr("scm.action.stage_folder"),
                        )
                        .on_press(move |s: &mut State| s.scm_stage_dir(area, &stage_folder)),
                    );
                actions_w = 48.0;
            }
            ScmArea::Conflicts | ScmArea::Branch => {}
        }
    }
    let name_w = (width - indent - 12.0 - 4.0 - 14.0 - 4.0 - 8.0 - actions_w).max(20.0);
    let shown = fit_middle(name, FS_SMALL, name_w, true);
    crate::view::widgets::press::Pressable::new(
        key.clone(),
        tr_args("scm.directory_aria", &[("path", Arg::Str(path))]),
    )
    .rest(if hovered {
        mix_alpha(t().selected, 40.0, 255)
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .checked(!collapsed)
            .size(Size::Fixed(width), Size::Fixed(crate::state::ROW_H))
            .padding(edges(indent, 0.0, SPACE_MD, 0.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(crate::view::widgets::disclosure_chevron(
                format!("scm.dir.chev.{key}"),
                !collapsed,
                ICON_SM,
                muted(),
            ))
            .child(El::icon(icons::svg(AppIcon::Folder), ICON_MD, muted()))
            .child(
                El::text(shown, FS_SMALL, fg_text())
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(actions),
        move |s: &mut State| s.scm_toggle_dir(area, &label_path),
    )
}

fn entry_row(
    state: &State,
    width: f32,
    entry: &ScmEntry,
    open: Option<(&str, &DiffSource)>,
    depth: usize,
) -> El {
    let key = format!("scm.row.{:?}.{}", entry.area, entry.path);
    let hovered = row_hovered(state, &key);
    let active =
        open.is_some_and(|(path, source)| path == entry.path && open_area(source, entry.area));
    let color = git_color(entry.kind);
    let (dir, name) = entry
        .path
        .rsplit_once('/')
        .map_or(("", entry.path.as_str()), |(d, n)| (d, n));
    let notes = state.scm().notes().count_for(&entry.path);
    // Right side: note count, line counts and the status letter, or the hover actions. Every
    // piece has a fixed width: an auto-sized row has none.
    let mut right_parts: Vec<(El, f32)> = Vec::with_capacity(5);
    let viewed = state.scm_is_viewed(entry);
    if (viewed || hovered) && entry.area != ScmArea::Conflicts {
        let (area, path) = (entry.area, entry.path.clone());
        let label = tr_args(
            if viewed {
                "forge.pr.files.unmark_viewed"
            } else {
                "forge.pr.files.mark_viewed"
            },
            &[("path", Arg::Str(&entry.path))],
        );
        right_parts.push((
            glyph_button(
                state,
                &format!("{key}|viewed"),
                icons::svg(AppIcon::Check),
                &label,
                ICON_MD,
                if viewed {
                    git_color(ScmKind::Added)
                } else {
                    muted()
                },
            )
            .checked(viewed)
            .on_press(move |s: &mut State| s.scm_toggle_viewed(area, &path)),
            24.0,
        ));
    }
    if hovered {
        let can_discard = matches!(entry.area, ScmArea::Changes | ScmArea::Untracked);
        if can_discard {
            let untracked = entry.area == ScmArea::Untracked;
            let (glyph, label, suffix) = if untracked {
                (glyphs::TRASH, tr("scm.action.delete"), "delete")
            } else {
                (glyphs::UNDO, tr("scm.action.discard"), "discard")
            };
            let (area, path) = (entry.area, entry.path.clone());
            right_parts.push((
                glyph_button(
                    state,
                    &format!("{key}|{suffix}"),
                    glyph,
                    &label,
                    ICON_MD,
                    muted(),
                )
                .on_press(move |s: &mut State| s.scm_request_discard(area, &path)),
                24.0,
            ));
        }
        match entry.area {
            ScmArea::Staged => {
                let (path, old) = (entry.path.clone(), entry.old_path.clone());
                right_parts.push((
                    glyph_button(
                        state,
                        &format!("{key}|unstage"),
                        icons::svg(AppIcon::Minus),
                        &tr("scm.action.unstage"),
                        ICON_MD,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.scm_unstage(&path, old.as_deref())),
                    24.0,
                ));
            }
            ScmArea::Changes | ScmArea::Untracked | ScmArea::Conflicts => {
                let path = entry.path.clone();
                right_parts.push((
                    glyph_button(
                        state,
                        &format!("{key}|stage"),
                        icons::svg(AppIcon::Plus),
                        &tr("scm.action.stage"),
                        ICON_MD,
                        muted(),
                    )
                    .on_press(move |s: &mut State| s.scm_stage(&path)),
                    24.0,
                ));
            }
            ScmArea::Branch => {}
        }
    } else {
        if notes > 0 {
            let text = notes.to_string();
            let text_w = text_width(&text, FS_CAPTION, false) + 1.0;
            let w = 12.0 + 2.0 + text_w;
            right_parts.push((
                row()
                    .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                    .gap(SPACE_2XS)
                    .align(Align::Center)
                    .child(El::icon(
                        icons::svg(AppIcon::MessageSquare),
                        ICON_SM,
                        muted(),
                    ))
                    .child(
                        El::text(text, FS_CAPTION, muted())
                            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
                w,
            ));
        }
        if let Some(label) = state.scm_submodule_label(&entry.path) {
            let w = text_width(&label, FS_CAPTION, false) + 2.0;
            right_parts.push((
                El::text(label, FS_CAPTION, muted())
                    .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
                w,
            ));
        }
        if let Some(label) = entry.conflict {
            let label = lumen_i18n::tr_source(label);
            let label = label.as_str();
            let w = medium_width(label, FS_CAPTION) + 2.0;
            right_parts.push((
                El::text(label, FS_CAPTION, t().danger)
                    .medium()
                    .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL)),
                w,
            ));
        } else {
            if let Some((added, removed)) = entry.counts.filter(|(a, r)| a + r > 0) {
                let mut counts = row().gap(SPACE_XS).align(Align::Center);
                let mut w = 0.0_f32;
                for (text, tone) in [
                    (format!("+{added}"), (added > 0).then_some(ScmKind::Added)),
                    (
                        ["\u{2212}", removed.to_string().as_str()].concat(),
                        (removed > 0).then_some(ScmKind::Deleted),
                    ),
                ] {
                    let Some(tone) = tone else { continue };
                    let tw = text_width(&text, FS_CAPTION, false) + 1.0;
                    if w > 0.0 {
                        w += 3.0;
                    }
                    w += tw;
                    counts = counts.child(
                        El::text(text, FS_CAPTION, git_color(tone))
                            .size(Size::Fixed(tw), Size::Fixed(LINE_H_SMALL)),
                    );
                }
                right_parts.push((counts.size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT)), w));
            }
            let letter = entry.kind.letter().to_string();
            right_parts.push((
                row()
                    .size(Size::Fixed(16.0), Size::Fixed(CONTROL_COMPACT))
                    .center()
                    .child(
                        El::text(letter, FS_CAPTION, color)
                            .bold()
                            .size(Size::Fixed(10.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                16.0,
            ));
        }
    }
    let gap = if hovered { 6.0 } else { 4.0 };
    let parts_w: f32 = right_parts.iter().map(|(_, w)| *w).sum::<f32>()
        + gap * right_parts.len().saturating_sub(1) as f32;
    let right_w = parts_w + 12.0;
    let mut right = row()
        .gap(gap)
        .align(Align::Center)
        .size(Size::Fixed(parts_w), Size::Fixed(CONTROL_COMPACT));
    for (part, _) in right_parts {
        right = right.child(part);
    }
    let indent = 20.0 + depth as f32 * 12.0;
    let name_budget = (width - indent - 14.0 - 12.0 - right_w).max(40.0);
    let shown_name = fit_middle(name, FS_SMALL, name_budget, false);
    let name_w = text_width(&shown_name, FS_SMALL, false) + 1.0;
    let dir_budget = (name_budget - name_w - 6.0).max(0.0);
    let mut label = row()
        .gap(SPACE_SM)
        .align(Align::Center)
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
        .clip();
    let name_ink = if viewed { muted() } else { fg_text() };
    label = label.child(fixed_label(&shown_name, FS_SMALL, name_ink, LINE_H_SMALL));
    if !state.scm().tree_mode() && !dir.is_empty() && dir_budget > 24.0 {
        let shown_dir = fit_middle(dir, FS_CAPTION, dir_budget, false);
        label = label.child(fixed_label(&shown_dir, FS_CAPTION, muted(), LINE_H_SMALL));
    }
    let entry_for_open = entry.clone();
    let selected = state.scm_is_selected(entry.area, &entry.path);
    let select_mode = hovered || selected || state.scm_depth().selection_len() > 0;
    let lead = if select_mode {
        super::source_control_bulk::select_box(state, &format!("{key}|select"), selected, color)
            .on_press({
                let (area, path) = (entry.area, entry.path.clone());
                move |s: &mut State| s.scm_select_toggle(area, &path)
            })
    } else {
        row()
            .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
            .justify(Justify::End)
            .align(Align::Center)
            .child(El::icon(
                icons::svg(extension_icon(&entry.path)),
                ICON_MD,
                color,
            ))
    };
    let mut row_el = crate::view::widgets::press::Pressable::new(
        key,
        format!("{} {}", entry.kind.letter(), entry.path),
    )
    .build(
        row()
            .checked(active)
            .size(Size::Fixed(width), Size::Fixed(crate::state::ROW_H))
            .padding(edges(indent - 10.0, 0.0, 0.0, 0.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(lead)
            .child(label),
        move |s: &mut State| s.scm_entry_press(&entry_for_open),
    );
    if active {
        row_el = row_el.fill(t().selected);
    } else if selected {
        row_el = row_el.fill(mix_alpha(t().selected, 70.0, 255));
    } else if hovered {
        row_el = row_el.fill(mix_alpha(t().selected, 40.0, 255));
    }
    row_el
        .child(right)
        .child(row().size(Size::Fixed(12.0), Size::Fixed(1.0)))
}

// ---- review notes shelf ----------------------------------------------------------------------

pub(super) fn notes_shelf_height(state: &State) -> f32 {
    let n = state.scm().notes().all().len();
    if n == 0 {
        return 0.0;
    }
    if !state.scm().notes_open() {
        return SHELF_HEAD_H + 1.0;
    }
    SHELF_HEAD_H
        + 1.0
        + n.min(SHELF_ROWS) as f32 * NOTE_ROW_H
        + if n > SHELF_ROWS { 20.0 } else { 0.0 }
        + 4.0
}

pub(super) fn notes_shelf(state: &State, width: f32, height: f32) -> El {
    let notes = state.scm().notes();
    let open = state.scm().notes_open();
    let unsent = notes.unsent();
    let total = notes.all().len();
    let total_text = total.to_string();
    let total_text_w = medium_width(&total_text, FS_CAPTION) + 1.0;
    let toggle_hover = is_hovered(state, "scm.notes.toggle");
    let send_label = if unsent > 0 {
        tr_args("scm.send_n", &[("n", Arg::Usize(unsent))])
    } else {
        tr("scm.sent")
    };
    let send_w = text_width(&send_label, FS_CAPTION, true) + 18.0;
    let send_text_w = text_width(&send_label, FS_CAPTION, false) + 1.0;
    let send_hover = is_hovered(state, "scm.notes.send") && unsent > 0;
    let mut head = row()
        .size(Size::Fixed(width), Size::Fixed(SHELF_HEAD_H))
        .padding(edges(SPACE_XS, SPACE_XS, SPACE_LG, SPACE_XS))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new("scm.notes.toggle", tr("scm.review_notes"))
                .rest(if toggle_hover {
                    t().selected
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(open)
                        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                        .radius(RADIUS_MD)
                        .padding(edges(SPACE_MD, 0.0, SPACE_XS, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(
                            El::text(
                                tr("scm.review_notes_upper"),
                                FS_SMALL,
                                mix_alpha(fg_text(), 70.0, 255),
                            )
                            .semibold()
                            .size(
                                Size::Fixed(
                                    text_width(&tr("scm.review_notes_upper"), FS_SMALL, true) + 2.0,
                                ),
                                Size::Fixed(LINE_H_SMALL),
                            ),
                        )
                        .child(
                            El::text(total_text, FS_CAPTION, muted())
                                .medium()
                                .size(Size::Fixed(total_text_w), Size::Fixed(LINE_H_SMALL)),
                        )
                        .child(crate::view::widgets::disclosure_chevron(
                            "scm.notes.chev",
                            open,
                            ICON_MD,
                            muted(),
                        )),
                    |s: &mut State| s.scm_toggle_notes_shelf(),
                ),
        );
    if notes.all().iter().any(|note| note.sent) {
        head = head.child(
            icon_button(
                state,
                AppIcon::Trash,
                "scm.notes.clear-sent",
                &tr("git.scm.clear_sent_notes"),
                ICON_SM,
                muted(),
            )
            .on_press(|s: &mut State| s.notes_clear_sent()),
        );
    }
    head = head
        .child(
            icon_button(
                state,
                AppIcon::Copy,
                "scm.notes.copy",
                &tr("scm.copy_notes"),
                ICON_SM,
                muted(),
            )
            .on_press(|s: &mut State| s.notes_copy()),
        )
        .child(
            crate::view::widgets::press::Pressable::new("scm.notes.send", tr("scm.send_notes"))
                .rest(if send_hover {
                    mix_alpha(t().wash, 50.0, t().wash.a)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(send_w), Size::Fixed(CONTROL_COMPACT))
                        .border(
                            crate::view::theme::over(t().border_raised, inspector_surface()),
                            1.0,
                        )
                        .radius(RADIUS_MD)
                        .center()
                        .child(
                            El::text(
                                &send_label,
                                FS_CAPTION,
                                if unsent > 0 { fg_text() } else { muted() },
                            )
                            .medium()
                            .size(Size::Fixed(send_text_w), Size::Fixed(LINE_H_SMALL)),
                        ),
                    |s: &mut State| s.notes_send(),
                ),
        );
    let mut shelf = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(hairline(divider_strong(), 1.0))
        .child(head);
    if open {
        for note in notes.all().iter().take(SHELF_ROWS) {
            shelf = shelf.child(note_row(state, width, note));
        }
        if total > SHELF_ROWS {
            shelf = shelf.child(
                El::text(
                    tr_args(
                        "a11y_i18n.plural.scm.more_notes",
                        &[("n", Arg::Usize(total - SHELF_ROWS))],
                    ),
                    FS_CAPTION,
                    muted(),
                )
                .size(Size::Fixed(width - 40.0), Size::Fixed(LINE_H_SMALL))
                .padding(edges(SPACE_XL, 0.0, 0.0, 0.0)),
            );
        }
    }
    shelf
}

fn note_row(state: &State, width: f32, note: &crate::state::ReviewNote) -> El {
    let key = format!("scm.note.{}", note.id);
    let hovered = row_hovered(state, &key);
    let base = note.path.rsplit('/').next().unwrap_or(&note.path);
    let chip = format!(
        "{}{}",
        if note.side == crate::state::NoteSide::Old {
            "−"
        } else {
            "L"
        },
        note.line
    );
    let chip_text_w = text_width(&chip, FS_CAPTION, false) + 1.0;
    let chip_w = chip_text_w + 9.0;
    let id = note.id;
    let sent_tag = tr("scm.sent_tag");
    let tag = if note.sent { sent_tag.as_str() } else { "" };
    let name = format!("{tag}{base} ·");
    let natural_w = text_width(&name, FS_CAPTION, false) + 1.0;
    let name_w = natural_w.min((width * 0.5).round());
    let shown_name = if natural_w <= name_w {
        name
    } else {
        fit_text(&name, FS_CAPTION, name_w, false)
    };
    let budget = (width - 16.0 - chip_w - 8.0 - 36.0 - name_w - SPACE_XS).max(40.0);
    let body = if note.body.contains('\n') {
        Cow::Owned(note.body.replace('\n', " "))
    } else {
        Cow::Borrowed(note.body.as_str())
    };
    let ink = if note.sent { muted() } else { fg_text() };
    let mut el = crate::view::widgets::press::Pressable::new(
        key.clone(),
        tr_args(
            "scm.note_aria",
            &[
                ("path", Arg::Str(&note.path)),
                ("line", Arg::I64(i64::from(note.line))),
            ],
        ),
    )
    .build(
        row()
            .size(Size::Fixed(width), Size::Fixed(NOTE_ROW_H))
            .padding(edges(SPACE_XL, 0.0, SPACE_MD, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(chip_w), Size::Fixed(LINE_H_SMALL))
                    .fill(mix_alpha(t().text_muted, 18.0, 255))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(chip, FS_CAPTION, muted())
                            .size(Size::Fixed(chip_text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .gap(SPACE_XS)
                    .child(
                        El::text(shown_name, FS_CAPTION, ink)
                            .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text(fit_text(&body, FS_CAPTION, budget, false), FS_CAPTION, ink)
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            ),
        move |s: &mut State| s.note_jump(id),
    );
    if hovered {
        el = el.fill(mix_alpha(t().selected, 40.0, 255)).child(
            glyph_button(
                state,
                &format!("{key}|note-delete"),
                glyphs::TRASH,
                &tr("scm.action.note_delete"),
                ICON_SM,
                muted(),
            )
            .on_press(move |s: &mut State| s.note_delete(id)),
        );
    }
    el
}

/// Width of a label painted medium: measured regular, its box cuts the last letter.
fn medium_width(text: &str, size: f32) -> f32 {
    text_width_px_weight(text, size, lumen_framework::FontWeight::Medium)
}
