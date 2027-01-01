//! The header and rows of the change preview.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, CONTROL_INNER, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_BODY,
    LINE_H_SMALL, SPACE_SM, SPACE_XS, dim, edges, fg_body, fg_text, muted,
};

/// Glyph, title, badge, "Choose parts" and Stop. The layout switch and the answers of each file
/// and hunk come with the choosing: the card asks one question until then.
pub(super) fn preview_header(
    state: &State,
    (id, split, has_layout, has_parts): (u64, bool, bool, bool),
    (title_text, inner_w): (&str, f32),
    badge: Option<El>,
    cancel: El,
) -> El {
    let choosing = has_parts && state.approval_chooses_parts(id);
    // A change with one part has nothing to choose, so its switch stays in reach.
    let has_layout = has_layout && (choosing || !has_parts);
    let parts_key = format!("approval.parts.{id}");
    let parts_label = tr("permission.card.choose_parts");
    let parts_button = diff_preview::mini_button(
        state,
        parts_key.clone(),
        &parts_label,
        choosing,
        false,
        mini_label_width(&parts_label),
        is_hovered(state, &parts_key),
    )
    .on_press(move |s: &mut State| s.toggle_approval_parts(id));
    let layout_key = format!("approval.layout.{id}");
    let layout_label = if split {
        tr("chat.approval.inline")
    } else {
        tr("chat.approval.split")
    };
    let layout_button = diff_preview::mini_button(
        state,
        layout_key.clone(),
        &layout_label,
        false,
        false,
        mini_label_width(&layout_label),
        is_hovered(state, &layout_key),
    )
    .on_press(move |s: &mut State| s.toggle_approval_layout(id));
    let badge_w = badge.as_ref().map_or(0.0, |el| match el.style.width {
        Size::Fixed(width) => width,
        _ => 0.0,
    });
    // A diff being read part by part is laid out inline; with no hunk there is no layout.
    let layout_w = if has_layout {
        mini_label_width(&layout_label)
    } else {
        0.0
    };
    let parts_w = if has_parts {
        mini_label_width(&parts_label)
    } else {
        0.0
    };
    // What the glyph, the buttons, the badge and the gaps leave the title.
    let title_room =
        inner_w - 14.0 - 5.0 * SPACE_SM - layout_w - parts_w - badge_w - stop_run_width();
    let header_title = fit_text(title_text, FS_BODY, title_room.max(24.0), true);
    row()
        .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(shield_icon(dim(), ICON_MD))
        .child(
            sized_label(
                header_title,
                FS_BODY,
                fg_body(),
                LINE_H_BODY,
                FontWeight::Medium,
            )
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER)),
        )
        .child(badge.unwrap_or_else(|| row().size(Size::Fixed(0.0), Size::Fixed(1.0))))
        .child(if has_layout { layout_button } else { row() })
        .child(if has_parts { parts_button } else { row() })
        .child(cancel)
}

