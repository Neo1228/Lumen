//! The preview of what would change.

use super::*;
use crate::theme_tokens::{HAIRLINE, SPACE_MD_PLUS};
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::theme::ICON_MD;

pub(super) const PREVIEW_FILE_H: f32 = 28.0;

pub(super) const PREVIEW_NOTE_H: f32 = 18.0;

pub(super) enum PreviewItem<'a> {
    File {
        index: usize,
        file: &'a PreviewFile,
    },
    Hunk {
        hunk: &'a PreviewHunk,
    },
    Inline {
        line: &'a PreviewLine,
        digits: usize,
        lang: &'a str,
    },
    Split {
        left: Option<&'a PreviewLine>,
        right: Option<&'a PreviewLine>,
        digits: usize,
        lang: &'a str,
    },
    /// A row of a file path that its own line cannot hold.
    Path(&'a str),
    /// A row of what is known of a file that cannot be drawn.
    Fact(String),
    /// The row that opens such a file, as it is now.
    Open {
        index: usize,
        path: &'a str,
    },
    Note(String),
}

pub(super) const PREVIEW_OPEN_H: f32 = 28.0;

/// The rows that stand for the content of `file` no card draws, for a card `inner_w` wide.
/// Empty for a file shown whole.
pub(super) fn unseen_items(index: usize, file: &PreviewFile, inner_w: f32) -> Vec<PreviewItem<'_>> {
    let cells = ((inner_w - 12.0) / mono_width("0", FS_SMALL).max(1.0)).floor();
    let mut items: Vec<PreviewItem<'_>> = approval_unseen_rows(file)
        .iter()
        .flat_map(|text| approval_rows(text, cells.max(8.0) as usize))
        .map(|(_, row)| PreviewItem::Fact(row))
        .collect();
    if file
        .unseen
        .as_ref()
        .is_some_and(|unseen| unseen.before.is_some())
    {
        items.push(PreviewItem::Open {
            index,
            path: &file.path,
        });
    }
    items
}

/// The rows of one part of a diff being read: its file, its hunk and that many of the lines.
pub(super) fn part_items<'a>(
    preview: &'a ApprovalPreview,
    part: &'a DiffPart,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    let Some(file) = preview.files.get(part.file) else {
        return Vec::new();
    };
    // A single file's spelled-out path stands in for its row on the part that shows it.
    let path_is_row = preview.files.len() == 1 && file.unseen.is_none() && !part.path.is_empty();
    let mut items = Vec::new();
    if !path_is_row {
        items.push(PreviewItem::File {
            index: part.file,
            file,
        });
    }
    items.extend(part.path.iter().map(|row| PreviewItem::Path(row)));
    items.extend(unseen_items(part.file, file, inner_w));
    if let Some(hunk) = part.hunk.and_then(|number| file.hunks.get(number)) {
        items.push(PreviewItem::Hunk { hunk });
        let digits = diff_preview::hunk_digits(hunk);
        let lang = file_lang(&file.path);
        items.extend(
            part.lines
                .iter()
                .map(|line| PreviewItem::Inline { line, digits, lang }),
        );
    }
    items
}

/// The diff rows the card draws: the part being read, else the short form.
pub(super) fn shown_items<'a>(
    preview: &'a ApprovalPreview,
    split: bool,
    screen: Option<&'a DiffScreen>,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    match screen.and_then(|screen| screen.parts.get(screen.part?)) {
        Some(part) => part_items(preview, part, inner_w),
        // A card with no screen folds nothing away, so the usual bound is never reached.
        None => preview_items(
            preview,
            split,
            screen.map_or(APPROVAL_PREVIEW_LINES, |screen| screen.glance),
            inner_w,
        ),
    }
}

