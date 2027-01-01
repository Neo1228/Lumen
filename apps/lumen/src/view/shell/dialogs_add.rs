//! The "Add a project" dialog: three ways to add (open a folder, clone from a URL, create a new
//! repository), each page with its fields, the git error under them and, while a clone runs, git's
//! phase and percentage. Same surface as the other workspace dialogs.

use crate::icons::{self, AppIcon};
use crate::state::{ADD_REPO_ACTIONS, AddRepoField, AddRepoStep, AddRepoView, FieldBox};
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_LG, SPACE_MD, SPACE_XS};
use crate::view::dialog_scroll::{Fitted, fit_panel};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::dialogs::{
    ButtonVariant, DIALOG_GAP, DIALOG_PAD, FIELD_H, LABEL_H, dialog_frame, field_text, footer,
    footer_button, labelled_field, nav_error, panel, title_block,
};
use crate::view::shell::nav_icons;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HALF, ALPHA_HOVER, ALPHA_ROW_HOVER, ALPHA_TINT, CONTROL, CONTROL_COMPACT, CONTROL_LARGE,
    FS_BODY, FS_CAPTION, FS_EMPHASIS, FS_SMALL, FS_TITLE, ICON_LG, ICON_MD, ICON_SM, LINE_H_BODY,
    LINE_H_SMALL, LINE_H_TITLE, RADIUS_MD, RADIUS_SM, RADIUS_XS, cyan, dim, edges, fg_body,
    fg_text, muted, over,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, hairline, is_hovered, keycap, popover_surface, spacer,
};
use lumen_i18n::Arg;

const ADD_W: f32 = 512.0;
/// Card: a 20px title, 2px, a 20px description, 10px above and below, 1px borders.
const CARD_H: f32 = 64.0;
/// Secondary row: a 20px title and a 16px description, 10px above and below, 1px borders.
const ROW_H: f32 = 56.0;
/// Gap between the start page's blocks.
const START_GAP: f32 = SPACE_LG;
const HOST_H: f32 = CONTROL;
const PROGRESS_H: f32 = CONTROL_LARGE;
const BACK_H: f32 = CONTROL_COMPACT;

