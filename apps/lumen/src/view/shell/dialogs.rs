//! The workspace dialogs: new workspace, cleanup and quick commands. They use a modal
//! surface (`rounded-lg border p-6 gap-4`, `sm:max-w-lg`) over the same dim
//! scrim as the pickers, with a title, a muted description, fields and a footer of buttons.

use crate::icons::{self, AppIcon};
use crate::state::{
    CleanupPhase, CleanupRowView, CleanupView, CreateField, EvidenceTone, FieldBox, NavOverlay,
    NewWorkspaceView, QuickField, QuickManageView,
};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width};
use crate::view::theme::{
    ALPHA_HOVER, FS_BODY, FS_CAPTION, FS_SMALL, FS_TINY, LINE_H_BODY, RADIUS_MD, RADIUS_SM,
    SCRIM_ALPHA, cyan, dim, edges, fg_body, fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button,
    is_hovered, modal_overlay, scrim, spacer, switch_control,
};

const DIALOG_PAD: f32 = 24.0;
const DIALOG_GAP: f32 = 16.0;
const FIELD_H: f32 = 36.0;
const LABEL_H: f32 = 16.0;
const BUTTON_H: f32 = 32.0;
/// Dialog title: 18px semibold on a 22px line above an 18px description (`ui/dialog.tsx`).
const TITLE_FS_PX: f32 = 18.0;
const TITLE_LINE_H_PX: f32 = 22.0;
const TITLE_BLOCK_H_PX: f32 = 44.0;

/// The open workspace dialog, as an overlay over the whole window.
pub(in crate::view) fn nav_dialog_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    match state.nav_overlay() {
        NavOverlay::NewWorkspace => {
            let view = state.new_workspace_view()?;
            Some(new_workspace_dialog(state, &view, width, height))
        }
        NavOverlay::Cleanup => {
            let view = state.cleanup_view()?;
            Some(cleanup_dialog(state, &view, width, height))
        }
        NavOverlay::QuickManage => {
            let view = state.quick_manage_view()?;
            Some(quick_manage_dialog(state, &view, width, height))
        }
        NavOverlay::None | NavOverlay::QuickMenu | NavOverlay::Ports => None,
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
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let scrim_el = scrim(
        scrim_key,
        "Close dialog",
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.close_nav_overlay(),
    );
    let panel = body
        .role("dialog")
        .label(label.to_owned())
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top);
    modal_overlay(width, height, scrim_el, panel)
}

/// The panel surface: `rounded-lg border border-floating-border` with `p-6` and `gap-4`.
fn panel(key: &str) -> El {
    dialog_surface(key)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
}

fn title_block(title: &str, description: &str, width: f32) -> (El, f32) {
    let description = fit_text(description, FS_BODY, width, false);
    (
        col()
            .size(Size::Grow(1.0), Size::Fixed(TITLE_BLOCK_H_PX))
            .gap(4.0)
            .child(El::text(title, TITLE_FS_PX, fg_text()).semibold().size(
                Size::Fixed(text_width(title, TITLE_FS_PX, true) + 1.0),
                Size::Fixed(TITLE_LINE_H_PX),
            ))
            .child(fixed_label(&description, FS_BODY, muted(), LINE_H_BODY)),
        TITLE_BLOCK_H_PX,
    )
}

/// Stack `blocks` (element, height) into a panel and return it with its total height.
fn stack(mut panel_el: El, blocks: Vec<(El, f32)>) -> (El, f32) {
    let count = blocks.len();
    let content: f32 = blocks.iter().map(|(_, h)| *h).sum();
    for (block, _) in blocks {
        panel_el = panel_el.child(block);
    }
    let total = 2.0 * DIALOG_PAD + content + DIALOG_GAP * count.saturating_sub(1) as f32 + 2.0;
    (panel_el, total)
}

