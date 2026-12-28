//! The workspace dialogs: new workspace, cleanup and quick commands. They use a modal
//! surface (`rounded-lg border p-6 gap-4`, `sm:max-w-lg`) over the same dim
//! scrim as the pickers, with a title, a muted description, fields and a footer of buttons.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    CLEANUP_IDLE_DAYS, CleanupFilter, CleanupOutcome, CleanupPhase, CleanupResult, CleanupRowView,
    CleanupView, EvidenceTone, FieldBox, NavOverlay, NewWorkspaceView, QuickField, QuickManageView,
};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::{DIALOG_MARGIN, Fitted, fit_panel, scroll_body};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_XL, LINE_H_BODY, RADIUS_MD, RADIUS_SM, cyan,
    dim, edges, fg_body, fg_text, green, muted, over, red, wash, yellow,
};
use crate::view::theme::{ALPHA_TINT, RADIUS_XL, RADIUS_XXS};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::checkbox;
pub(super) use crate::view::widgets::controls::ButtonVariant;
use crate::view::widgets::controls::DialogFooter;
pub(super) use crate::view::widgets::controls::footer_button;
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button,
    hairline, is_hovered, spacer, switch_control,
};

pub(super) use crate::view::widgets::controls::{DIALOG_GAP, DIALOG_PAD};
pub(super) const FIELD_H: f32 = 36.0;
pub(super) const LABEL_H: f32 = 16.0;
pub(super) const BUTTON_H: f32 = 32.0;
/// Dialog title: 18px semibold on a 22px line above an 18px description (`ui/dialog.tsx`).
const TITLE_FS_PX: f32 = 18.0;
const TITLE_LINE_H_PX: f32 = 24.0;
const TITLE_BLOCK_H_PX: f32 = 46.0;

/// The open workspace dialog, as an overlay over the whole window.
pub(in crate::view) fn nav_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::NewWorkspace => {
            let view = state.new_workspace_view()?;
            Some(super::dialogs_new::new_workspace_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::Cleanup => {
            let view = state.cleanup_view()?;
            Some(cleanup_dialog(state, &view, width, height))
        }
        NavOverlay::AddRepo => {
            let view = state.add_repo_view()?;
            Some(super::dialogs_add::add_repo_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::SetupGuide => {
            let view = state.setup_guide_view()?;
            Some(super::dialogs_setup::setup_guide_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::QuickManage => {
            let view = state.quick_manage_view()?;
            Some(quick_manage_dialog(state, &view, width, height))
        }
        NavOverlay::Board => crate::view::shell::board::board_dialog(state, width, height),
        NavOverlay::TaskGroup => {
            let view = state.task_group_view()?;
            Some(super::dialogs_task::task_group_dialog(
                state, &view, width, height,
            ))
        }
        NavOverlay::None
        | NavOverlay::QuickMenu
        | NavOverlay::Ports
        | NavOverlay::Usage
        | NavOverlay::NewTab
        | NavOverlay::Caffeinate
        | NavOverlay::Accounts
        | NavOverlay::Attention
        | NavOverlay::Resources
        | NavOverlay::Ssh => None,
    }
}

// ---- shared pieces ---------------------------------------------------------------------------

/// A dialog panel of `panel_w` x `panel_h` centred over a dim scrim that closes it when pressed.
pub(in crate::view) fn dialog_frame(
    scrim_key: &str,
    label: &str,
    body: El,
    panel_w: f32,
    panel_h: f32,
    width: f32,
    height: f32,
) -> El {
    crate::view::widgets::DialogScaffold::new(
        scrim_key, label, body, panel_w, panel_h, width, height,
    )
    .on_scrim(|s: &mut State| s.close_nav_overlay())
    .build()
}

/// The panel surface: `rounded-lg border border-floating-border` with `p-6` and `gap-4`.
pub(super) fn panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
}

pub(super) fn title_block(title: &str, description: &str, width: f32) -> (El, f32) {
    let description = fit_text(description, FS_BODY, width, false);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(TITLE_BLOCK_H_PX))
            .gap(4.0)
            .child(El::text(title, TITLE_FS_PX, fg_text()).semibold().size(
                Size::Fixed(text_width_px(title, TITLE_FS_PX, true) + 1.0),
                Size::Fixed(TITLE_LINE_H_PX),
            ))
            .child(fixed_label(&description, FS_BODY, muted(), LINE_H_BODY)),
        TITLE_BLOCK_H_PX,
    )
}

/// Stack `blocks` (element, height) into a panel and return it with its total height.
pub(super) fn stack(mut panel_el: El, blocks: Vec<(El, f32)>) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * DIALOG_PAD + content + DIALOG_GAP * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

/// Shared single-line field body. The dialog reports its box once the panel origin is known.
pub(super) fn field_text(
    state: &State,
    key: &str,
    placeholder: &str,
    focused: bool,
    max_w: f32,
) -> El {
    field_text_sized(state, key, placeholder, focused, max_w, FS_BODY)
}

/// [`field_text`] at `font` px.
pub(super) fn field_text_sized(
    state: &State,
    key: &str,
    placeholder: &str,
    focused: bool,
    max_w: f32,
    font: f32,
) -> El {
    let Some(field) = state.field_by_key(key) else {
        return row().size(Size::Grow(1.0), Size::Fixed(font + 5.0));
    };
    single_line_body(
        state,
        key,
        field,
        focused,
        placeholder,
        max_w,
        FieldLook::sized(font, if field.is_empty() { dim() } else { fg_text() }),
        None,
    )
}

/// Report the text origin of a labelled dialog field at `block_y` inside the panel.
pub(super) fn report_dialog_field(
    state: &State,
    key: &str,
    left: f32,
    top: f32,
    block_y: f32,
    width: f32,
) {
    state.report_field_box(
        key,
        FieldBox {
            x: left + DIALOG_PAD + 14.0,
            y: top + block_y + LABEL_H + 6.0 + (FIELD_H - 18.0) / 2.0,
            w: width,
            h: 18.0,
            font: FS_BODY,
        },
    );
}

pub(super) fn block_y(heights: &[f32], index: usize) -> f32 {
    let content: f32 = heights.iter().take(index).sum();
    DIALOG_PAD + 1.0 + content + DIALOG_GAP * index as f32
}

/// A labelled input box: 16px label, 36px bordered field (`h-9 rounded-md border`).
pub(super) fn labelled_field(
    label: &str,
    key: &str,
    body: El,
    focused: bool,
    height: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let border = if focused { t().ring } else { t().input };
    let field = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .size(Size::Grow(1.0), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(border, t().background), 1.0)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .on_press(press)
        .child(body);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(LABEL_H + 6.0 + height))
            .gap(6.0)
            .child(fixed_label_medium(label, FS_SMALL, fg_body(), LABEL_H))
            .child(field),
        LABEL_H + 6.0 + height,
    )
}

