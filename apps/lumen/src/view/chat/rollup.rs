//! The changed-files rollup card under a settled agent turn (`NativeChatTurnDiffRollup.tsx`):
//! a bordered card with the turn's file list and `+/-` stats, a chevron per file that unfolds the
//! file's real line diff (read from the turn's checkpoint snapshots), and the turn actions
//! Review and Restore files.

use crate::icons::{self, AppIcon};
use crate::state::ScmKind;
use crate::state::{FileAction, State};
use crate::theme_tokens::{SPACE_2XL, SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::diff_preview;
use crate::view::inspector::source_control::git_color;
use crate::view::prelude::*;
use crate::view::text::{
    file_lang, fit_mono_head, fit_text, mono_width, text_width_px, wrap_to_width,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, code_bg, code_border, dim, edges, fg_body, muted, wash,
};
use crate::view::theme::{ICON_MD, RADIUS_XS};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{blank, fixed_label, is_hovered};
use lumen_i18n::Arg;

/// Files listed before "Show N more" (`NATIVE_CHAT_TURN_DIFF_FILE_LIMIT`).
const FILE_LIMIT: usize = 20;
/// Card `rounded-lg border p-2`.
const CARD_RADIUS: f32 = 10.0;
const CARD_PAD: f32 = SPACE_MD;
const BORDER: f32 = 1.0;
/// Header `px-1 pb-1` around one 16px text line.
const HEADER_H: f32 = 24.0;
/// Space between the header's actions and the first file row.
const HEADER_GAP: f32 = SPACE_MD;
const HEADER_PAD_X: f32 = SPACE_XS;
/// File row `h-6`, `space-y-0.5`; the chevron button beside it is 24px.
const ROW_H: f32 = 24.0;
const ROW_GAP: f32 = SPACE_2XS;
const CHEVRON_W: f32 = 24.0;
/// Type badge `size-5 rounded` inside `pl-1.5 pr-2 gap-2`.
const BADGE: f32 = 20.0;
const ROW_PAD_L: f32 = SPACE_SM;
const ROW_PAD_R: f32 = SPACE_MD;
const ROW_INNER_GAP: f32 = SPACE_MD;
/// Unfolded file: `pl-2`, the card header (`min-h-6.5`) with `my-1`, the diff box `ml-6 mt-1`.
const FOLD_INDENT: f32 = 8.0;
const FOLD_MARGIN: f32 = 4.0;
const FOLD_HEADER_H: f32 = 26.0;
const BODY_INDENT: f32 = 24.0;
const BODY_PAD_Y: f32 = 5.0;
const HUNK_GAP: f32 = SPACE_MD;
const MORE_ROW_H: f32 = 20.0;
const MAX_BODY_LINES: usize = 60;
const SHOW_MORE_H: f32 = 24.0;
const CONFIRM_H: f32 = 28.0;
const WARNING_LINE_H: f32 = 18.0;

/// What the layout cache must see change: the turn, its file count, the restore prompt and every
/// unfolded file.
pub(in crate::view) fn signature(state: &State, session_id: &str, index: usize) -> u64 {
    let Some(turn) = state.turn_checkpoint(session_id, index) else {
        return 0;
    };
    let mut hash = turn.id.wrapping_mul(0x9e37_79b9) ^ ((turn.files.len() as u64) << 17);
    // The undo button's words depend on whether a later turn changed files.
    hash ^= u64::from(state.turn_has_later_changes(turn.id)) << 1;
    if let Some(rewind) = state
        .pending_file_rewind()
        .filter(|pending| pending.target_turn == Some(turn.id))
    {
        hash ^= 1;
        hash ^= (state.restore_changed_warning().map_or(0, |text| text.len()) as u64) << 33;
        hash ^= (rewind.paths.len() as u64) << 49 ^ u64::from(rewind.undo) << 2;
    }
    for n in 0..turn.files.len() {
        if state.is_detail_expanded(&file_key(session_id, index, n)) {
            hash ^= 0x51ed_270b_u64.wrapping_mul(n as u64 + 2);
            if let Some(file) = turn.files.get(n)
                && state.is_detail_expanded(&fold_key(turn.id, &file.path))
            {
                hash ^= 0x2545_f491_u64.wrapping_mul(n as u64 + 3);
            }
        }
    }
    if state.is_detail_expanded(&all_key(session_id, index)) {
        hash ^= 2;
    }
    hash
}

fn file_key(session_id: &str, index: usize, n: usize) -> String {
    format!("{session_id}:{index}:roll.{n}")
}

/// Detail key of the unfolded card header whose body is folded away again.
fn fold_key(turn_id: u64, path: &str) -> String {
    format!("roll.fold.{turn_id}.{path}")
}

/// The file's diff as unified text (`+`, `-` and a space per line), for the copy button.
fn diff_text(file: &lumen_provider::PreviewFile) -> String {
    let mut out = String::new();
    for hunk in &file.hunks {
        for line in &hunk.lines {
            out.push(match line.kind {
                lumen_provider::ChangeKindLine::Added => '+',
                lumen_provider::ChangeKindLine::Removed => '-',
                lumen_provider::ChangeKindLine::Context => ' ',
            });
            out.push_str(&line.text);
            out.push('\n');
        }
    }
    out
}

fn all_key(session_id: &str, index: usize) -> String {
    format!("{session_id}:{index}:roll.all")
}

fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(at) => (&path[at + 1..], &path[..=at]),
        None => (path, ""),
    }
}