pub(super) fn preview_items<'a>(
    preview: &'a ApprovalPreview,
    split: bool,
    lines: usize,
    inner_w: f32,
) -> Vec<PreviewItem<'a>> {
    let mut items = Vec::new();
    let mut lines_left = lines;
    let mut files_shown = 0usize;
    // A hunk left out whole; a hunk shown in part says how many of its lines are left itself.
    let mut skipped_hunk = false;
    for (index, file) in preview.files.iter().enumerate() {
        if files_shown >= APPROVAL_PREVIEW_FILES || lines_left == 0 {
            break;
        }
        files_shown += 1;
        items.push(PreviewItem::File { index, file });
        items.extend(unseen_items(index, file, inner_w));
        let lang = file_lang(&file.path);
        for hunk in &file.hunks {
            if lines_left == 0 {
                skipped_hunk = true;
                break;
            }
            items.push(PreviewItem::Hunk { hunk });
            let digits = diff_preview::hunk_digits(hunk);
            if split {
                let pairs = diff_preview::split_pairs(hunk);
                let total = pairs.len();
                let shown = total.min(lines_left);
                for (left, right) in pairs.into_iter().take(shown) {
                    items.push(PreviewItem::Split {
                        left,
                        right,
                        digits,
                        lang,
                    });
                }
                lines_left -= shown;
                if shown < total {
                    items.push(PreviewItem::Note(tr_args(
                        "chat.approval.more_lines",
                        &[("count", Arg::Usize(total - shown))],
                    )));
                }
            } else {
                let total = hunk.lines.len();
                let shown = total.min(lines_left);
                for line in hunk.lines.iter().take(shown) {
                    items.push(PreviewItem::Inline { line, digits, lang });
                }
                lines_left -= shown;
                if shown < total {
                    items.push(PreviewItem::Note(tr_args(
                        "chat.approval.more_lines",
                        &[("count", Arg::Usize(total - shown))],
                    )));
                }
            }
        }
    }
    if files_shown < preview.files.len() {
        let hidden = preview.files.len() - files_shown;
        items.push(PreviewItem::Note(tr_args(
            "chat.approval.more_files",
            &[("count", Arg::Usize(hidden))],
        )));
    } else if skipped_hunk {
        items.push(PreviewItem::Note(tr("chat.approval.lines_hidden")));
    }
    if preview.truncated {
        items.push(PreviewItem::Note(tr("surfaces.approval.cut_short")));
    }
    items
}

pub(super) fn preview_items_h(items: &[PreviewItem<'_>]) -> f32 {
    items
        .iter()
        .map(|item| match item {
            PreviewItem::File { .. } => PREVIEW_FILE_H,
            PreviewItem::Hunk { .. } => diff_preview::PREVIEW_HUNK_H,
            PreviewItem::Inline { .. } | PreviewItem::Split { .. } => diff_preview::PREVIEW_LINE_H,
            PreviewItem::Path(_) | PreviewItem::Fact(_) | PreviewItem::Note(_) => PREVIEW_NOTE_H,
            PreviewItem::Open { .. } => PREVIEW_OPEN_H,
        })
        .sum()
}

pub(super) fn preview_announce(preview: &ApprovalPreview, split: bool) -> Vec<String> {
    let mut out = Vec::new();
    for file in preview.files.iter().take(3) {
        let kind = match file.kind {
            ChangeKind::Added => tr("chat.approval.new_file"),
            ChangeKind::Modified => tr("chat.approval.changed"),
            ChangeKind::Deleted => tr("chat.approval.deleted"),
        };
        out.push(tr_args(
            "chat.approval.kind_stats",
            &[
                ("kind", Arg::Str(&kind)),
                (
                    "path",
                    Arg::Str(&lumen_core::visible::reveal(&approval_file_name(file))),
                ),
                (
                    "added",
                    Arg::Usize(usize::try_from(file.added).unwrap_or(0)),
                ),
                (
                    "removed",
                    Arg::Usize(usize::try_from(file.removed).unwrap_or(0)),
                ),
            ],
        ));
        out.extend(approval_unseen_rows(file));
    }
    if preview.files.len() > 3 {
        out.push(tr_args(
            "chat.approval.more_files",
            &[("count", Arg::Usize(preview.files.len() - 3))],
        ));
    }
    out.push(if split {
        tr("chat.approval.split_diff")
    } else {
        tr("chat.approval.inline_diff")
    });
    out
}

pub(super) fn mini_label_width(label: &str) -> f32 {
    (text_width_px(label, FS_MICRO, true) + 12.0).ceil()
}

pub(super) struct PreviewCard<'a> {
    pub(super) title_text: &'a str,
    pub(super) extra: &'a str,
    pub(super) ctx: ContextBlock,
    pub(super) footer: El,
    pub(super) cancel: El,
    pub(super) screen: Option<&'a DiffScreen>,
    /// Height the preview has.
    pub(super) view_h: f32,
    pub(super) badge: Option<El>,
}

/// Width of the rows inside a preview card: the card border and its 9px padding on each side.
pub(super) fn inner_width(chat_w: f32) -> f32 {
    (chat_w - 20.0).max(160.0)
}