pub(in crate::view) fn add_repo_dialog(
    state: &State,
    view: &AddRepoView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = ADD_W.min(width - 32.0);
    let inner = panel_w - 2.0 * DIALOG_PAD - 2.0;
    let mut blocks: Vec<(El, f32)> = Vec::new();
    let mut fields: Vec<(&'static str, usize, f32)> = Vec::new();
    match view.step {
        AddRepoStep::Start => start_page(state, view, inner, &mut blocks),
        AddRepoStep::Open => {
            let (hint, title) = (tr("addrepo.open.hint"), tr("addrepo.open.title"));
            page_head(state, &title, &hint, inner, &mut blocks);
            field_block(
                state,
                view,
                AddRepoField::Path,
                inner,
                &mut blocks,
                &mut fields,
            );
            browse_block(state, AddRepoField::Path, &mut blocks);
            blocks.push((
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .child(fixed_label(
                        &tr("nav_flows.addrepo.drop_hint"),
                        FS_SMALL,
                        dim(),
                        LINE_H_SMALL,
                    )),
                16.0,
            ));
            page_foot(state, view, &tr("addrepo.open.button"), inner, &mut blocks);
        }
        AddRepoStep::Clone => {
            let (hint, title) = (tr("addrepo.clone.hint"), tr("addrepo.clone.title"));
            page_head(state, &title, &hint, inner, &mut blocks);
            field_block(
                state,
                view,
                AddRepoField::Url,
                inner,
                &mut blocks,
                &mut fields,
            );
            parent_block(state, view, inner, &mut blocks, &mut fields);
            target_line(view, inner, &mut blocks);
            page_foot(
                state,
                view,
                &if view.busy {
                    tr("addrepo.cloning")
                } else {
                    tr("addrepo.clone.button")
                },
                inner,
                &mut blocks,
            );
        }
        AddRepoStep::Create => {
            let (hint, title) = (tr("addrepo.create.hint"), tr("addrepo.create.title"));
            page_head(state, &title, &hint, inner, &mut blocks);
            field_block(
                state,
                view,
                AddRepoField::Name,
                inner,
                &mut blocks,
                &mut fields,
            );
            field_block(
                state,
                view,
                AddRepoField::Parent,
                inner,
                &mut blocks,
                &mut fields,
            );
            browse_block(state, AddRepoField::Parent, &mut blocks);
            target_line(view, inner, &mut blocks);
            page_foot(
                state,
                view,
                &tr(if view.busy {
                    "newws.creating"
                } else {
                    "addrepo.create.button"
                }),
                inner,
                &mut blocks,
            );
        }
    }
    let heights: Vec<f32> = blocks.iter().map(|(_, h)| *h).collect();
    let gap = if view.step == AddRepoStep::Start {
        START_GAP
    } else {
        DIALOG_GAP
    };
    let count = blocks.len();
    let content: f32 = heights.iter().sum();
    let panel_h = 2.0 * DIALOG_PAD + content + gap * count.saturating_sub(1) as f32;
    let mut body = panel("addrepo.panel").gap(gap);
    for (block, _) in blocks {
        body = body.child(block);
    }
    body = body.child(close_button(state, panel_w));
    if view.step == AddRepoStep::Start && view.host_open {
        let head = if view.projects == 0 {
            LINE_H_TITLE + SPACE_XS + LINE_H_BODY
        } else {
            LINE_H_TITLE
        };
        let host_top = DIALOG_PAD + 1.0 + head + (8.0 + DIALOG_GAP - START_GAP) + START_GAP;
        body = body.child(host_menu(state, view, host_top));
    }
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let Fitted {
        panel: body,
        panel_h,
        offset,
    } = fit_panel(state, "addrepo", body, panel_w, panel_h, height, (1, 1));
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    for (key, index, text_w) in fields {
        let block_top =
            DIALOG_PAD + heights.iter().take(index).sum::<f32>() + DIALOG_GAP * index as f32;
        state.report_field_box(
            key,
            FieldBox {
                x: left + DIALOG_PAD + SPACE_LG,
                y: top - offset + block_top + LABEL_H + SPACE_XS + (FIELD_H - LINE_H_BODY) / 2.0,
                w: text_w,
                h: LINE_H_BODY,
                font: FS_BODY,
            },
        );
    }
    dialog_frame(
        "addrepo.scrim",
        &tr("addrepo.title"),
        body,
        panel_w,
        panel_h,
        width,
        height,
    )
}

/// The back link and the title block of a field page.
fn page_head(state: &State, title: &str, hint: &str, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let back = tr("addrepo.back");
    let hovered = is_hovered(state, "addrepo.back");
    let back_w = (text_width_px(&back, FS_SMALL, false) + 12.0 + 4.0).ceil();
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(BACK_H))
            .align(Align::Center)
            .child(
                crate::view::widgets::press::Pressable::new("addrepo.back", back.clone()).build(
                    row()
                        .size(Size::Fixed(back_w), Size::Fixed(BACK_H))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(El::icon(
                            icons::svg(AppIcon::ArrowLeft),
                            ICON_SM,
                            if hovered { fg_text() } else { muted() },
                        ))
                        .child(fixed_label(
                            &back,
                            FS_SMALL,
                            if hovered { fg_text() } else { muted() },
                            LINE_H_SMALL,
                        )),
                    |s: &mut State| s.add_repo_back(),
                ),
            ),
        BACK_H,
    ));
    blocks.push(title_block(title, hint, inner));
}