/// The uppercased extension (`MD`, `TS`), or `FILE` without one (`nativeChatFileType`).
fn file_type(path: &str) -> String {
    let name = split_path(path).0;
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => name[dot + 1..].to_uppercase(),
        _ => "FILE".to_owned(),
    }
}

/// `+a −r` in the diff colours at `size`; returns the element and its width.
fn counts(added: u32, removed: u32, size: f32, line_h: f32, top: f32) -> (El, f32) {
    let plus = format!("+{added}");
    let minus = format!("\u{2212}{removed}");
    let gap = text_width_px(" ", size, false).ceil();
    let (pw, mw) = (
        text_width_px(&plus, size, false).ceil() + 1.0,
        text_width_px(&minus, size, false).ceil() + 1.0,
    );
    let el = row()
        .size(Size::Fixed(pw + gap + mw), Size::Fixed(line_h))
        .gap(gap)
        .align(Align::Center)
        .child(
            El::text(plus, size, git_color(ScmKind::Added))
                .size(Size::Fixed(pw), Size::Fixed(line_h))
                .padding(edges(0.0, top, 0.0, 0.0)),
        )
        .child(
            El::text(minus, size, git_color(ScmKind::Deleted))
                .size(Size::Fixed(mw), Size::Fixed(line_h))
                .padding(edges(0.0, top, 0.0, 0.0)),
        );
    (el, pw + gap + mw)
}

fn row_button_fill(hovered: bool) -> Color {
    if hovered {
        t().accent
    } else {
        Color::TRANSPARENT
    }
}