/// Rows of diff that keep the card's hunk, controls and footer inside the window; `around` is
/// the height of what shares the dock with it and `preview_room` what the preview may take.
/// A short window gives up the transcript before it goes under [`PART_ROWS_MIN`] rows.
pub(super) fn part_rows(state: &State, around: f32, preview_room: f32) -> usize {
    // Window chrome, the transcript's floor and the working line, then the card without its rows.
    const TAKEN: f32 = 332.0;
    let line = diff_preview::PREVIEW_LINE_H;
    let comfortable = ((state.panels().viewport.1 - TAKEN - around) / line).floor();
    // The file row, the hunk header and the part controls frame the lines of a part.
    let frame = PREVIEW_FILE_H + diff_preview::PREVIEW_HUNK_H + reading::NAV_H;
    let fit = ((preview_room - frame) / line).floor().max(2.0);
    let rows = comfortable.max(fit.min(PART_ROWS_MIN)).min(fit);
    (rows as usize).min(state.approval_rows_at_once())
}

/// The paging of a diff the card folds, `glance` lines in the short form and `rows` in a part.
pub(super) fn preview_screen(
    state: &State,
    id: u64,
    preview: &ApprovalPreview,
    inner_w: f32,
    glance: usize,
    rows: usize,
) -> Option<DiffScreen> {
    let code_w = mono_width("0", 12.0).max(1.0);
    let micro_w = mono_width("0", FS_MICRO).max(1.0);
    let cells = |hunk: &PreviewHunk| {
        let budget = inline_budget(inner_w, micro_w, diff_preview::hunk_digits(hunk));
        ((budget / code_w).floor() as usize).max(8)
    };
    // A part of a file that cannot be drawn whole keeps room for what is said about it.
    let said = preview
        .files
        .iter()
        .map(|file| unseen_items(0, file, inner_w).len())
        .max()
        .unwrap_or(0);
    let rows = rows.saturating_sub(said).max(2);
    let buttons = preview.files.len() > 1;
    let path_w = path_width(inner_w, buttons);
    let path_cells = (path_w / mono_width("0", FS_SMALL).max(1.0)).floor() as usize;
    let room = DiffRoom {
        glance,
        rows,
        width: inner_w as usize,
        cells: &cells,
        path_cells,
    };
    diff_screen(state, id, preview, &room)
}

/// Width left for a file's path in its row, after its status, counts and file buttons.
pub(super) fn path_width(inner_w: f32, has_file_buttons: bool) -> f32 {
    let compact_file = inner_w < 360.0;
    let (deny_w, allow_w) = file_button_widths();
    let buttons_sum = if has_file_buttons {
        deny_w + allow_w
    } else {
        0.0
    };
    let child_count: f32 =
        1.0 + if compact_file { 0.0 } else { 2.0 } + if has_file_buttons { 2.0 } else { 0.0 };
    let gaps_w = (child_count - 1.0).max(0.0) * 6.0;
    let fixed_w = if compact_file {
        0.0
    } else {
        48.0 + diff_preview::PREVIEW_COUNTS_W
    } + buttons_sum;
    (inner_w - 10.0 - gaps_w - fixed_w).max(0.0)
}

/// One width per button column, so the file and hunk rows line up on both edges.
pub(super) fn file_button_widths() -> (f32, f32) {
    let column = |file_key: &str, hunk_key: &str| {
        crate::view::widgets::column_width(&[&tr(file_key), &tr(hunk_key)], mini_label_width)
    };
    (
        column("chat.approval.deny_file", "chat.approval.skip"),
        column("chat.approval.allow_file", "shell_ux.approval.allow_hunk"),
    )
}

/// With one file the footer already answers for it; a second pair would only repeat those
/// buttons.
pub(super) fn has_file_buttons(preview: &ApprovalPreview, file: &PreviewFile) -> bool {
    !preview.truncated && file.unseen.is_none() && !file.hunks.is_empty() && preview.files.len() > 1
}