/// One labelled field of the page; remembers it so the dialog can report its text box.
fn field_block(
    state: &State,
    view: &AddRepoView,
    field: AddRepoField,
    inner: f32,
    blocks: &mut Vec<(El, f32)>,
    fields: &mut Vec<(&'static str, usize, f32)>,
) {
    let (key, label, placeholder, data) = match field {
        AddRepoField::Path => (
            "addrepo.path",
            tr("addrepo.path"),
            tr("addrepo.parent.placeholder"),
            &view.path,
        ),
        AddRepoField::Url => (
            "addrepo.url",
            tr("addrepo.url"),
            tr("addrepo.url.placeholder"),
            &view.url,
        ),
        AddRepoField::Parent => (
            "addrepo.parent",
            tr("addrepo.parent"),
            tr("addrepo.parent.placeholder"),
            &view.parent,
        ),
        AddRepoField::Name => (
            "addrepo.name",
            tr("addrepo.name"),
            tr("addrepo.name.placeholder"),
            &view.name,
        ),
    };
    let _ = data;
    let focused = view.focus == field && !view.busy;
    let text_w = (inner - 24.0 - 2.0).max(80.0);
    let body = field_text(state, key, &placeholder, focused, text_w);
    let (block, height) =
        labelled_field(&label, key, body, focused, FIELD_H, move |s: &mut State| {
            s.add_repo_focus(field);
        });
    fields.push((key, blocks.len(), text_w));
    blocks.push((block, height));
}

/// The parent folder field with "Browse…" beside it, where the system has a native chooser.
fn parent_block(
    state: &State,
    view: &AddRepoView,
    inner: f32,
    blocks: &mut Vec<(El, f32)>,
    fields: &mut Vec<(&'static str, usize, f32)>,
) {
    const BROWSE_W: f32 = 96.0;
    let chooser = state.folder_chooser_available();
    let field_w = if chooser {
        inner - BROWSE_W - 8.0
    } else {
        inner
    };
    field_block(state, view, AddRepoField::Parent, field_w, blocks, fields);
    if !chooser {
        return;
    }
    let Some((field, height)) = blocks.pop() else {
        return;
    };
    let button = footer_button(
        state,
        "addrepo.browse",
        &tr("nav_flows.addrepo.browse"),
        ButtonVariant::Ghost,
        true,
        |s: &mut State| s.add_repo_browse(AddRepoField::Parent),
    );
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .align(Align::End)
            .gap(SPACE_MD)
            .child(
                col()
                    .size(Size::Fixed(field_w), Size::Fixed(height))
                    .child(field),
            )
            .child(button),
        height,
    ));
}

/// "Browse…" under a folder field, where the system has a native chooser.
fn browse_block(state: &State, field: AddRepoField, blocks: &mut Vec<(El, f32)>) {
    if !state.folder_chooser_available() {
        return;
    }
    let button = footer_button(
        state,
        "addrepo.browse",
        &tr("nav_flows.addrepo.browse"),
        ButtonVariant::Ghost,
        true,
        move |s: &mut State| s.add_repo_browse(field),
    );
    blocks.push(footer(vec![button]));
}

/// `Will be created at <path>`, a muted line under the fields once the path is known.
fn target_line(view: &AddRepoView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let Some(target) = &view.target else {
        return;
    };
    let text = fit_text(
        &tr_args("addrepo.target", &[("path", Arg::Str(target))]),
        FS_SMALL,
        inner,
        false,
    );
    blocks.push((
        row()
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
            .child(fixed_label(&text, FS_SMALL, dim(), LINE_H_SMALL)),
        16.0,
    ));
}