/// The unfolded diff of one file: the card header and the bordered line box (or a note when the
/// snapshots hold no text). Returns the element and its height.
fn fold_content(
    state: &State,
    turn_id: u64,
    file: &crate::state::TurnChange,
    width: f32,
) -> (f32, El) {
    let verb = match file.action {
        FileAction::Added => tr("chat.turn_diff.created"),
        FileAction::Deleted => tr("chat.turn_diff.deleted_verb"),
        FileAction::Modified => tr("chat.turn_diff.edited"),
    };
    let (name, _) = split_path(&file.path);
    let name = &*lumen_core::visible::reveal(name);
    let (counts_el, counts_w) = counts(file.added, file.removed, FS_SMALL, 16.0, 0.0);
    let verb_w = text_width_px(&verb, FS_BODY, false).ceil() + 1.0;
    let name_w = text_width_px(name, FS_BODY, false).ceil() + 1.0;
    let fold_key = fold_key(turn_id, &file.path);
    let folded = state.is_detail_expanded(&fold_key);
    let copy_key = format!("msg.roll.{turn_id}.copy.{}", file.path);
    let copy_hovered = is_hovered(state, &copy_key);
    let copy_source = state
        .turn_file_diff(turn_id, &file.path)
        .map(|diff| diff_text(&diff))
        .unwrap_or_default();
    let chevron_key = format!("msg.roll.{turn_id}.fold.{}", file.path);
    let chevron_hovered = is_hovered(state, &chevron_key);
    let toggle_fold = fold_key;
    // `NativeChatDiffCard` header: a `min-h-6.5` button (file-pen, verb, name, counts, chevron)
    // beside a `size-6` copy button, `gap-2`.
    let header = row()
        .size(Size::Fixed(width), Size::Fixed(FOLD_HEADER_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(
                chevron_key.clone(),
                tr_args(
                    "chat.turn_diff.show_diff",
                    &[("path", Arg::Str(&file.path))],
                ),
            )
            .rest(row_button_fill(chevron_hovered))
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(FOLD_HEADER_H))
                    .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .checked(!folded)
                    .child(
                        row()
                            .size(Size::Fixed(16.0), Size::Fixed(16.0))
                            .center()
                            .child(El::icon(icons::svg(AppIcon::FilePen), ICON_MD, dim())),
                    )
                    .child(
                        El::text(verb, FS_BODY, dim()).size(Size::Fixed(verb_w), Size::Fixed(20.0)),
                    )
                    .child(
                        El::text(name, FS_BODY, fg_body())
                            .size(Size::Fixed(name_w), Size::Fixed(20.0)),
                    )
                    .child(counts_el)
                    .child(crate::view::widgets::disclosure_chevron(
                        format!("{chevron_key}.chev"),
                        !folded,
                        14.0,
                        dim(),
                    )),
                move |s: &mut State| s.toggle_details(toggle_fold.clone()),
            ),
        )
        .child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(&copy_key, &tr("chat.code.copy"), icons::svg(AppIcon::Copy))
                .size(CHEVRON_W)
                .icon_size(ICON_MD)
                .ink(if copy_hovered {
                    t().accent_foreground
                } else {
                    dim()
                })
                .fill(row_button_fill(copy_hovered))
                .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
            {
                let press_key = copy_key.clone();
                move |s: &mut State| s.copy_with_feedback(&copy_source, "diff", &press_key)
            },
        ));
    let _ = counts_w;
    let mut col_el = col().size(Size::Fixed(width), Size::Fixed(0.0)).gap(0.0);
    let mut height = FOLD_HEADER_H;
    col_el = col_el.child(header);
    let preview = if folded {
        None
    } else {
        state.turn_file_diff(turn_id, &file.path)
    };
    let body_w = (width - BODY_INDENT).max(80.0);
    match preview {
        Some(preview) if preview.hunks.iter().any(|hunk| !hunk.lines.is_empty()) => {
            let lang = file_lang(&file.path);
            let inner_w = body_w - 2.0 * BORDER;
            let mut body = col()
                .size(Size::Fixed(body_w), Size::Fixed(0.0))
                .fill(code_bg())
                .border(code_border(), BORDER)
                .radius(CARD_RADIUS)
                .clip()
                .gap(0.0)
                .padding(edges(BORDER, BODY_PAD_Y, BORDER, BODY_PAD_Y));
            let mut body_h = 2.0 * BODY_PAD_Y;
            let mut shown = 0usize;
            let total: usize = preview.hunks.iter().map(|hunk| hunk.lines.len()).sum();
            for (hunk_n, hunk) in preview.hunks.iter().enumerate() {
                if shown >= MAX_BODY_LINES {
                    break;
                }
                if hunk_n > 0 {
                    body = body.child(
                        row()
                            .size(Size::Fixed(inner_w), Size::Fixed(HUNK_GAP))
                            .align(Align::Center)
                            .child(
                                row()
                                    .size(Size::Fixed(inner_w), Size::Fixed(1.0))
                                    .fill(code_border()),
                            ),
                    );
                    body_h += HUNK_GAP;
                }
                let digits = diff_preview::hunk_digits(hunk);
                for line in hunk.lines.iter().take(MAX_BODY_LINES - shown) {
                    body = body.child(diff_preview::inline_row(state, line, inner_w, lang, digits));
                    body_h += diff_preview::PREVIEW_LINE_H;
                    shown += 1;
                }
            }
            if total > shown {
                let rest = tr_args(
                    "chat.turn_diff.more_lines",
                    &[("n", Arg::Usize(total - shown))],
                );
                body = body.child(
                    El::text(rest, FS_SMALL, dim())
                        .size(Size::Fixed(inner_w), Size::Fixed(MORE_ROW_H))
                        .padding(edges(SPACE_MD, SPACE_2XS, 0.0, 0.0)),
                );
                body_h += MORE_ROW_H;
            }
            body = body.size(Size::Fixed(body_w), Size::Fixed(body_h));
            col_el = col_el.child(
                row()
                    .size(Size::Fixed(width), Size::Fixed(body_h + 4.0))
                    .padding(edges(BODY_INDENT, SPACE_XS, 0.0, 0.0))
                    .child(body),
            );
            height += 4.0 + body_h;
        }
        _ if folded => {}
        _ => {
            col_el = col_el.child(
                El::text(tr("chat.turn_diff.unavailable"), FS_SMALL, dim())
                    .size(Size::Fixed(width), Size::Fixed(20.0))
                    .padding(edges(BODY_INDENT, SPACE_2XS, 0.0, 0.0)),
            );
            height += 20.0;
        }
    }
    let total = FOLD_MARGIN + height + FOLD_MARGIN;
    let wrapped = row()
        .size(Size::Fixed(width + FOLD_INDENT), Size::Fixed(total))
        .padding(edges(FOLD_INDENT, FOLD_MARGIN, 0.0, FOLD_MARGIN))
        .child(col_el.size(Size::Fixed(width), Size::Fixed(height)));
    (total, wrapped)
}