/// Whether the card draws less than all of the diff: a row or a path shortened at this width,
/// or lines a short window leaves out.
pub(super) fn preview_is_cut(
    preview: &ApprovalPreview,
    split: bool,
    inner_w: f32,
    glance: usize,
) -> bool {
    let code_w = mono_width("0", 12.0).max(1.0);
    let micro_w = mono_width("0", FS_MICRO).max(1.0);
    // A short window draws fewer lines than the usual bound.
    let lines: usize = preview
        .files
        .iter()
        .flat_map(|file| &file.hunks)
        .map(|hunk| hunk.lines.len())
        .sum();
    lines > glance
        || preview_items(preview, split, glance, inner_w)
            .iter()
            .any(|item| match item {
                PreviewItem::File { file, .. } => {
                    mono_width(&file.path, FS_SMALL)
                        > path_width(inner_w, has_file_buttons(preview, file))
                }
                PreviewItem::Inline { line, digits, .. } => {
                    line_is_cut(&line.text, inline_budget(inner_w, micro_w, *digits), code_w)
                }
                PreviewItem::Split {
                    left,
                    right,
                    digits,
                    ..
                } => {
                    let gutter = (micro_w * *digits as f32 + 12.0).ceil();
                    let half_w = ((inner_w - 1.0) / 2.0).floor();
                    let budget = (half_w - gutter - 10.0).max(20.0);
                    [left, right]
                        .into_iter()
                        .flatten()
                        .any(|line| line_is_cut(&line.text, budget, code_w))
                }
                PreviewItem::Hunk { .. }
                | PreviewItem::Path(_)
                | PreviewItem::Fact(_)
                | PreviewItem::Open { .. }
                | PreviewItem::Note(_) => false,
            })
}

/// Whether `text` overruns a code cell of `budget` px: hidden characters shown, tabs four wide,
/// wide characters two.
pub(super) fn line_is_cut(text: &str, budget: f32, char_w: f32) -> bool {
    let columns: usize = lumen_core::visible::reveal(text.trim_end_matches(['\n', '\r']))
        .chars()
        .map(|c| match c {
            '\t' => 4,
            c if c.is_ascii() => 1,
            _ => 2,
        })
        .sum();
    columns > ((budget / char_w).floor().max(1.0)) as usize
}