/// Shared single-line field body. The dialog reports its box once the panel origin is known.
fn field_text(state: &State, key: &str, placeholder: &str, focused: bool, max_w: f32) -> El {
    let Some(field) = state.field_by_key(key) else {
        return row().size(Size::Grow(1.0), Size::Fixed(18.0));
    };
    single_line_body(
        state,
        key,
        field,
        focused,
        placeholder,
        max_w,
        FieldLook::body(if field.is_empty() { dim() } else { fg_text() }),
        None,
    )
}

/// Report the text origin of a labelled dialog field at `block_y` inside the panel.
fn report_dialog_field(state: &State, key: &str, left: f32, top: f32, block_y: f32, width: f32) {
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

fn block_y(heights: &[f32], index: usize) -> f32 {
    let content: f32 = heights.iter().take(index).sum();
    DIALOG_PAD + 1.0 + content + DIALOG_GAP * index as f32
}

/// A labelled input box: 16px label, 36px bordered field (`h-9 rounded-md border`).
fn labelled_field(
    label: &str,
    key: &str,
    body: El,
    focused: bool,
    height: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let border = if focused { t().ring } else { t().input };
    let field = row()
        .button(key, label.to_owned())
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Destructive,
    Ghost,
}

/// `ui/button.tsx` `size="sm"`: `h-8 px-3 text-xs`.
fn dialog_button(
    state: &State,
    key: &str,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let (fill, text) = match kind {
        ButtonKind::Primary => (
            if hovered {
                over(
                    Color::rgba(t().primary.r, t().primary.g, t().primary.b, 230),
                    t().panel_surface,
                )
            } else {
                t().primary
            },
            t().primary_foreground,
        ),
        ButtonKind::Destructive => (
            if hovered {
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 230),
                    t().panel_surface,
                )
            } else {
                t().destructive
            },
            Color::rgb(255, 255, 255),
        ),
        ButtonKind::Ghost => (
            if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            },
            muted(),
        ),
    };
    let text = if enabled {
        text
    } else {
        Color::rgba(text.r, text.g, text.b, (f32::from(text.a) * 0.5) as u8)
    };
    let width = text_width(label, FS_SMALL, false) + 24.0;
    let mut button = row()
        .button(key, label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(BUTTON_H))
        .radius(RADIUS_MD)
        .fill(if enabled || kind == ButtonKind::Ghost {
            fill
        } else {
            Color::rgba(fill.r, fill.g, fill.b, (f32::from(fill.a) * 0.5) as u8)
        })
        .center()
        .child(fixed_label_medium(label, FS_SMALL, text, 16.0));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}

fn footer(buttons: Vec<El>) -> (El, f32) {
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .align(Align::Center)
        .child(spacer());
    for button in buttons {
        line = line.child(button);
    }
    (line, BUTTON_H)
}

fn error_block(message: &str, width: f32) -> (El, f32) {
    let text = fit_text(message, FS_SMALL, width - 24.0, false);
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(32.0))
            .radius(RADIUS_MD)
            .fill(over(
                Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 26),
                t().panel_surface,
            ))
            .border(
                over(
                    Color::rgba(t().destructive.r, t().destructive.g, t().destructive.b, 77),
                    t().panel_surface,
                ),
                1.0,
            )
            .padding(Edges::xy(12.0, 0.0))
            .align(Align::Center)
            .role("alert")
            .label(message.to_owned())
            .child(fixed_label(&text, FS_SMALL, t().destructive, 16.0)),
        32.0,
    )
}

// ---- new workspace ---------------------------------------------------------------------------

const NEW_W: f32 = 512.0;