/// Error line, running-clone progress and the primary button of a field page.
fn page_foot(
    state: &State,
    view: &AddRepoView,
    primary_label: &str,
    inner: f32,
    blocks: &mut Vec<(El, f32)>,
) {
    if let Some(error) = &view.error {
        blocks.push(nav_error(error, inner));
    }
    if view.busy {
        blocks.push(progress_block(view, inner));
    }
    let primary = footer_button(
        state,
        "addrepo.submit",
        primary_label,
        ButtonVariant::Primary,
        !view.busy,
        |s: &mut State| s.add_repo_submit(),
    );
    let secondary = if view.busy {
        footer_button(
            state,
            "addrepo.cancel",
            &tr("addrepo.cancel"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.add_repo_cancel(),
        )
    } else {
        footer_button(
            state,
            "addrepo.close",
            &tr("common.cancel"),
            ButtonVariant::Outline,
            true,
            |s: &mut State| s.close_nav_overlay(),
        )
    };
    blocks.push(footer(vec![secondary, primary]));
}

/// Git's phase, its percentage and a thin bar.
fn progress_block(view: &AddRepoView, inner: f32) -> (El, f32) {
    let phase = if view.phase.is_empty() {
        tr("addrepo.preparing")
    } else {
        view.phase.clone()
    };
    let percent = format!("{}%", view.percent);
    let bar_w = inner;
    let filled = (bar_w * f32::from(view.percent) / 100.0).round();
    (
        col()
            .key("addrepo.progress")
            .role("progressbar")
            .label(format!("{phase} {percent}"))
            .size(Size::Grow(1.0), Size::Fixed(PROGRESS_H))
            .gap(SPACE_XS)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .align(Align::Center)
                    .child(crate::view::widgets::loading_spinner(ICON_SM, cyan()))
                    .child(row().size(Size::Fixed(6.0), Size::Fixed(1.0)))
                    .child(fixed_label(
                        &fit_text(&phase, FS_SMALL, inner - 60.0, false),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
                    ))
                    .child(spacer())
                    .child(fixed_label(&percent, FS_SMALL, muted(), LINE_H_SMALL)),
            )
            .child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(6.0))
                    .radius(RADIUS_XS)
                    .fill(fg_u8(ALPHA_HOVER))
                    .clip_rounded()
                    .child(crate::view::widgets::progress_fill(
                        "addrepo.progress.fill",
                        bar_w,
                        filled,
                        6.0,
                        fg_text(),
                    )),
            ),
        PROGRESS_H,
    )
}

fn action_parts(step: AddRepoStep) -> (&'static str, &'static str, &'static str) {
    match step {
        AddRepoStep::Open => (
            "addrepo.open.title",
            "addrepo.open.desc",
            icons::svg(AppIcon::FolderOpen),
        ),
        AddRepoStep::Clone => (
            "addrepo.clone.title",
            "addrepo.clone.desc",
            nav_icons::GIT_PULL_REQUEST,
        ),
        _ => (
            "addrepo.create.title",
            "addrepo.create.desc",
            icons::svg(AppIcon::Plus),
        ),
    }
}