/// One file row and its chevron.
fn file_row(
    state: &State,
    turn_id: u64,
    n: usize,
    file: &crate::state::TurnChange,
    width: f32,
    open: bool,
    toggle_key: String,
) -> El {
    let (name, dir) = split_path(&file.path);
    let file_glyph = crate::view::inspector::files::file_icon(name);
    let row_w = width - CHEVRON_W - ROW_GAP;
    let open_key = format!("msg.roll.{turn_id}.file.{n}");
    let hovered = is_hovered(state, &open_key);
    let (counts_el, counts_w) = counts(file.added, file.removed, FS_SMALL, 16.0, 0.0);
    let tag = if file.action == FileAction::Deleted {
        tr("chat.turn_diff.deleted")
    } else {
        file_type(&file.path)
    };
    let tag = format!("\u{b7} {tag}");
    let tag_w = text_width_px(&tag, FS_SMALL, false).ceil() + 1.0;
    let meta_w = counts_w + 4.0 + tag_w;
    let fixed = ROW_PAD_L + BADGE + ROW_INNER_GAP + ROW_INNER_GAP + meta_w + ROW_PAD_R;
    let name_budget = (row_w - fixed).max(40.0);
    let name_shown = fit_mono_head(name, FS_SMALL, name_budget);
    let name_w = mono_width(&name_shown, FS_SMALL).ceil() + 1.0;
    let dir_budget = (row_w - fixed - name_w - ROW_INNER_GAP).floor();
    let mut line = crate::view::widgets::press::Pressable::new(
        open_key,
        format!("{}: {}", tr("chat.turn_diff.open"), file.path),
    )
    .frame(row())
    .size(Size::Fixed(row_w), Size::Fixed(ROW_H))
    .fill(row_button_fill(hovered))
    .fade_fill()
    .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
    .padding(edges(ROW_PAD_L, 0.0, ROW_PAD_R, 0.0))
    .gap(ROW_INNER_GAP)
    .align(Align::Center)
    .child(
        row()
            .size(Size::Fixed(BADGE), Size::Fixed(BADGE))
            .fill(code_bg())
            .radius(RADIUS_XS)
            .center()
            .child(El::icon(icons::svg(file_glyph), ICON_MD, dim())),
    )
    .child(El::mono(name_shown, FS_SMALL, fg_body()).size(Size::Fixed(name_w), Size::Fixed(16.0)));
    let dir_el = if dir_budget >= 24.0 && !dir.is_empty() {
        let shown = fit_mono_head(dir, FS_SMALL, dir_budget);
        let w = mono_width(&shown, FS_SMALL).ceil() + 1.0;
        row()
            .size(Size::Grow(1.0), Size::Fixed(16.0))
            .justify(Justify::End)
            .child(El::mono(shown, FS_SMALL, dim()).size(Size::Fixed(w), Size::Fixed(16.0)))
    } else {
        row().size(Size::Grow(1.0), Size::Fixed(16.0))
    };
    line = line.child(dir_el).child(
        row()
            .size(Size::Fixed(meta_w), Size::Fixed(16.0))
            .gap(SPACE_XS)
            .align(Align::Center)
            .child(counts_el)
            .child(El::text(tag, FS_SMALL, dim()).size(Size::Fixed(tag_w), Size::Fixed(16.0))),
    );
    let path = file.path.clone();
    let line = if file.action == FileAction::Deleted {
        // Nothing left to open.
        row()
            .size(Size::Fixed(row_w), Size::Fixed(ROW_H))
            .child(line)
    } else {
        line.on_press(move |s: &mut State| s.open_file(&path))
    };
    let chevron_key = format!("msg.roll.{turn_id}.tog.{n}");
    let chevron_hover = is_hovered(state, &chevron_key);
    let chevron_glyph_key = format!("{chevron_key}.chev");
    let chevron = crate::view::widgets::press::Pressable::new(
        chevron_key,
        tr_args(
            "chat.turn_diff.show_diff",
            &[("path", Arg::Str(&file.path))],
        ),
    )
    .rest(row_button_fill(chevron_hover))
    .build(
        row()
            .size(Size::Fixed(CHEVRON_W), Size::Fixed(ROW_H))
            .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
            .center()
            .checked(open)
            .child(crate::view::widgets::disclosure_chevron(
                chevron_glyph_key,
                open,
                14.0,
                if chevron_hover {
                    t().accent_foreground
                } else {
                    dim()
                },
            )),
        move |s: &mut State| s.toggle_details(toggle_key.clone()),
    );
    row()
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .gap(ROW_GAP)
        .align(Align::Center)
        .child(line)
        .child(chevron)
}