fn new_workspace_dialog(state: &State, view: &NewWorkspaceView, width: f32, height: f32) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    blocks.push(title_block(
        "New workspace",
        "Create a git worktree with its own branch.",
        inner,
    ));
    blocks.push(repo_field(view, inner));
    let name_focus = view.focus == CreateField::Name;
    blocks.push(labelled_field(
        "Name",
        "newws.name",
        field_text(
            state,
            "newws.name",
            "feature-name",
            name_focus,
            inner - 26.0,
        ),
        name_focus,
        FIELD_H,
        |s: &mut State| s.new_workspace_focus(CreateField::Name),
    ));
    let base_focus = view.focus == CreateField::Base;
    blocks.push(labelled_field(
        &base_label(view),
        "newws.base",
        field_text(state, "newws.base", "main", base_focus, inner - 26.0),
        base_focus,
        FIELD_H,
        |s: &mut State| s.new_workspace_focus(CreateField::Base),
    ));
    let prompt_focus = view.focus == CreateField::Prompt;
    blocks.push(labelled_field(
        "Prompt (optional)",
        "newws.prompt",
        field_text(
            state,
            "newws.prompt",
            "What should the agent work on?",
            prompt_focus,
            inner - 26.0,
        ),
        prompt_focus,
        FIELD_H,
        |s: &mut State| s.new_workspace_focus(CreateField::Prompt),
    ));
    blocks.push(setup_row(state, view, inner));
    blocks.push(preview_line(view, inner));
    if let Some(message) = view.error.as_deref() {
        blocks.push(error_block(message, inner));
    }
    let can_create = view.problem.is_none() && !view.creating;
    let create_label = if view.creating {
        "Creating…"
    } else {
        "Create workspace"
    };
    let mut buttons = Vec::new();
    if view.creating {
        buttons.push(
            row()
                .size(Size::Fixed(inner - 220.0), Size::Fixed(BUTTON_H))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&view.progress, FS_SMALL, inner - 230.0, false),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
        );
    }
    buttons.push(dialog_button(
        state,
        "newws.cancel",
        "Cancel",
        ButtonKind::Ghost,
        !view.creating,
        |s: &mut State| s.close_nav_overlay(),
    ));
    buttons.push(dialog_button(
        state,
        "newws.create",
        create_label,
        ButtonKind::Primary,
        can_create,
        |s: &mut State| s.submit_new_workspace(),
    ));
    blocks.push(footer(buttons));
    let (body, panel_h) = stack(panel("newws.panel"), blocks);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let mut heights = vec![
        44.0,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        36.0,
        16.0,
    ];
    if view.error.is_some() {
        heights.push(32.0);
    }
    heights.push(BUTTON_H);
    let w = inner - 26.0;
    report_dialog_field(state, "newws.name", left, top, block_y(&heights, 2), w);
    report_dialog_field(state, "newws.base", left, top, block_y(&heights, 3), w);
    report_dialog_field(state, "newws.prompt", left, top, block_y(&heights, 4), w);
    dialog_frame(
        "newws.scrim",
        "New workspace",
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn base_label(view: &NewWorkspaceView) -> String {
    if view.branch_count > 0 {
        format!("Base branch · ↑↓ to choose from {}", view.branch_count)
    } else {
        "Base branch".to_owned()
    }
}

fn repo_field(view: &NewWorkspaceView, inner: f32) -> (El, f32) {
    let focused = view.focus == CreateField::Repo;
    let name = view.repo_name.clone();
    let path = fit_text(&view.repo_path, FS_CAPTION, (inner * 0.5).max(80.0), false);
    let mut body = row()
        .size(Size::Grow(1.0), Size::Fixed(18.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::Folder), 14.0, muted()))
        .child(fixed_label_medium(&name, FS_BODY, fg_text(), 18.0))
        .child(fixed_label(&path, FS_CAPTION, dim(), 16.0))
        .child(spacer());
    if view.repo_count > 1 {
        body = body.child(fixed_label(
            &format!("‹ › {} repositories", view.repo_count),
            FS_TINY,
            muted(),
            14.0,
        ));
    }
    labelled_field(
        "Repository",
        "newws.repo",
        body,
        focused,
        FIELD_H,
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Repo);
            s.new_workspace_cycle_repo(1);
        },
    )
}