/// A file of the change, with its own allow and deny when it has parts to choose.
pub(super) fn file_row(
    state: &State,
    preview: &ApprovalPreview,
    (id, index): (u64, usize),
    file: &PreviewFile,
    (inner_w, deny_w, allow_w): (f32, f32, f32),
) -> El {
    // What is not all shown is allowed or denied whole.
    let hunk_ids: Vec<String> = file.hunks.iter().map(|hunk| hunk.id.clone()).collect();
    let all_denied = !hunk_ids.is_empty()
        && hunk_ids
            .iter()
            .all(|hunk| state.approval_hunk_denied(id, hunk));
    let any_denied = hunk_ids
        .iter()
        .any(|hunk| state.approval_hunk_denied(id, hunk));
    let kind_label = match file.kind {
        ChangeKind::Added => "new",
        ChangeKind::Modified => "modified",
        ChangeKind::Deleted => "deleted",
    };
    // Lines of content that is not drawn are not counted.
    let counts = if file.unseen.is_some() {
        String::new()
    } else {
        format!("+{} −{}", file.added, file.removed)
    };
    // A long path keeps its tail (the file name); the full path stays in the
    // tooltip and in the text read through before allowing.
    let compact_file = inner_w < 360.0;
    let has_file_buttons = has_file_buttons(preview, file, state.approval_chooses_parts(id));
    let path_w = path_width(inner_w, has_file_buttons);
    let mut file_row = row()
        .key(format!("approval.path.{id}.{index}"))
        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_FILE_H))
        .fill(mix_alpha(t().text, 9.0, 255))
        .padding(edges(SPACE_SM, 0.0, SPACE_XS, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            El::text(
                crate::view::text::fit_mono_left(&approval_file_name(file), FS_SMALL, path_w),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .size(Size::Fixed(path_w), Size::Fixed(LINE_H_SMALL)),
        );
    if !compact_file {
        file_row = file_row
            .child(
                El::text(lumen_i18n::tr_source(kind_label), FS_CAPTION, muted())
                    .size(Size::Fixed(48.0), Size::Fixed(LINE_H_SMALL)),
            )
            .child(El::text(counts, FS_CAPTION, muted()).size(
                Size::Fixed(diff_preview::PREVIEW_COUNTS_W),
                Size::Fixed(LINE_H_SMALL),
            ));
    }
    if has_file_buttons {
        let deny_key = format!("approval.file.{id}.{index}.deny");
        let allow_key = format!("approval.file.{id}.{index}.allow");
        let deny_ids = hunk_ids.clone();
        let allow_ids = hunk_ids;
        let deny_btn = diff_preview::mini_button(
            state,
            deny_key.clone(),
            &tr("chat.approval.deny_file"),
            all_denied,
            true,
            deny_w,
            is_hovered(state, &deny_key),
        )
        .size(
            Size::Fixed(deny_w),
            Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
        )
        .on_press(move |s: &mut State| s.set_approval_file(id, &deny_ids, false));
        let allow_btn = diff_preview::mini_button(
            state,
            allow_key.clone(),
            &tr("chat.approval.allow_file"),
            !any_denied,
            false,
            allow_w,
            is_hovered(state, &allow_key),
        )
        .size(
            Size::Fixed(allow_w),
            Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
        )
        .on_press(move |s: &mut State| s.set_approval_file(id, &allow_ids, true));
        file_row = file_row.child(deny_btn).child(allow_btn);
    }
    file_row
}

/// The heading of one hunk, with its skip and allow while it can be chosen.
pub(super) fn hunk_row(
    state: &State,
    id: u64,
    hunk: &PreviewHunk,
    editable: bool,
    (inner_w, deny_w, allow_w): (f32, f32, f32),
) -> El {
    let added = hunk
        .lines
        .iter()
        .filter(|line| line.kind == ChangeKindLine::Added)
        .count() as u32;
    let removed = hunk
        .lines
        .iter()
        .filter(|line| line.kind == ChangeKindLine::Removed)
        .count() as u32;
    let denied = state.approval_hunk_denied(id, &hunk.id);

    if editable {
        let skip_key = format!("approval.hunk.{id}.{}.skip", hunk.id);
        let allow_key = format!("approval.hunk.{id}.{}.allow", hunk.id);
        let skip_label = tr("chat.approval.skip");
        let allow_label = tr("shell_ux.approval.allow_hunk");
        let action_w = deny_w + allow_w + 6.0;
        let hunk_id = hunk.id.clone();
        let skip = diff_preview::mini_button(
            state,
            skip_key.clone(),
            &skip_label,
            denied,
            denied,
            deny_w,
            is_hovered(state, &skip_key),
        )
        .size(
            Size::Fixed(deny_w),
            Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
        )
        .on_press(move |s: &mut State| {
            s.set_approval_hunk_denied(id, &hunk_id, true);
        });
        let allow_id = hunk.id.clone();
        let allow = diff_preview::mini_button(
            state,
            allow_key.clone(),
            &allow_label,
            !denied,
            false,
            allow_w,
            is_hovered(state, &allow_key),
        )
        .size(
            Size::Fixed(allow_w),
            Size::Fixed(diff_preview::PREVIEW_BUTTON_H),
        )
        .on_press(move |s: &mut State| {
            s.set_approval_hunk_denied(id, &allow_id, false);
        });
        let action = row()
            .size(
                Size::Fixed(action_w),
                Size::Fixed(diff_preview::PREVIEW_HUNK_H),
            )
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(skip)
            .child(allow);
        diff_preview::hunk_header(inner_w, &hunk.header, added, removed, action, action_w)
    } else if denied {
        let word = tr("permission.card.skipped");
        let width = text_width_px(&word, FS_CAPTION, true).ceil() + 1.0;
        let tag =
            El::text(word, FS_CAPTION, muted()).size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL));
        diff_preview::hunk_header(inner_w, &hunk.header, added, removed, tag, width)
    } else {
        diff_preview::hunk_header(inner_w, &hunk.header, added, removed, row(), 0.0)
    }
}

pub(super) fn preview_viewport(
    body: El,
    id: u64,
    (inner_w, items_h): (f32, f32),
    (rows_view, scrolled): (f32, f32),
) -> El {
    let mut viewport = col()
        .key(format!("approval.preview.{id}"))
        .size(Size::Fixed(inner_w), Size::Fixed(rows_view))
        .clip()
        .child(body.absolute(0.0, -scrolled));
    if items_h > rows_view {
        let thumb_h = thumb_len(rows_view, rows_view, items_h);
        let thumb_y = (rows_view - thumb_h) * (scrolled / (items_h - rows_view));
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            inner_w - 6.0,
            0.0,
            rows_view,
            thumb_h,
            thumb_y,
        ));
    }
    viewport
}