pub(super) fn footer(buttons: Vec<El>) -> (El, f32) {
    DialogFooter::grow().buttons(buttons).build()
}

pub(super) fn error_block(message: &str, width: f32) -> (El, f32) {
    (
        crate::view::widgets::surfaces::Banner::new("nav.error", message, width).build(),
        32.0,
    )
}

// ---- new workspace ---------------------------------------------------------------------------

pub(super) const NEW_W: f32 = 512.0;
pub(super) const NEW_PAD: f32 = 24.0;
const NEW_GAP: f32 = 12.0;
fn compact_panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(NEW_PAD))
        .gap(NEW_GAP)
}

/// Stack `blocks` (element, height) into a panel with `gap` and `pad`, returning it and its total
/// height.
fn stack_with_gap(mut panel_el: El, blocks: Vec<(El, f32)>, gap: f32, pad: f32) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * pad + content + gap * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

pub(super) fn new_workspace_creating(
    state: &State,
    view: &NewWorkspaceView,
    panel_w: f32,
    inner: f32,
    width: f32,
    height: f32,
) -> El {
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let target = format!("{} · {}", view.repo_name, view.name.text());
    blocks.push((
        title_block(&tr("newws.creating_title"), &target, inner).0,
        TITLE_BLOCK_H_PX,
    ));
    let progress = fit_text(&view.progress, FS_BODY, inner - 24.0, false);
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .align(Align::Center)
            .gap(8.0)
            .child(crate::view::widgets::loading_spinner(14.0, cyan()))
            .child(fixed_label(&progress, FS_BODY, fg_body(), 18.0)),
        28.0,
    ));
    let log_h = 18.0 * view.log.len().max(1) as f32 + 16.0;
    let mut output = col()
        .key("newws.output")
        .role("log")
        .label(tr("newws.setup_output"))
        .size(Size::Grow(1.0), Size::Fixed(log_h))
        .gap(0.0)
        .radius(RADIUS_MD)
        .fill(t().background)
        .border(over(t().input, t().panel_surface), 1.0)
        .padding(Edges::all(8.0));
    if view.log.is_empty() {
        output = output.child(fixed_label(
            &tr("newws.waiting_output"),
            FS_CAPTION,
            dim(),
            18.0,
        ));
    }
    for line in &view.log {
        let shown = fit_text(line, FS_CAPTION, inner - 18.0, false);
        output = output.child(fixed_label(&shown, FS_CAPTION, muted(), 18.0));
    }
    blocks.push((output, log_h));
    let cancel_label = if view.cancelling {
        tr("newws.cancelling")
    } else {
        tr("newws.cancel_setup")
    };
    let (line, h) = footer(vec![
        footer_button(
            state,
            "newws.cancel",
            &cancel_label,
            ButtonVariant::Outline,
            !view.cancelling,
            |s: &mut State| s.cancel_new_workspace_setup(),
        ),
        footer_button(
            state,
            "newws.create",
            &tr("newws.creating"),
            ButtonVariant::Primary,
            false,
            |_s: &mut State| {},
        ),
    ]);
    blocks.push((line, h));
    let (body, panel_h) = stack_with_gap(compact_panel("newws.panel"), blocks, NEW_GAP, NEW_PAD);
    dialog_frame(
        "newws.scrim",
        &tr("newws.creating_title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

// ---- cleanup ---------------------------------------------------------------------------------

const CLEANUP_W: f32 = 640.0;
const CLEANUP_ROW_H: f32 = 52.0;
/// `Review workspaces`: 720px tall like the reference's panel dialog, header `px-4 py-3`.
const CLEANUP_PANEL_H: f32 = 720.0;
const CLEANUP_HEADER_H: f32 = 52.0;
/// `px-4 pb-2` pill row of 28px pills and the 28px search row under it (`h-7`).
const CLEANUP_PILLS_H: f32 = 44.0;
const CLEANUP_SEARCH_H: f32 = 36.0;
const CLEANUP_FIELD_H: f32 = 28.0;
const CLEANUP_FOOTER_H: f32 = 56.0;

fn tone_color(tone: EvidenceTone) -> Color {
    match tone {
        EvidenceTone::Good => green(),
        EvidenceTone::Warn => yellow(),
        EvidenceTone::Neutral => muted(),
    }
}

fn cleanup_row(
    state: &State,
    index: usize,
    row_view: &CleanupRowView,
    inner: f32,
    pick: bool,
) -> El {
    let key = format!("cleanup.row.{index}");
    let hovered = is_hovered(state, &key);
    let name = fit_text(&row_view.name, FS_BODY, inner * 0.35, true);
    let detail = if row_view.project.is_empty() {
        row_view.branch.clone()
    } else if row_view.branch.is_empty() {
        row_view.project.clone()
    } else {
        format!("{} · {}", row_view.project, row_view.branch)
    };
    let branch = fit_text(&detail, FS_CAPTION, inner * 0.4, false);
    let mut tags = row().size(Size::Grow(1.0), Size::Fixed(15.0)).gap(0.0);
    let mut used = 0.0;
    let budget = inner - 16.0 - 16.0 - 12.0;
    for (i, tag) in row_view.tags.iter().enumerate() {
        let text = if i == 0 {
            tag.text.clone()
        } else {
            format!(" · {}", tag.text)
        };
        let w = (text_width_px(&text, FS_CAPTION, false) + 1.0).ceil();
        if used + w > budget {
            break;
        }
        used += w;
        tags = tags.child(fixed_label(&text, FS_CAPTION, tone_color(tag.tone), 15.0));
    }
    let checked = row_view.selected;
    let path = row_view.path.clone();
    let mut line = row()
        .key(key)
        .role(if pick { "button" } else { "listitem" })
        .label(format!("{}, {}", row_view.name, row_view.branch))
        .focusable(pick)
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .gap(12.0)
        .align(Align::Center)
        .fill(if row_view.cursor {
            fg_u8(ALPHA_TINT)
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        });
    if pick {
        line = line
            .checked(checked)
            .child(checkbox(checked, row_view.blocked.is_some()));
    }
    line = line.child(
        col()
            .size(Size::Grow(1.0), Size::Fixed(36.0))
            .gap(3.0)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(18.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(fixed_label_semibold(&name, FS_BODY, fg_text(), 18.0))
                    .child(fixed_label(&branch, FS_CAPTION, muted(), 16.0))
                    .then_if(row_view.blocked.is_some(), |r| {
                        r.child(fixed_label(
                            row_view.blocked.as_deref().unwrap_or(""),
                            FS_CAPTION,
                            red(),
                            16.0,
                        ))
                    })
                    .child(spacer())
                    .child(fixed_label(&row_view.age, FS_CAPTION, muted(), 16.0)),
            )
            .child(tags),
    );
    line = crate::view::widgets::press::gate(line, pick, move |s: &mut State| {
        s.cleanup_toggle_path(&path)
    });
    line
}

fn cleanup_dialog(state: &State, view: &CleanupView, width: f32, height: f32) -> El {
    if view.phase == CleanupPhase::Pick {
        let (body, panel_w, panel_h) = cleanup_review_panel(state, view, width, height);
        return dialog_frame(
            "cleanup.scrim",
            &tr("cleanup.title"),
            body,
            panel_w,
            panel_h,
            width,
            height,
        );
    }
    let panel_w = CLEANUP_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    match view.phase {
        CleanupPhase::Pick | CleanupPhase::Confirm => {
            cleanup_confirm(state, view, inner, &mut blocks);
        }
        CleanupPhase::Removing => {
            blocks.push(title_block(
                &tr("cleanup.removing_title"),
                &tr("cleanup.removing_desc"),
                inner,
            ));
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(40.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(crate::view::widgets::loading_spinner(14.0, cyan()))
                    .child(fixed_label(
                        &fit_text(&view.progress, FS_BODY, inner - 24.0, false),
                        FS_BODY,
                        fg_body(),
                        18.0,
                    )),
                40.0,
            ));
        }
        CleanupPhase::Done => cleanup_done(state, view, inner, &mut blocks),
    }
    let (body, panel_h) = stack(panel("cleanup.panel"), blocks);
    let Fitted {
        panel: body,
        panel_h,
        ..
    } = fit_panel(state, "cleanup", body, panel_w, panel_h, height, (1, 1));
    dialog_frame(
        "cleanup.scrim",
        &tr("cleanup.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

/// The "Review workspaces" dialog (picking phase): a header with the select-all box, preset
/// pills with counts, a search field with a sort toggle, the rows and a footer with the
/// destructive action.
fn cleanup_review_panel(
    state: &State,
    view: &CleanupView,
    width: f32,
    height: f32,
) -> (El, f32, f32) {
    let panel_w = CLEANUP_W.min(width - 32.0);
    let panel_h = CLEANUP_PANEL_H
        .min(height - 64.0)
        .max(360.0)
        .min(height - 2.0 * DIALOG_MARGIN);
    let inner = panel_w - 2.0;
    let meta = if view.scanning {
        tr("cleanup.scanning_short")
    } else if let Some(secs) = view.scanned_secs_ago {
        tr_args("cleanup.scanned_ago", &[("n", Arg::Usize(secs as usize))])
    } else {
        String::new()
    };
    let shown = tr_args("cleanup.n_shown", &[("n", Arg::Usize(view.total))]);
    let all_key = "cleanup.all";
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_HEADER_H))
        .padding(Edges::xy(16.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(all_key, tr("cleanup.select_all"))
                .build(
                    row()
                        .checked(view.all_selected)
                        .size(Size::Fixed(24.0), Size::Fixed(24.0))
                        .center()
                        .child(checkbox(view.all_selected, view.total == 0)),
                    |s: &mut State| s.cleanup_toggle_all(),
                )
                .hover_wash(state),
        )
        .child(
            El::text(tr("cleanup.title"), FS_XL, fg_text())
                .semibold()
                .size(
                    Size::Fixed(text_width_px(&tr("cleanup.title"), FS_XL, true) + 2.0),
                    Size::Fixed(24.0),
                ),
        )
        .child(fixed_label(
            &fit_text(&meta, FS_SMALL, 220.0, false),
            FS_SMALL,
            dim(),
            16.0,
        ))
        .child(spacer())
        .child(fixed_label(&shown, FS_SMALL, muted(), 16.0))
        .child(cleanup_refresh_button(state, view.scanning))
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "cleanup.close.x",
            &tr("cleanup.close"),
            |s: &mut State| s.close_nav_overlay(),
        ));
    let mut pills = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_PILLS_H))
        .padding(Edges::xy(16.0, 8.0))
        .gap(6.0)
        .align(Align::Center);
    for (index, filter) in CleanupFilter::ALL.into_iter().enumerate() {
        pills = pills.child(cleanup_pill(
            state,
            filter,
            view.counts[index],
            view.filter == filter,
        ));
    }
    let query_empty = view.query.is_empty();
    let query_text = if query_empty {
        tr("cleanup.search")
    } else {
        view.query.clone()
    };
    let sort_label = if view.newest_first {
        tr("cleanup.newest_first")
    } else {
        tr("cleanup.oldest_first")
    };
    let sort_w = (text_width_px(&sort_label, FS_SMALL, false) + 44.0).ceil();
    let search_border = if view.searching { t().ring } else { t().input };
    let mut search =
        crate::view::widgets::press::Pressable::new("cleanup.search", tr("cleanup.search")).build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FIELD_H))
                .radius(RADIUS_MD)
                .border(over(search_border, t().dialog_surface), 1.0)
                .padding(Edges::xy(10.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&query_text, FS_SMALL, inner - sort_w - 80.0, false),
                    FS_SMALL,
                    if query_empty { dim() } else { fg_text() },
                    16.0,
                )),
            |s: &mut State| s.cleanup_focus_search(true),
        );
    if view.searching {
        search = search.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .radius(RADIUS_XXS),
        );
    }
    let sort_hover = is_hovered(state, "cleanup.sort");
    let sort = crate::view::widgets::press::Pressable::new("cleanup.sort", sort_label.clone())
        .rest(if sort_hover {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(sort_w), Size::Fixed(CLEANUP_FIELD_H))
                .radius(RADIUS_MD)
                .border(over(t().input, t().dialog_surface), 1.0)
                .padding(Edges::xy(10.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(fixed_label(&sort_label, FS_SMALL, fg_body(), 16.0))
                .child(spacer())
                .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())),
            |s: &mut State| s.cleanup_toggle_sort(),
        );
    let search_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_SEARCH_H))
        .padding(edges(16.0, 0.0, 16.0, 8.0))
        .gap(8.0)
        .align(Align::Center)
        .child(search)
        .child(sort);
    // Header, rule, pills, search field and footer are fixed; the rows take the rest.
    let list_h = (panel_h
        - 2.0
        - CLEANUP_HEADER_H
        - 1.0
        - CLEANUP_PILLS_H
        - CLEANUP_SEARCH_H
        - CLEANUP_FOOTER_H)
        .max(32.0);
    let mut list = col()
        .key("cleanup.list")
        .role("list")
        .label(tr("cleanup.removable_list"))
        .size(Size::Fixed(inner), Size::Fixed(list_h))
        .padding(Edges::xy(8.0, 4.0))
        .gap(0.0);
    if view.rows.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(120.0))
                .center()
                .child(fixed_label(
                    &if view.scanning {
                        tr("cleanup.looking")
                    } else {
                        tr("cleanup.none")
                    },
                    FS_BODY,
                    muted(),
                    18.0,
                )),
        );
    }
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(
            state,
            view.offset + index,
            row_view,
            inner - 16.0,
            true,
        ));
    }
    let summary = if view.selected == 0 {
        String::new()
    } else {
        tr_args(
            "cleanup.selected_summary",
            &[("selected", Arg::Usize(view.selected))],
        )
    };
    let remove_label = if view.selected == 0 {
        tr("cleanup.remove")
    } else {
        tr_args("cleanup.remove_n", &[("n", Arg::Usize(view.selected))])
    };
    let footer_row = row()
        .size(Size::Grow(1.0), Size::Fixed(CLEANUP_FOOTER_H))
        .padding(Edges::xy(16.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(&summary, FS_SMALL, inner - 300.0, false),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(spacer())
        .child(footer_button(
            state,
            "cleanup.close",
            &tr("cleanup.close"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ))
        .child(footer_button(
            state,
            "cleanup.review",
            &remove_label,
            ButtonVariant::Danger,
            view.selected > 0,
            |s: &mut State| s.cleanup_review(),
        ));
    let (list, _, _) = scroll_body(state, "cleanup", list, inner, list_h);
    let body = dialog_surface("cleanup.panel")
        .padding(Edges::all(0.0))
        .gap(0.0)
        .child(header)
        .child(hairline(
            // `border-b border-border/60`.
            wash(t().border, (f32::from(t().border.a) * 0.6).round() as u8),
            1.0,
        ))
        .child(pills)
        .child(search_row)
        .child(list)
        .child(footer_row);
    (body, panel_w, panel_h)
}

/// A preset pill: label and count; the active one is filled with the foreground colour.
fn cleanup_pill(state: &State, filter: CleanupFilter, count: usize, active: bool) -> El {
    let key = format!("cleanup.filter.{}", filter.slug());
    let label = tr(&format!("cleanup.filter.{}", filter.slug()));
    let label = if filter == CleanupFilter::Idle {
        tr_args(
            "cleanup.filter.idle_days",
            &[("n", Arg::Usize(CLEANUP_IDLE_DAYS as usize))],
        )
    } else {
        label
    };
    let count_text = count.to_string();
    let label_w = text_width_px(&label, FS_SMALL, true) + 1.0;
    let count_w = text_width_px(&count_text, FS_SMALL, false) + 1.0;
    let width = (label_w + count_w + 6.0 + 16.0).ceil();
    let hovered = is_hovered(state, &key);
    let (fill, text, count_color) = if active {
        (t().foreground, t().background, wash(t().background, 150))
    } else {
        (
            if hovered {
                fg_u8(ALPHA_TINT)
            } else {
                fg_u8(ALPHA_HOVER)
            },
            fg_text(),
            muted(),
        )
    };
    crate::view::widgets::press::Pressable::new(key, label.clone())
        .rest(fill)
        .build(
            row()
                .checked(active)
                .size(Size::Fixed(width), Size::Fixed(28.0))
                .radius(RADIUS_XL)
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(fixed_label_medium(&label, FS_SMALL, text, 16.0))
                .child(fixed_label(&count_text, FS_SMALL, count_color, 16.0)),
            move |s: &mut State| s.cleanup_set_filter(filter),
        )
}

fn cleanup_refresh_button(state: &State, scanning: bool) -> El {
    let label = tr("cleanup.refresh");
    let hovered = is_hovered(state, "cleanup.refresh");
    let width = (text_width_px(&label, FS_SMALL, false) + 16.0 + 6.0 + 16.0).ceil();
    crate::view::widgets::press::Pressable::new("cleanup.refresh", label.clone())
        .rest(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(28.0))
                .radius(RADIUS_MD)
                .padding(Edges::xy(8.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(if scanning {
                    crate::view::widgets::loading_spinner(14.0, cyan())
                } else {
                    El::icon(icons::svg(AppIcon::Refresh), ICON_MD, muted())
                })
                .child(fixed_label(&label, FS_SMALL, fg_body(), 16.0)),
            |s: &mut State| s.cleanup_refresh(),
        )
}

fn cleanup_confirm(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let confirm_title = tr_args(
        "cleanup.remove_confirm_title",
        &[("n", Arg::Usize(view.selected))],
    );
    blocks.push(title_block(
        &confirm_title,
        &tr("cleanup.remove_confirm_desc"),
        inner,
    ));
    let rows_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    let mut list = col()
        .key("cleanup.confirm")
        .role("list")
        .label(tr("cleanup.workspaces_to_remove"))
        .size(Size::Grow(1.0), Size::Fixed(rows_h))
        .gap(0.0);
    for (index, row_view) in view.rows.iter().enumerate() {
        list = list.child(cleanup_row(state, index, row_view, inner, false));
    }
    blocks.push((list, rows_h));
    if view.selected > view.rows.len() {
        blocks.push((
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .child(fixed_label(
                    &tr_args(
                        "cleanup.and_more",
                        &[("n", Arg::Usize(view.selected - view.rows.len()))],
                    ),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
            16.0,
        ));
    }
    if !view.ignored.is_empty() {
        const SHOWN: usize = 6;
        let mut lines = vec![tr("git.ignored.cleanup_heading")];
        lines.extend(view.ignored.iter().take(SHOWN).cloned());
        if view.ignored.len() > SHOWN {
            lines.push(tr_args(
                "git.ignored.more",
                &[("n", Arg::Usize(view.ignored.len() - SHOWN))],
            ));
        }
        let height = 18.0 * lines.len() as f32;
        let mut list = col()
            .key("cleanup.ignored")
            .role("list")
            .label(tr("git.ignored.cleanup_heading"))
            .size(Size::Grow(1.0), Size::Fixed(height))
            .gap(0.0);
        for line in lines {
            list = list.child(fixed_label(
                &fit_text(&line, FS_SMALL, inner, false),
                FS_SMALL,
                yellow(),
                18.0,
            ));
        }
        blocks.push((list, height));
    }
    if view.discarding > 0 {
        blocks.push(error_block(
            &tr_args("cleanup.discarding", &[("n", Arg::Usize(view.discarding))]),
            inner,
        ));
    }
    blocks.push(footer(vec![
        footer_button(
            state,
            "cleanup.back",
            &tr("cleanup.back"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.cleanup_back(),
        ),
        footer_button(
            state,
            "cleanup.confirm.remove",
            &remove_count_label(view.selected),
            ButtonVariant::Danger,
            true,
            |s: &mut State| s.cleanup_confirm(),
        ),
    ]));
}

fn remove_count_label(count: usize) -> String {
    tr_args("cleanup.remove_n", &[("n", Arg::Usize(count))])
}

fn cleanup_done(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    blocks.push(title_block(
        &tr("cleanup.done_title"),
        &tr("cleanup.done_desc"),
        inner,
    ));
    let shown: Vec<&CleanupResult> = view.results.iter().take(8).collect();
    let height = 20.0 * shown.len().max(1) as f32;
    let mut list = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in shown {
        let failed = line.outcome == CleanupOutcome::Failed;
        list = list.child(fixed_label(
            &fit_text(&line.text, FS_BODY, inner, false),
            FS_BODY,
            if failed { red() } else { fg_body() },
            20.0,
        ));
    }
    blocks.push((list, height));
    blocks.push(footer(vec![footer_button(
        state,
        "cleanup.done",
        &tr("cleanup.close"),
        ButtonVariant::Primary,
        true,
        |s: &mut State| s.close_nav_overlay(),
    )]));
}

// ---- quick commands --------------------------------------------------------------------------

const QUICK_ROW_H: f32 = 32.0;
const QUICK_VISIBLE: usize = 5;

fn quick_manage_dialog(state: &State, view: &QuickManageView, width: f32, height: f32) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    blocks.push(title_block(
        &tr("quick.title"),
        &tr("quick.description"),
        inner,
    ));
    let first = view.cursor.saturating_sub(QUICK_VISIBLE - 1);
    let shown: Vec<(usize, &crate::state::QuickCommand)> = view
        .commands
        .iter()
        .enumerate()
        .skip(first)
        .take(QUICK_VISIBLE)
        .collect();
    let list_h = QUICK_ROW_H * shown.len().max(1) as f32;
    let mut list = col()
        .key("quick.list")
        .role("list")
        .label(tr("quick.saved_list"))
        .size(Size::Grow(1.0), Size::Fixed(list_h))
        .gap(0.0);
    if shown.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
                .align(Align::Center)
                .padding(Edges::xy(8.0, 0.0))
                .child(fixed_label(&tr("quick.empty"), FS_BODY, muted(), 18.0)),
        );
    }
    for &(index, saved) in &shown {
        list = list.child(quick_row(state, view, index, saved, inner));
    }
    blocks.push((list, list_h));
    let label_focus = view.focus == QuickField::Label;
    let label_label = tr("quick.label");
    blocks.push(labelled_field(
        &label_label,
        "quick.label",
        field_text(
            state,
            "quick.label",
            &tr("quick.label_placeholder"),
            label_focus,
            inner - 26.0,
        ),
        label_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Label),
    ));
    let command_focus = view.focus == QuickField::Command;
    let command_label = tr("quick.command");
    blocks.push(labelled_field(
        &command_label,
        "quick.command",
        field_text(
            state,
            "quick.command",
            &tr("quick.command_placeholder"),
            command_focus,
            inner - 26.0,
        ),
        command_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Command),
    ));
    let option_button = |key: &str, label: String, active: bool, on: bool| {
        crate::view::widgets::press::Pressable::new(key, label.clone())
            .frame(row())
            .checked(on)
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .radius(RADIUS_SM)
            .fill(if on {
                t().accent
            } else if active {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .border(over(t().border, t().panel_surface), 1.0)
            .center()
            .child(fixed_label(
                &label,
                FS_SMALL,
                if on { t().accent_foreground } else { fg_body() },
                16.0,
            ))
    };
    use crate::state::{QuickAction, QuickScope};
    let workspace = view.scope != QuickScope::Global;
    let agent = view.action == QuickAction::AgentPrompt;
    let half = (inner - 6.0) / 2.0;
    let scope_global = tr("quick.scope_global");
    let scope_workspace = tr("quick.scope_workspace");
    let kind_command = tr("quick.action_command");
    let kind_agent = tr("quick.action_agent");
    let scopes = [
        (scope_global.as_str(), "global", !workspace, false),
        (scope_workspace.as_str(), "workspace", workspace, true),
    ];
    let kinds = [
        (kind_command.as_str(), "command", !agent, false),
        (kind_agent.as_str(), "agent", agent, true),
    ];
    let segments_h = crate::view::widgets::segment_group_height(&scopes, half, true).max(
        crate::view::widgets::segment_group_height(&kinds, half, true),
    );
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(segments_h))
            .gap(6.0)
            .align(Align::Center)
            .child(crate::view::widgets::segment_group(
                state,
                &tr("ui_polish.quick_scope"),
                &scopes,
                half,
                "quick.scope.",
                true,
                |s: &mut State, workspace| {
                    let now = s
                        .quick_manage_view()
                        .is_some_and(|v| v.scope != QuickScope::Global);
                    if now != workspace {
                        s.quick_manage_toggle_scope();
                    }
                },
            ))
            .child(crate::view::widgets::segment_group(
                state,
                &tr("ui_polish.quick_type"),
                &kinds,
                half,
                "quick.action.",
                true,
                |s: &mut State, agent| {
                    let now = s
                        .quick_manage_view()
                        .is_some_and(|v| v.action == QuickAction::AgentPrompt);
                    if now != agent {
                        s.quick_manage_toggle_action();
                    }
                },
            )),
        segments_h,
    ));
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(26.0))
            .gap(6.0)
            .align(Align::Center)
            .child(
                option_button(
                    "quick.newtab",
                    if view.new_tab {
                        tr("quick.run_new_tab")
                    } else {
                        tr("quick.run_current")
                    },
                    view.focus == QuickField::Label,
                    view.new_tab,
                )
                .hover_wash(state)
                .on_press(|s: &mut State| s.quick_manage_toggle_new_tab()),
            )
            .then_if(view.action == QuickAction::AgentPrompt, |row_el| {
                let agent = if view.agent.is_empty() {
                    tr("quick.agent_default")
                } else {
                    view.agent.clone()
                };
                let label = tr_args("quick.agent_value", &[("agent", Arg::Str(&agent))]);
                row_el.child(crate::view::settings::select::menu_button(
                    state,
                    "quick.agent",
                    &label,
                    &label,
                    half,
                ))
            }),
        26.0,
    ));
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(24.0))
            .gap(12.0)
            .align(Align::Center)
            .radius(RADIUS_SM)
            .border(
                if view.focus == QuickField::Enter {
                    over(t().ring, t().panel_surface)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .padding(Edges::xy(4.0, 0.0))
            .child(switch_control(
                state,
                "quick.enter",
                &tr("quick.enter"),
                view.enter,
                |s: &mut State, _on| s.quick_manage_toggle_enter(),
            ))
            .child(fixed_label_medium(
                &tr("quick.enter"),
                FS_SMALL,
                fg_body(),
                16.0,
            )),
        24.0,
    ));
    if let Some(message) = view.error.as_deref() {
        blocks.push(error_block(message, inner));
    }
    blocks.push(footer(vec![
        footer_button(
            state,
            "quick.close",
            &tr("cleanup.close"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ),
        footer_button(
            state,
            "quick.add",
            &tr("quick.add"),
            ButtonVariant::Primary,
            true,
            |s: &mut State| s.add_quick_command(),
        ),
    ]));
    let (body, panel_h) = stack(panel("quick.panel"), blocks);
    let Fitted {
        panel: body,
        panel_h,
        offset,
    } = fit_panel(state, "quick", body, panel_w, panel_h, height, (1, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let list_h = QUICK_ROW_H * view.commands.len().max(1) as f32;
    let mut heights = vec![
        44.0,
        list_h,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        26.0,
        26.0,
        24.0,
    ];
    if view.error.is_some() {
        heights.push(32.0);
    }
    heights.push(BUTTON_H);
    let w = inner - 26.0;
    let field_top = top - offset;
    report_dialog_field(
        state,
        "quick.label",
        left,
        field_top,
        block_y(&heights, 2),
        w,
    );
    report_dialog_field(
        state,
        "quick.command",
        left,
        field_top,
        block_y(&heights, 3),
        w,
    );
    dialog_frame(
        "quick.scrim",
        &tr("quick.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn quick_row(
    state: &State,
    view: &QuickManageView,
    index: usize,
    saved: &crate::state::QuickCommand,
    inner: f32,
) -> El {
    let selected = view.focus == QuickField::List && view.cursor == index;
    let key = format!("quick.remove.{index}");
    let label = fit_text(&saved.label, FS_BODY, inner * 0.3, true);
    let command = if saved.command.contains('\n') {
        fit_text(
            &saved.command.replace('\n', " ↵ "),
            FS_CAPTION,
            inner * 0.5,
            false,
        )
    } else {
        fit_text(&saved.command, FS_CAPTION, inner * 0.5, false)
    };
    row()
        .role("listitem")
        .label(format!("{} — {}", saved.label, saved.command))
        .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 4.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(ALPHA_TINT)
        } else {
            Color::TRANSPARENT
        })
        .child(El::icon(nav_icons::ZAP, ICON_MD, muted()))
        .child(fixed_label_semibold(&label, FS_BODY, fg_text(), 18.0))
        .child(fixed_label(&command, FS_CAPTION, muted(), 16.0))
        .child(spacer())
        .then_if(saved.enter, |r| {
            r.child(fixed_label("↵", FS_CAPTION, dim(), 16.0))
        })
        .child(ghost_svg_button(
            state,
            icons::svg(AppIcon::Close),
            key,
            tr_args("quick.remove_aria", &[("label", Arg::Str(&saved.label))]),
            12.0,
            false,
            move |s: &mut State| s.remove_quick_command(index),
        ))
}