fn setup_row(state: &State, view: &NewWorkspaceView, inner: f32) -> (El, f32) {
    let detail = match (view.include_entries, view.hook_commands) {
        (0, 0) => "Nothing to set up: no .worktreeinclude entries or trusted hooks".to_owned(),
        (files, hooks) => {
            let mut parts = Vec::new();
            if files > 0 {
                parts.push(format!("copy {files} listed from .worktreeinclude"));
            }
            if hooks > 0 {
                let noun = if hooks == 1 { "hook" } else { "hooks" };
                parts.push(format!("run {hooks} {noun} on {}", "on_worktree_created"));
            }
            parts.join(" · ")
        }
    };
    let detail = fit_text(&detail, FS_CAPTION, inner - 32.0 - 12.0, false);
    let enabled = view.include_entries + view.hook_commands > 0;
    let focused = view.focus == CreateField::Setup;
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(36.0))
            .gap(12.0)
            .align(Align::Center)
            .radius(RADIUS_SM)
            .border(
                if focused {
                    over(t().ring, t().panel_surface)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
            )
            .padding(Edges::xy(4.0, 0.0))
            .child(switch_control(
                state,
                "newws.setup",
                "Run setup",
                view.run_setup && enabled,
                |s: &mut State, _on| s.new_workspace_toggle_setup(),
            ))
            .child(
                col()
                    .size(Size::Grow(1.0), Size::Fixed(32.0))
                    .gap(1.0)
                    .child(fixed_label_medium("Run setup", FS_SMALL, fg_body(), 16.0))
                    .child(fixed_label(&detail, FS_CAPTION, muted(), 15.0)),
            ),
        36.0,
    )
}

fn preview_line(view: &NewWorkspaceView, inner: f32) -> (El, f32) {
    let text = if view.destination.is_empty() {
        "Enter a name to see where the worktree goes".to_owned()
    } else {
        format!("Branch {} · {}", view.branch, view.destination)
    };
    let text = fit_text(&text, FS_CAPTION, inner, false);
    (
        row()
            .size(Size::Grow(1.0), Size::Fixed(16.0))
            .child(fixed_label(&text, FS_CAPTION, muted(), 16.0)),
        16.0,
    )
}

// ---- cleanup ---------------------------------------------------------------------------------

const CLEANUP_W: f32 = 640.0;
const CLEANUP_ROW_H: f32 = 52.0;

fn tone_color(tone: EvidenceTone) -> Color {
    match tone {
        EvidenceTone::Good => green(),
        EvidenceTone::Warn => yellow(),
        EvidenceTone::Neutral => muted(),
    }
}

/// A tick box (`ui/checkbox.tsx`: 16px, `rounded-[4px]`, primary when checked).
fn checkbox(checked: bool, disabled: bool) -> El {
    let mut boxed = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(4.0)
        .center();
    if checked {
        boxed = boxed.fill(t().primary).child(El::icon(
            icons::svg(AppIcon::Check),
            12.0,
            t().primary_foreground,
        ));
    } else {
        boxed = boxed.border(
            over(if disabled { dim() } else { muted() }, t().panel_surface),
            1.0,
        );
    }
    boxed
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
    let name = fit_text(&row_view.name, FS_BODY, inner * 0.4, true);
    let branch = fit_text(&row_view.branch, FS_CAPTION, inner * 0.4, false);
    let mut tags = row().size(Size::Grow(1.0), Size::Fixed(15.0)).gap(0.0);
    let mut used = 0.0;
    let budget = inner - 16.0 - 16.0 - 12.0;
    for (i, tag) in row_view.tags.iter().enumerate() {
        let text = if i == 0 {
            tag.text.clone()
        } else {
            format!(" · {}", tag.text)
        };
        let w = text_width(&text, FS_CAPTION, false) + 1.0;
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
            fg_u8(23)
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
                    }),
            )
            .child(tags),
    );
    if pick {
        line = line.on_press(move |s: &mut State| s.cleanup_toggle_path(&path));
    }
    line
}