/// One start-page action: a 28px glyph tile, title, description and, when highlighted, the Enter
/// keycap. `primary` draws the bordered card, the others a row of the grouped list.
fn start_action(
    state: &State,
    index: usize,
    step: AddRepoStep,
    selected: bool,
    primary: bool,
    enabled: bool,
    (width, height): (f32, f32),
) -> (El, f32) {
    let (title_id, desc_id, svg) = action_parts(step);
    let key = format!("addrepo.action.{index}");
    let hovered = is_hovered(state, &key);
    let title = tr(title_id);
    let desc = tr(desc_id);
    let fill = if selected {
        fg_u8(ALPHA_TINT)
    } else if hovered {
        fg_u8(ALPHA_HOVER)
    } else {
        Color::TRANSPARENT
    };
    // Padding, border, icon, gaps and the keycap leave this much for the words; a description
    // that needs a second line grows the row instead of losing its end.
    let line_h = if primary { 20.0 } else { 16.0 };
    let text_w = (width - 2.0 - 24.0 - 28.0 - 12.0 - 36.0).max(80.0);
    let lines = crate::view::text::wrap_to_width(&desc, FS_SMALL, text_w, false);
    let extra = line_h * lines.len().saturating_sub(1) as f32;
    let height = height + extra;
    let mut words = col()
        .size(Size::Grow(1.0), Size::Fixed(40.0 + extra))
        .gap(0.0)
        .justify(Justify::Center)
        .child(fixed_label_medium(
            &title,
            FS_EMPHASIS,
            fg_text(),
            LINE_H_BODY,
        ));
    for line in lines {
        words = words.child(fixed_label(&line, FS_SMALL, muted(), line_h));
    }
    let mut item = crate::view::widgets::press::Pressable::new(key, title)
        .rest(fill)
        .build(
            row()
                .size(Size::Grow(1.0), Size::Fixed(height))
                .gap(SPACE_LG)
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(CONTROL), Size::Fixed(CONTROL))
                        .radius(RADIUS_MD)
                        .center()
                        .fill(if selected {
                            over(t().surface, t().selected)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(El::icon(
                            svg,
                            ICON_LG,
                            if selected { fg_text() } else { muted() },
                        )),
                )
                .child(words),
            move |s: &mut State| s.add_repo_choose(step),
        );
    if selected {
        item = item.child(keycap("⏎"));
    }
    if !enabled {
        item = item
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    if primary {
        item = item.radius(RADIUS_MD).border(
            over(
                if selected { t().ring } else { t().border },
                t().surface_raised,
            ),
            1.0,
        );
    }
    (item, height)
}

/// `Host` label and the select that picks where the project lives.
fn host_row(state: &State, view: &AddRepoView) -> El {
    let hovered = is_hovered(state, "addrepo.host");
    let current = view
        .hosts
        .get(view.host)
        .map(|(label, _)| label.clone())
        .unwrap_or_default();
    let label = fit_text(&current, FS_SMALL, 200.0, true);
    let label_w = text_width_px(&label, FS_SMALL, true) + 1.0;
    // The label, a 14px chevrons icon, and the padding and gap around them.
    let select_w = (label_w + 12.0 + 4.0 + 14.0 + 14.0).ceil();
    row()
        .size(Size::Grow(1.0), Size::Fixed(HOST_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_medium(
            &tr("addrepo.host"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(
            crate::view::widgets::press::Pressable::new("addrepo.host", tr("addrepo.host_menu"))
                .rest(if hovered || view.host_open {
                    fg_u8(ALPHA_HOVER)
                } else {
                    fg_u8(ALPHA_ROW_HOVER)
                })
                .build(
                    row()
                        .size(Size::Fixed(select_w), Size::Fixed(HOST_H))
                        .radius(RADIUS_MD)
                        .border(over(t().border, t().surface_raised), 1.0)
                        .padding(edges(SPACE_LG, 0.0, 0.0, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(fixed_label_medium(
                            &label,
                            FS_SMALL,
                            fg_text(),
                            LINE_H_SMALL,
                        ))
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronsUpDown),
                            ICON_MD,
                            fg_u8(ALPHA_HALF),
                        )),
                    |s: &mut State| s.add_repo_toggle_host_menu(),
                ),
        )
}

/// The list under the host select: this computer and each saved remote host.
fn host_menu(state: &State, view: &AddRepoView, host_top: f32) -> El {
    const ITEM_H: f32 = CONTROL_LARGE;
    let width = 300.0_f32;
    let mut list = popover_surface("addrepo.host.menu")
        .role("listbox")
        .label(tr("addrepo.host_menu"))
        .size(
            Size::Fixed(width),
            Size::Fixed(view.hosts.len() as f32 * ITEM_H + 2.0 + 8.0),
        )
        .padding(Edges::all(SPACE_XS))
        .gap(0.0);
    for (index, (label, address)) in view.hosts.iter().enumerate() {
        let key = format!("addrepo.host.{index}");
        let selected = index == view.host;
        let hovered = is_hovered(state, &key);
        let shown = fit_text(label, FS_SMALL, width - 8.0 - 16.0 - 24.0 - 80.0, false);
        let mut item = crate::view::widgets::press::Pressable::new(key, label.clone())
            .rest(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(selected)
                    .size(Size::Grow(1.0), Size::Fixed(ITEM_H))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(fixed_label_medium(
                        &shown,
                        FS_SMALL,
                        fg_text(),
                        LINE_H_SMALL,
                    )),
                move |s: &mut State| s.add_repo_select_host(index),
            );
        if !address.is_empty() {
            item = item.child(fixed_label(
                &fit_text(address, FS_CAPTION, 80.0, false),
                FS_CAPTION,
                muted(),
                LINE_H_SMALL,
            ));
        }
        item = item.child(spacer());
        if selected {
            item = item.child(El::icon(icons::svg(AppIcon::Check), ICON_MD, fg_text()));
        }
        list = list.child(item);
    }
    // Under the select: panel pad and border, title block and gap, the host row.
    list.absolute(40.0, host_top - DIALOG_PAD - 1.0 + HOST_H + 4.0)
}

/// `top-4 right-4` close control of the dialog.
fn close_button(state: &State, panel_w: f32) -> El {
    crate::view::widgets::controls::dialog_close(
        state,
        "addrepo.close_x",
        &tr("overlay.action.close"),
        |s: &mut State| s.close_nav_overlay(),
    )
    .absolute(
        panel_w - 10.0 - 28.0 - DIALOG_PAD - 1.0,
        13.0 - DIALOG_PAD - 1.0,
    )
}

fn start_page(state: &State, view: &AddRepoView, inner: f32, blocks: &mut Vec<(El, f32)>) {
    let description = if view.projects == 0 {
        tr("addrepo.subtitle_empty")
    } else {
        String::new()
    };
    // The title block, plus the gap to the host row.
    let text_h = if view.projects == 0 {
        LINE_H_TITLE + SPACE_XS + LINE_H_BODY
    } else {
        LINE_H_TITLE
    };
    let head_h = text_h + (8.0 + DIALOG_GAP - START_GAP);
    blocks.push((
        col()
            .size(Size::Grow(1.0), Size::Fixed(head_h))
            .gap(SPACE_XS)
            .child(
                El::text(tr("addrepo.title"), FS_TITLE, fg_text())
                    .semibold()
                    .size(
                        Size::Fixed(text_width_px(&tr("addrepo.title"), FS_TITLE, true) + 1.0),
                        Size::Fixed(24.0),
                    ),
            )
            .then_if(view.projects == 0, |el| {
                el.child(fixed_label(
                    &fit_text(&description, FS_BODY, inner, false),
                    FS_BODY,
                    muted(),
                    LINE_H_BODY,
                ))
            }),
        head_h,
    ));
    blocks.push((host_row(state, view), HOST_H));
    let remote = view.host != 0;
    blocks.push(start_action(
        state,
        0,
        ADD_REPO_ACTIONS[0],
        view.cursor == 0,
        true,
        true,
        (inner, CARD_H),
    ));
    let other = tr("addrepo.other").to_uppercase();
    let [(clone_row, clone_h), (create_row, create_h)] = [1, 2].map(|index| {
        start_action(
            state,
            index,
            ADD_REPO_ACTIONS[index],
            view.cursor == index,
            false,
            !remote,
            (inner, ROW_H - 1.0),
        )
    });
    // The rule between the rows and the border round them.
    let group_h = clone_h + create_h + 4.0;
    let group = col()
        .key("addrepo.other")
        .role("list")
        .label(tr("addrepo.other"))
        .size(Size::Grow(1.0), Size::Fixed(group_h))
        .radius(RADIUS_MD)
        .border(over(t().border_raised, t().surface_raised), 1.0)
        .clip()
        .child(clone_row)
        .child(hairline(over(t().border, t().surface_raised), 1.0))
        .child(create_row);
    // The label sits 6px above the grouped list.
    let block_h = 16.0 + 6.0 + group_h;
    blocks.push((
        col()
            .size(Size::Grow(1.0), Size::Fixed(block_h))
            .gap(SPACE_XS)
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .child(fixed_label_medium(&other, FS_SMALL, muted(), LINE_H_SMALL)),
            )
            .child(group),
        block_h,
    ));
    let _ = fg_body();
}