/// Approval card for a file-editing tool: real diff rows in inline or split layout, with
/// per-file and per-hunk approve/deny toggles. The bottom buttons approve the selection or deny all.
pub(super) fn approval_card_preview(
    mut card: El,
    state: &State,
    chat_w: f32,
    id: u64,
    preview: &ApprovalPreview,
    parts: PreviewCard<'_>,
) -> El {
    let PreviewCard {
        title_text,
        extra,
        ctx,
        footer,
        cancel,
        screen,
        view_h,
        badge,
    } = parts;
    let split = state.approval_layout_split(id);
    let reading = screen.is_some_and(|screen| screen.part.is_some());
    // Card border 1 + the 9px padding of the preview card, on each side: tinted rows sit at an
    // even 10px inset.
    let inner_w = inner_width(chat_w);
    let items = shown_items(preview, split, screen, inner_w);
    let items_h = preview_items_h(&items);
    // The part controls stay put under the rows; the rows scroll when they do not fit.
    let nav_h = screen.map_or(0.0, |screen| screen.nav.height());
    let rows_view = (view_h - nav_h).max(0.0).min(items_h);
    let scrolled = state.report_approval_body(id, items_h, rows_view);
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
    let has_layout = !reading && preview.files.iter().any(|file| !file.hunks.is_empty());
    let layout_w = if has_layout {
        mini_label_width(&layout_label)
    } else {
        0.0
    };
    // What the glyph, the two buttons, the badge and the four gaps leave the title.
    let title_room = inner_w - 14.0 - 4.0 * SPACE_SM - layout_w - badge_w - stop_run_width();
    let header_title = fit_text(title_text, FS_BODY, title_room.max(24.0), true);
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(shield_icon(dim(), ICON_MD))
        .child(
            sized_label(
                header_title,
                FS_BODY,
                fg_body(),
                20.0,
                FontWeight::Medium,
                true,
            )
            .size(Size::Grow(1.0), Size::Fixed(20.0)),
        )
        .child(if has_layout { layout_button } else { row() })
        .child(badge.unwrap_or_else(|| row().size(Size::Fixed(0.0), Size::Fixed(1.0))))
        .child(cancel);
    let mut body = col()
        .size(Size::Fixed(inner_w), Size::Fixed(items_h))
        .gap(0.0);
    let mut editable = !preview.truncated;
    let (deny_w, allow_w) = file_button_widths();
    for entry in items {
        match entry {
            PreviewItem::File { index, file } => {
                // What is not all shown is allowed or denied whole.
                editable = !preview.truncated && file.unseen.is_none();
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
                let has_file_buttons = has_file_buttons(preview, file);
                let path_w = path_width(inner_w, has_file_buttons);
                let mut file_row = row()
                    .key(format!("approval.path.{id}.{index}"))
                    .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_FILE_H))
                    .fill(mix_alpha(t().foreground, 9.0, 255))
                    .padding(edges(SPACE_SM, 0.0, SPACE_XS, 0.0))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(
                        El::text(
                            crate::view::text::fit_mono_left(
                                &approval_file_name(file),
                                FS_SMALL,
                                path_w,
                            ),
                            FS_SMALL,
                            fg_text(),
                        )
                        .medium()
                        .size(Size::Fixed(path_w), Size::Fixed(18.0)),
                    );
                if !compact_file {
                    file_row = file_row
                        .child(
                            El::text(lumen_i18n::tr_source(kind_label), FS_MICRO, muted())
                                .size(Size::Fixed(48.0), Size::Fixed(16.0)),
                        )
                        .child(El::text(counts, FS_MICRO, muted()).size(
                            Size::Fixed(diff_preview::PREVIEW_COUNTS_W),
                            Size::Fixed(16.0),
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
                body = body.child(file_row);
            }
            PreviewItem::Hunk { hunk } => {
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
                let hunk_row = if editable {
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
                    diff_preview::hunk_header(
                        inner_w,
                        &hunk.header,
                        added,
                        removed,
                        action,
                        action_w,
                    )
                } else {
                    diff_preview::hunk_header(inner_w, &hunk.header, added, removed, row(), 0.0)
                };
                body = body.child(hunk_row);
            }
            PreviewItem::Inline { line, digits, lang } => {
                body = body.child(diff_preview::inline_row(state, line, inner_w, lang, digits));
            }
            PreviewItem::Split {
                left,
                right,
                digits,
                lang,
            } => {
                body = body.child(diff_preview::split_row(left, right, inner_w, lang, digits));
            }
            PreviewItem::Path(path) => {
                body = body.child(
                    El::mono(path.to_owned(), FS_SMALL, fg_text())
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                        .padding(edges(SPACE_SM, 0.0, 0.0, 0.0)),
                );
            }
            PreviewItem::Fact(text) => {
                body = body.child(
                    El::mono(text, FS_SMALL, fg_text())
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                        .padding(edges(SPACE_SM, 0.0, 0.0, 0.0)),
                );
            }
            PreviewItem::Open { index, path } => {
                let label = tr("surfaces.approval.unseen_open");
                let path = path.to_owned();
                body = body.child(
                    row()
                        .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_OPEN_H))
                        .padding(edges(SPACE_SM, 0.0, 0.0, 0.0))
                        .align(Align::Center)
                        .child(
                            crate::view::widgets::controls::Button::new(
                                ButtonSpec::new(&format!("approval.open.{id}.{index}"), &label)
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm24)
                                    .width((text_width_px(&label, FS_SMALL, true) + 24.0).ceil()),
                            )
                            .on_press(move |s: &mut State| s.open_unseen_file(id, &path))
                            .build(state),
                        ),
                );
            }
            PreviewItem::Note(text) => {
                body = body.child(
                    El::text(
                        fit_text(&text, FS_TINY, inner_w - 12.0, false),
                        FS_TINY,
                        muted(),
                    )
                    .size(Size::Fixed(inner_w), Size::Fixed(PREVIEW_NOTE_H))
                    .padding(edges(SPACE_SM, 0.0, 0.0, 0.0)),
                );
            }
        }
    }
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
    let preview_h = rows_view + nav_h;
    let mut body = col()
        .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
        .gap(0.0)
        .child(viewport);
    if let Some(screen) = screen {
        for el in screen
            .nav
            .elements(state, FS_SMALL, t().chat_code_foreground, 6.0)
        {
            body = body.child(el);
        }
    }
    let body_h =
        8.0 + 24.0 + 6.0 + preview_h + ctx.height() + if extra.is_empty() { 0.0 } else { 26.0 };
    let mut col_body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .padding(edges(SPACE_MD_PLUS, SPACE_MD, SPACE_MD_PLUS, 0.0))
        .child(header)
        .child(blank(6.0))
        .child(body);
    for el in ctx.rows(20.0) {
        col_body = col_body.child(el);
    }
    if !extra.is_empty() {
        col_body = col_body
            .child(blank(6.0))
            .child(fixed_label(extra, FS_BODY, dim(), 20.0));
    }
    // The footer sits outside the padded column, so its divider spans the card like the others.
    card = card
        .padding(Edges::all(HAIRLINE))
        .child(col_body)
        .child(blank(8.0))
        .child(footer);
    card
}