fn cleanup_dialog(state: &State, view: &CleanupView, width: f32, height: f32) -> El {
    let panel_w = CLEANUP_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    match view.phase {
        CleanupPhase::Pick => cleanup_pick(state, view, inner, &mut blocks),
        CleanupPhase::Confirm => cleanup_confirm(state, view, inner, &mut blocks),
        CleanupPhase::Removing => {
            blocks.push(title_block(
                "Removing workspaces",
                "Git is removing the selected worktrees.",
                inner,
            ));
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(40.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(El::icon(nav_icons::LOADER, 14.0, cyan()))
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
    dialog_frame(
        "cleanup.scrim",
        "Clean up workspaces",
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

fn cleanup_pick(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let description = if view.scanning {
        "Scanning worktrees…".to_owned()
    } else {
        "Remove worktrees you no longer need. Each row shows what git knows about it.".to_owned()
    };
    blocks.push(title_block("Clean up workspaces", &description, inner));
    let mut list = col()
        .key("cleanup.list")
        .role("list")
        .label("Removable workspaces")
        .size(
            Size::Grow(1.0),
            Size::Fixed(CLEANUP_ROW_H * view.rows.len().max(1) as f32),
        )
        .gap(0.0);
    if view.rows.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CLEANUP_ROW_H))
                .align(Align::Center)
                .padding(Edges::xy(8.0, 0.0))
                .child(fixed_label(
                    if view.scanning {
                        "Looking for removable workspaces…"
                    } else {
                        "No other workspaces to clean up"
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
            inner,
            true,
        ));
    }
    let list_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    blocks.push((list, list_h));
    let summary = if view.selected == 0 {
        format!(
            "{} safe to remove · Space to select, A selects them",
            view.safe
        )
    } else {
        format!("{} selected · {} safe to remove", view.selected, view.safe)
    };
    let remove_label = if view.selected == 0 {
        "Remove".to_owned()
    } else {
        format!("Remove {}", view.selected)
    };
    let mut buttons = vec![
        row()
            .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
            .align(Align::Center)
            .child(fixed_label(
                &fit_text(&summary, FS_SMALL, inner - 300.0, false),
                FS_SMALL,
                muted(),
                16.0,
            )),
    ];
    buttons.push(dialog_button(
        state,
        "cleanup.safe",
        "Select safe",
        ButtonKind::Ghost,
        view.safe > 0,
        |s: &mut State| s.cleanup_select_safe(),
    ));
    buttons.push(dialog_button(
        state,
        "cleanup.close",
        "Close",
        ButtonKind::Ghost,
        true,
        |s: &mut State| s.close_nav_overlay(),
    ));
    buttons.push(dialog_button(
        state,
        "cleanup.review",
        &remove_label,
        ButtonKind::Destructive,
        view.selected > 0,
        |s: &mut State| s.cleanup_review(),
    ));
    let mut line = row()
        .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
        .gap(8.0)
        .align(Align::Center);
    for button in buttons {
        line = line.child(button);
    }
    blocks.push((line, BUTTON_H));
}

fn cleanup_confirm(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let noun = if view.selected == 1 {
        "workspace"
    } else {
        "workspaces"
    };
    blocks.push(title_block(
        &format!("Remove {} {noun}?", view.selected),
        "The folders are deleted from disk. This cannot be undone.",
        inner,
    ));
    let rows_h = CLEANUP_ROW_H * view.rows.len().max(1) as f32;
    let mut list = col()
        .key("cleanup.confirm")
        .role("list")
        .label("Workspaces to remove")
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
                    &format!("and {} more", view.selected - view.rows.len()),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
            16.0,
        ));
    }
    if view.discarding > 0 {
        blocks.push(error_block(
            &format!(
                "{} {} uncommitted changes that will be lost",
                view.discarding,
                if view.discarding == 1 { "has" } else { "have" }
            ),
            inner,
        ));
    }
    blocks.push(footer(vec![
        dialog_button(
            state,
            "cleanup.back",
            "Back",
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.cleanup_back(),
        ),
        dialog_button(
            state,
            "cleanup.confirm.remove",
            &format!("Remove {}", view.selected),
            ButtonKind::Destructive,
            true,
            |s: &mut State| s.cleanup_confirm(),
        ),
    ]));
}