/// Files a pending restore names one by one.
const PREVIEW_FILES: usize = 6;

/// What a pending restore will do to each file, the rest counted.
fn preview_lines(paths: &[lumen_state::RewindPath]) -> Vec<String> {
    let mut lines: Vec<String> = paths
        .iter()
        .take(PREVIEW_FILES)
        .map(|path| {
            let id = match path.action {
                FileAction::Added => "ui_polish.undo.will_recreate",
                FileAction::Deleted => "ui_polish.undo.will_remove",
                FileAction::Modified => "ui_polish.undo.will_restore",
            };
            let name = lumen_core::visible::reveal(&path.path);
            tr_args(id, &[("path", Arg::Str(&name))])
        })
        .collect();
    if paths.len() > PREVIEW_FILES {
        lines.push(tr_args(
            "ui_polish.undo.preview_more",
            &[("n", Arg::Usize(paths.len() - PREVIEW_FILES))],
        ));
    }
    lines
}

/// The rollup card, or `None` when the turn changed no files.
pub(in crate::view) fn rollup_item(
    state: &State,
    session_id: &str,
    index: usize,
    chat_w: f32,
) -> Option<(f32, El)> {
    let turn = state.turn_checkpoint(session_id, index)?;
    if turn.files.is_empty() {
        return None;
    }
    let turn = turn.clone();
    let inner_w = chat_w - 2.0 * (BORDER + CARD_PAD);
    let show_all = state.is_detail_expanded(&all_key(session_id, index));
    let shown = if show_all {
        turn.files.len()
    } else {
        turn.files.len().min(FILE_LIMIT)
    };
    let remaining = turn.files.len() - shown;

    // Header: title, totals, then the turn actions at the right edge.
    let title = tr_args(
        "chat.turn_diff.changed_files",
        &[("files", Arg::Usize(turn.files.len()))],
    );
    let (totals, totals_w) = counts(
        turn.added_total(),
        turn.removed_total(),
        FS_SMALL,
        16.0,
        0.0,
    );
    let review_key = format!("msg.roll.{}.review", turn.id);
    let restore_key = format!("msg.changes.{}.restore", turn.id);
    let review_label = tr("chat.turn_diff.review");
    // Undoing an earlier turn takes the later ones back too, and the button says so.
    let restore_label = tr(if state.turn_has_later_changes(turn.id) {
        "ui_polish.undo.button_from"
    } else {
        "ui_polish.undo.button"
    });
    let turn_id = turn.id;
    let review = diff_preview::mini_button(
        state,
        review_key.clone(),
        &review_label,
        false,
        false,
        0.0,
        is_hovered(state, &review_key),
    )
    .on_press(move |s: &mut State| {
        s.review_turn_changes(turn_id);
    });
    let restore = diff_preview::mini_button(
        state,
        restore_key.clone(),
        &restore_label,
        false,
        false,
        0.0,
        is_hovered(state, &restore_key),
    )
    .on_press(move |s: &mut State| {
        s.request_undo_turn_files(turn_id);
    });
    // `NativeChatCardHideButton`: a `size-6` ghost icon at the end of the header that turns the
    // summary off for every turn (Settings > Agent turns it back on).
    let hide_key = format!("msg.roll.{}.hide", turn.id);
    let hide_hovered = is_hovered(state, &hide_key);
    let base = t().chat_foreground;
    let hide = crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(
            &hide_key,
            &tr("chat.turn_diff.hide"),
            icons::svg(AppIcon::EyeOff),
        )
        .icon_size(ICON_MD)
        .ink(if hide_hovered { fg_body() } else { dim() })
        .fill(if hide_hovered {
            wash(base, 13)
        } else {
            Color::TRANSPARENT
        })
        .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
        |s: &mut State| s.set_turn_diffs_shown(false),
    );
    let fixed = |el: &El| match el.style.width {
        Size::Fixed(w) => w,
        _ => 0.0,
    };
    let actions_w = fixed(&review) + fixed(&restore) + 24.0;
    let title_budget = (inner_w - HEADER_PAD_X - totals_w - actions_w - 5.0 * 6.0).max(24.0);
    let title = fit_text(&title, FS_SMALL, title_budget, false);
    let title_w = (text_width_px(&title, FS_SMALL, false).ceil() + 1.0).min(title_budget);
    let header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(HEADER_H))
        .padding(edges(HEADER_PAD_X, 0.0, 0.0, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(El::text(title, FS_SMALL, dim()).size(Size::Fixed(title_w), Size::Fixed(16.0)))
        .child(totals.size(Size::Fixed(totals_w), Size::Fixed(16.0)))
        .child(row().size(Size::Grow(1.0), Size::Fixed(16.0)))
        .child(review)
        .child(restore)
        .child(hide);

    let mut body = col().size(Size::Fixed(inner_w), Size::Fixed(0.0)).gap(0.0);
    let mut total = HEADER_H + HEADER_GAP;
    body = body.child(header).child(blank(HEADER_GAP));
    for (n, file) in turn.files.iter().take(shown).enumerate() {
        let key = file_key(session_id, index, n);
        let open = state.is_detail_expanded(&key);
        let row_el = file_row(state, turn.id, n, file, inner_w, open, key);
        if n > 0 {
            total += ROW_GAP;
            body = body.child(blank(ROW_GAP));
        }
        body = body.child(row_el);
        total += ROW_H;
        if open {
            let (h, el) = fold_content(state, turn.id, file, inner_w - FOLD_INDENT);
            body = body.child(el);
            total += h;
        }
    }
    if remaining > 0 {
        let label = tr_args("chat.turn_diff.show_more", &[("n", Arg::Usize(remaining))]);
        let key = format!("msg.roll.{}.more", turn.id);
        let toggle = all_key(session_id, index);
        let hovered = is_hovered(state, &key);
        let w = text_width_px(&label, FS_SMALL, true).ceil() + 17.0;
        total += ROW_GAP + SHOW_MORE_H;
        body = body.child(blank(ROW_GAP)).child(
            crate::view::widgets::press::Pressable::new(key, label.clone())
                .rest(row_button_fill(hovered))
                .build(
                    row()
                        .size(Size::Fixed(w), Size::Fixed(SHOW_MORE_H))
                        .radius(crate::theme_tokens::SHELL_CARD_RADIUS)
                        .center()
                        .child(
                            El::text(
                                label,
                                FS_SMALL,
                                if hovered {
                                    t().accent_foreground
                                } else {
                                    muted()
                                },
                            )
                            .medium()
                            .size(Size::Fixed(w - 16.0), Size::Fixed(16.0)),
                        ),
                    move |s: &mut State| s.toggle_details(toggle.clone()),
                ),
        );
    }
    if let Some(rewind) = state
        .pending_file_rewind()
        .filter(|rewind| rewind.target_turn == Some(turn.id))
    {
        let confirm_key = format!("msg.changes.{}.confirm", turn.id);
        let cancel_key = format!("msg.changes.{}.cancel", turn.id);
        let (confirm_label, question) = if rewind.undo {
            let question = if state.turn_has_later_changes(turn.id) {
                "ui_polish.undo.question_from"
            } else {
                "ui_polish.undo.question"
            };
            ("ui_polish.undo.confirm", question)
        } else {
            ("chat.confirm_restore", "ui_polish.restore.question")
        };
        let confirm_label = tr(confirm_label);
        // What each file gets, before anything is written.
        let preview = preview_lines(&rewind.paths);
        let preview_h = preview.len() as f32 * WARNING_LINE_H;
        total += preview_h;
        let mut block = col()
            .size(Size::Fixed(inner_w), Size::Fixed(preview_h))
            .gap(0.0)
            .padding(edges(HEADER_PAD_X, 0.0, 0.0, 0.0));
        for line in preview {
            block = block.child(fixed_label(
                &fit_text(&line, FS_SMALL, inner_w - 2.0 * HEADER_PAD_X, false),
                FS_SMALL,
                muted(),
                WARNING_LINE_H,
            ));
        }
        body = body.child(block);
        let confirm = diff_preview::mini_button(
            state,
            confirm_key.clone(),
            &confirm_label,
            true,
            false,
            0.0,
            is_hovered(state, &confirm_key),
        )
        .on_press(|s: &mut State| {
            s.confirm_file_rewind();
        });
        let cancel_label = tr("chat.cancel_restore");
        let cancel = diff_preview::mini_button(
            state,
            cancel_key.clone(),
            &cancel_label,
            false,
            false,
            0.0,
            is_hovered(state, &cancel_key),
        )
        .on_press(|s: &mut State| {
            s.cancel_file_rewind();
        });
        // Every changed file is named before the confirm: the list wraps, never clips.
        if let Some(warning) = state.restore_changed_warning() {
            let lines = wrap_to_width(&warning, FS_SMALL, inner_w - 2.0 * HEADER_PAD_X, false);
            let height = lines.len() as f32 * WARNING_LINE_H;
            total += height;
            let mut block = col()
                .size(Size::Fixed(inner_w), Size::Fixed(height))
                .gap(0.0)
                .padding(edges(HEADER_PAD_X, 0.0, 0.0, 0.0));
            for line in lines {
                block = block.child(
                    El::text(line, FS_SMALL, fg_body())
                        .size(Size::Grow(1.0), Size::Fixed(WARNING_LINE_H)),
                );
            }
            body = body.child(block);
        }
        total += CONFIRM_H;
        body = body.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONFIRM_H))
                .gap(SPACE_SM)
                .align(Align::Center)
                .padding(edges(HEADER_PAD_X, 0.0, 0.0, 0.0))
                .child(
                    El::text(tr(question), FS_SMALL, fg_body())
                        .size(Size::Grow(1.0), Size::Fixed(18.0)),
                )
                .child(confirm)
                .child(cancel),
        );
    }
    let height = total + 2.0 * (BORDER + CARD_PAD);
    let card = col()
        .key(format!("msg.roll.{}", turn.id))
        .size(Size::Fixed(chat_w), Size::Fixed(height))
        .border(code_border(), BORDER)
        .radius(CARD_RADIUS)
        .padding(Edges::all(BORDER + CARD_PAD))
        .child(body.size(Size::Fixed(inner_w), Size::Fixed(total)));
    // `flex flex-col gap-4` below the action row: 16px of air above the card.
    const GAP_ABOVE: f32 = SPACE_2XL;
    Some((
        height + GAP_ABOVE,
        col()
            .size(Size::Fixed(chat_w), Size::Fixed(height + GAP_ABOVE))
            .gap(0.0)
            .child(blank(GAP_ABOVE))
            .child(card),
    ))
}