fn cleanup_done(state: &State, view: &CleanupView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    blocks.push(title_block(
        "Cleanup finished",
        "Here is what happened.",
        inner,
    ));
    let shown: Vec<&String> = view.results.iter().take(8).collect();
    let height = 20.0 * shown.len().max(1) as f32;
    let mut list = col().size(Size::Grow(1.0), Size::Fixed(height)).gap(0.0);
    for line in shown {
        let failed = line.starts_with("Failed");
        list = list.child(fixed_label(
            &fit_text(line, FS_BODY, inner, false),
            FS_BODY,
            if failed { red() } else { fg_body() },
            20.0,
        ));
    }
    blocks.push((list, height));
    blocks.push(footer(vec![dialog_button(
        state,
        "cleanup.done",
        "Close",
        ButtonKind::Primary,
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
        "Quick commands",
        "Saved commands you can type into the terminal in one click.",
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
        .label("Saved commands")
        .size(Size::Grow(1.0), Size::Fixed(list_h))
        .gap(0.0);
    if shown.is_empty() {
        list = list.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
                .align(Align::Center)
                .padding(Edges::xy(8.0, 0.0))
                .child(fixed_label("No quick commands yet", FS_BODY, muted(), 18.0)),
        );
    }
    for &(index, saved) in &shown {
        list = list.child(quick_row(state, view, index, saved, inner));
    }
    blocks.push((list, list_h));
    let label_focus = view.focus == QuickField::Label;
    blocks.push(labelled_field(
        "Label",
        "quick.label",
        field_text(state, "quick.label", "Run tests", label_focus, inner - 26.0),
        label_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Label),
    ));
    let command_focus = view.focus == QuickField::Command;
    blocks.push(labelled_field(
        "Command",
        "quick.command",
        field_text(
            state,
            "quick.command",
            "cargo test",
            command_focus,
            inner - 26.0,
        ),
        command_focus,
        FIELD_H,
        |s: &mut State| s.quick_manage_focus(QuickField::Command),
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
                "Press Enter after typing",
                view.enter,
                |s: &mut State, _on| s.quick_manage_toggle_enter(),
            ))
            .child(fixed_label_medium(
                "Press Enter after typing",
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
        dialog_button(
            state,
            "quick.close",
            "Close",
            ButtonKind::Ghost,
            true,
            |s: &mut State| s.close_nav_overlay(),
        ),
        dialog_button(
            state,
            "quick.add",
            "Add command",
            ButtonKind::Primary,
            true,
            |s: &mut State| s.add_quick_command(),
        ),
    ]));
    let (body, panel_h) = stack(panel("quick.panel"), blocks);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    let list_h = QUICK_ROW_H * view.commands.len().max(1) as f32;
    let mut heights = vec![
        44.0,
        list_h,
        LABEL_H + 6.0 + FIELD_H,
        LABEL_H + 6.0 + FIELD_H,
        24.0,
    ];
    if view.error.is_some() {
        heights.push(32.0);
    }
    heights.push(BUTTON_H);
    let w = inner - 26.0;
    report_dialog_field(state, "quick.label", left, top, block_y(&heights, 2), w);
    report_dialog_field(state, "quick.command", left, top, block_y(&heights, 3), w);
    dialog_frame(
        "quick.scrim",
        "Quick commands",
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
        .size(Size::Grow(1.0), Size::Fixed(QUICK_ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 4.0, 0.0))
        .gap(10.0)
        .align(Align::Center)
        .fill(if selected {
            fg_u8(23)
        } else {
            Color::TRANSPARENT
        })
        .child(El::icon(nav_icons::ZAP, 13.0, muted()))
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
            format!("Remove {}", saved.label),
            12.0,
            false,
            move |s: &mut State| s.remove_quick_command(index),
        ))
}
