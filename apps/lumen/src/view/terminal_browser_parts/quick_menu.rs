//! The quick-commands menu (search, two-line rows with copy/edit/delete, "Add command…") and its
//! add/edit and delete dialogs.

use crate::view::theme::RADIUS_MD;
use crate::view::theme::{ICON_MD, ICON_SM, RADIUS_XS};
use lumen_state::terminal_browser_parts::{
    QuickEditor, QuickEditorError, QuickEditorField, quick_matches,
};

use super::dialog_kit::{
    BUTTON_H, FIELD_BLOCK_H, PAD, button, danger_button, error_block, field, footer, frame,
    menu_frame, panel_height, stacked, title_block,
};
use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::i18n::Arg;
use crate::state::{AgentPermission, QuickCommand};
use crate::view::dialog_scroll::fit_panel;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_mono_text, fit_text, mono_width};
use crate::view::theme::{FS_SMALL, FS_TINY, RADIUS_SM, edges, fg_text, muted, over, red, wash};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, hit_target, is_hovered, popover_surface, switch_control,
};

/// `w-120`.
const W: f32 = 480.0;
const ROW_H: f32 = 52.0;
/// Row plus its `my-0.5` margins.
const PITCH: f32 = 56.0;
/// 9px top inset (border, panel padding and the search wrapper's inset), 44px search row and
/// the 1px divider under it (measured on the reference at 4x).
const SEARCH_H: f32 = 54.0;
/// 1px divider, 4px padding, 30px row, 4px padding and the 6px panel bottom padding.
const FOOT_H: f32 = 45.0;
const ROWS_MAX: usize = 5;
const NONE_H: f32 = 48.0;

/// The open overlay: the add/edit or delete dialog when one is up, else the menu.
pub(in crate::view) fn overlay(state: &State, width: f32, height: f32) -> El {
    if let Some(index) = state.quick_delete_pending() {
        return delete_dialog(state, index, width, height);
    }
    if let Some(editor) = state.quick_editor() {
        return editor_dialog(state, editor, width, height);
    }
    menu(state, width, height)
}

/// A 20x20 painted chip inside a 24x24 hit target.
fn icon_button(
    state: &State,
    key: String,
    label: String,
    svg: &'static str,
    hot: Color,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    hit_target(
        crate::view::widgets::press::Pressable::new(key, label).build(row(), press),
        row()
            .size(Size::Fixed(20.0), Size::Fixed(20.0))
            .radius(RADIUS_XS)
            .center()
            .fill(if hovered {
                t().accent
            } else {
                Color::TRANSPARENT
            })
            .child(El::icon(svg, ICON_SM, if hovered { hot } else { muted() })),
    )
}

fn menu(state: &State, width: f32, height: f32) -> El {
    let panel_w = W.min(width - 16.0);
    let inner = panel_w;
    // Panel padding+border (7px) is folded into each row's inset so content is 466px wide and
    // inner rows 458px, like the reference `p-[6px]` panel with `mx-1` rows.
    let content = inner - 14.0;
    let query = state.quick_query().to_owned();
    let cursor = state.quick_menu_cursor();
    let shown: Vec<_> = state
        .visible_quick_commands()
        .into_iter()
        .enumerate()
        .filter(|(_, (_, c))| quick_matches(&query, &c.label, &c.command))
        .collect();
    let at = shown
        .iter()
        .position(|(visible_index, _)| *visible_index == cursor)
        .unwrap_or(0);
    let first = at.saturating_sub(ROWS_MAX - 1);
    let window: Vec<_> = shown.iter().skip(first).take(ROWS_MAX).collect();
    let list_h = if window.is_empty() {
        NONE_H
    } else {
        PITCH * window.len() as f32
    };
    let panel_h = 2.0 + SEARCH_H + 8.0 + list_h + FOOT_H;
    let divider = || {
        col()
            .size(Size::Fixed(inner), Size::Fixed(1.0))
            .padding(edges(7.0, 0.0, 7.0, 0.0))
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(1.0))
                    .fill(over(wash(t().border, t().border.a / 2), t().popover)),
            )
    };
    let search = col()
        .size(Size::Fixed(inner), Size::Fixed(SEARCH_H - 1.0))
        .padding(edges(7.0, 9.0, 7.0, 0.0))
        .child(
            row()
                .size(Size::Fixed(content), Size::Fixed(44.0))
                .padding(Edges::xy(8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .radius(RADIUS_SM)
                .fill(over(wash(t().secondary, 77), t().popover))
                .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
                .child(
                    El::text_input("quick.search", query.clone(), FS_SMALL, fg_text())
                        .placeholder(tr("terminal_browser.quick.search"))
                        .on_input(|s: &mut State, text: &str| s.quick_set_query(text))
                        .on_submit(|s: &mut State, _: &str| s.quick_run_first_match())
                        .size(Size::Grow(1.0), Size::Fixed(28.0)),
                ),
        );
    let mut list = col()
        .size(Size::Fixed(inner), Size::Fixed(list_h + 8.0))
        .padding(edges(7.0, 4.0, 7.0, 4.0));
    if window.is_empty() {
        list = list.child(
            row()
                .size(Size::Fixed(content), Size::Fixed(NONE_H))
                .center()
                .child(fixed_label(
                    &tr("terminal_browser.quick.none"),
                    FS_TINY,
                    muted(),
                    16.0,
                )),
        );
    }
    for (visible_index, (index, command)) in window
        .iter()
        .map(|entry| &entry.0)
        .zip(window.iter().map(|entry| &entry.1))
    {
        let (index, visible_index) = (*index, *visible_index);
        let selected = visible_index == cursor;
        let run_key = format!("quick.row.{index}");
        let copy_key = format!("quick.copy.{index}");
        let edit_key = format!("quick.edit.{index}");
        let delete_key = format!("quick.delete.{index}");
        let reveal = selected
            || [&run_key, &copy_key, &edit_key, &delete_key]
                .iter()
                .any(|key| is_hovered(state, key));
        // 8px padding each side, play icon 12, two 8px gaps, three 24px hit targets with 2px gaps.
        let row_w = content - 8.0;
        let text_w = (row_w - 16.0 - 12.0 - 16.0 - 3.0 * 24.0 - 4.0).max(40.0);
        let label = fit_text(&command.label, FS_SMALL, text_w, true);
        let body = fit_mono_text(&preset_summary(state, command), FS_TINY, text_w);
        let mut actions = row()
            .gap(2.0)
            .align(Align::Center)
            .size(Size::Fixed(76.0), Size::Fixed(24.0));
        if reveal {
            actions = actions
                .child(icon_button(
                    state,
                    copy_key,
                    tr("terminal_browser.quick.copy"),
                    icons::svg(AppIcon::Copy),
                    fg_text(),
                    move |s: &mut State| s.quick_copy(index),
                ))
                .child(icon_button(
                    state,
                    edit_key,
                    tr("terminal_browser.quick.edit"),
                    icons::svg(AppIcon::Pencil),
                    fg_text(),
                    move |s: &mut State| s.quick_editor_edit(index),
                ))
                .child(icon_button(
                    state,
                    delete_key,
                    tr("terminal_browser.quick.delete"),
                    icons::svg(AppIcon::Trash),
                    red(),
                    move |s: &mut State| s.quick_delete_ask(index),
                ));
        }
        list = list.child(
            row()
                .size(Size::Fixed(content), Size::Fixed(PITCH))
                .padding(Edges::xy(4.0, 2.0))
                .child(
                    row()
                        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                        .radius(RADIUS_MD)
                        .padding(Edges::xy(8.0, 0.0))
                        .gap(8.0)
                        .align(Align::Center)
                        .fill(if selected {
                            t().accent
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(
                            row()
                                .key(run_key)
                                .role("menuitem")
                                .label(tr_args(
                                    "terminal_browser.quick.run",
                                    &[("label", Arg::Str(&command.label))],
                                ))
                                .focusable(true)
                                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                                .gap(8.0)
                                .align(Align::Center)
                                .on_press(move |s: &mut State| s.run_quick_command(index))
                                .child(El::icon(
                                    if command.is_agent_prompt() {
                                        crate::view::shell::popovers::agent_prompt_icon()
                                    } else {
                                        icons::svg(AppIcon::Play)
                                    },
                                    ICON_SM,
                                    muted(),
                                ))
                                .child(
                                    col()
                                        .size(Size::Grow(1.0), Size::Fixed(40.0))
                                        .child(fixed_label_medium(
                                            &label,
                                            FS_SMALL,
                                            fg_text(),
                                            20.0,
                                        ))
                                        .child(El::mono(body.clone(), FS_TINY, muted()).size(
                                            Size::Fixed(mono_width(&body, FS_TINY) + 1.0),
                                            Size::Fixed(18.0),
                                        )),
                                ),
                        )
                        .child(actions),
                ),
        );
    }
    let add = tr("terminal_browser.quick.add");
    let footer_row = col()
        .size(Size::Fixed(inner), Size::Fixed(FOOT_H))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .child(divider())
        .child(
            col()
                .size(Size::Fixed(content), Size::Fixed(FOOT_H - 1.0))
                .padding(Edges::all(4.0))
                .child(
                    row()
                        .key("quick.add")
                        .role("button")
                        .label(add.clone())
                        .focusable(true)
                        .size(Size::Grow(1.0), Size::Fixed(30.0))
                        .radius(RADIUS_SM)
                        .padding(Edges::xy(8.0, 0.0))
                        .gap(8.0)
                        .align(Align::Center)
                        .fill(if is_hovered(state, "quick.add") {
                            t().accent
                        } else {
                            Color::TRANSPARENT
                        })
                        .on_press(|s: &mut State| s.quick_editor_new())
                        .child(El::icon(icons::svg(AppIcon::Plus), ICON_MD, muted()))
                        .child(fixed_label(&add, FS_SMALL, muted(), 16.0)),
                ),
        );
    let panel = popover_surface("quick.menu")
        .padding(Edges::all(0.0))
        .role("menu")
        .label(tr("shell.popovers.quick_commands"))
        .child(search)
        .child(divider())
        .child(list)
        .child(footer_row);
    menu_frame(
        "quick.menu.scrim",
        &tr("shell.popovers.quick_commands"),
        panel,
        (panel_w, panel_h),
        (width, height),
        |s: &mut State| s.close_nav_overlay(),
    )
}

fn editor_error(error: &QuickEditorError) -> String {
    match error {
        QuickEditorError::CommandRequired => tr("terminal_browser.quick.err_required"),
        QuickEditorError::TooLong => tr("terminal_browser.quick.err_long"),
        QuickEditorError::Full => tr("terminal_browser.quick.err_full"),
        QuickEditorError::Save(err) => {
            tr_args("terminal_browser.quick.err_save", &[("err", Arg::Str(err))])
        }
    }
}

/// A label next to a switch, one 24px line.
fn switch_line(
    state: &State,
    key: &'static str,
    label: &str,
    on: bool,
    toggle: fn(&mut State, bool),
    inner: f32,
) -> El {
    let shown = fit_text(label, FS_SMALL, inner - 44.0, false);
    row()
        .size(Size::Fixed(inner), Size::Fixed(24.0))
        .gap(10.0)
        .align(Align::Center)
        .child(switch_control(state, key, label, on, toggle))
        .child(fixed_label(&shown, FS_SMALL, fg_text(), 16.0))
}

fn editor_dialog(state: &State, editor: &QuickEditor, width: f32, height: f32) -> El {
    let panel_w = 400.0_f32.min(width - 16.0);
    let inner = panel_w - 2.0 * PAD - 2.0;
    let title = tr(if editor.index.is_some() {
        "terminal_browser.quick.edit_title"
    } else {
        "terminal_browser.quick.new_title"
    });
    let (title_el, title_h) = title_block(&title, &tr("terminal_browser.quick.edit_desc"), inner);
    let fields_h = 2.0 * FIELD_BLOCK_H + 8.0;
    let fields = col()
        .gap(8.0)
        .size(Size::Fixed(inner), Size::Fixed(fields_h))
        .child(field(
            state,
            "quick.edit.label",
            &tr("terminal_browser.quick.label"),
            &editor.label,
            &tr("terminal_browser.quick.label_hint"),
            inner,
            |s, text| s.quick_editor_set(QuickEditorField::Label, text),
            |s| s.quick_editor_submit(),
        ))
        .child(field(
            state,
            "quick.edit.command",
            &tr(if editor.agent_prompt {
                "chat_agents.ux.preset.instructions"
            } else {
                "terminal_browser.quick.command"
            }),
            &editor.command,
            &tr("terminal_browser.quick.command_hint"),
            inner,
            |s, text| s.quick_editor_set(QuickEditorField::Command, text),
            |s| s.quick_editor_submit(),
        ));
    let switches_h = 3.0 * 24.0 + 2.0 * 8.0;
    let switches = col()
        .gap(8.0)
        .size(Size::Fixed(inner), Size::Fixed(switches_h))
        .child(switch_line(
            state,
            "quick.edit.enter",
            &tr("terminal_browser.quick.enter"),
            editor.enter,
            |s, _| s.quick_editor_toggle_enter(),
            inner,
        ))
        .child(switch_line(
            state,
            "quick.edit.agent",
            &tr("chat_agents.ux.preset.switch"),
            editor.agent_prompt,
            |s, _| s.quick_editor_toggle_agent(),
            inner,
        ))
        .child(switch_line(
            state,
            "quick.edit.scope",
            &tr("terminal_browser.quick.project"),
            editor.project_scope,
            |s, _| s.quick_editor_toggle_scope(),
            inner,
        ));
    let mut blocks = vec![title_el, fields, switches];
    let mut heights = vec![title_h, fields_h, switches_h];
    if editor.agent_prompt {
        let (el, h) = preset_choices(state, editor, inner);
        blocks.push(el);
        heights.push(h);
    }
    if let Some(error) = &editor.error {
        let (el, h) = error_block(&editor_error(error), inner);
        blocks.push(el);
        heights.push(h);
    }
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "quick.edit.cancel",
                &tr("terminal_browser.ports.cancel"),
                false,
                true,
                |s: &mut State| s.quick_editor_close(),
            ),
            button(
                state,
                "quick.edit.save",
                &tr("terminal_browser.ports.save"),
                true,
                !editor.command.trim().is_empty(),
                |s: &mut State| s.quick_editor_submit(),
            ),
        ],
        inner,
    );
    blocks.push(buttons);
    heights.push(buttons_h);
    // The preset form is taller than a small window: the title and buttons stay, the rest scrolls.
    let fitted = fit_panel(
        state,
        "quick.edit",
        stacked("quick.edit", blocks),
        panel_w,
        panel_height(&heights),
        height,
        (1, 1),
    );
    frame(
        "quick.edit.scrim",
        &title,
        fitted.panel,
        (panel_w, fitted.panel_h),
        (width, height),
        |s: &mut State| s.quick_editor_close(),
    )
}

fn permission_label(mode: Option<AgentPermission>) -> String {
    tr(match mode {
        None => "chat_agents.ux.preset.permission_saved",
        Some(AgentPermission::Ask) => "chat_agents.ux.preset.permission_ask",
        Some(AgentPermission::Auto) => "chat_agents.ux.preset.permission_auto",
        Some(AgentPermission::Full) => "chat_agents.ux.preset.permission_full",
    })
}

/// A menu row's second line: an agent preset says what it starts before its instructions.
fn preset_summary(state: &State, command: &QuickCommand) -> String {
    let first = command.command.lines().next().unwrap_or_default();
    if !command.is_agent_prompt() {
        return first.to_owned();
    }
    let mut parts = vec![state.quick_preset_agent(&command.agent).to_owned()];
    if !command.model.is_empty() {
        parts.push(command.model.clone());
    }
    if command.permission.is_some() {
        parts.push(permission_label(command.permission));
    }
    [parts.join(" · "), first.to_owned()].join(" — ")
}

/// Agent, model and permission mode of a preset; each button steps to the next choice.
fn preset_choices(state: &State, editor: &QuickEditor, inner: f32) -> (El, f32) {
    let agent = state.quick_preset_agent(&editor.agent).to_owned();
    let model = if editor.model.is_empty() {
        tr("chat_agents.ux.preset.permission_saved")
    } else {
        editor.model.clone()
    };
    let permission = permission_label(editor.permission);
    let line = |children: Vec<El>| {
        row()
            .size(Size::Fixed(inner), Size::Fixed(BUTTON_H))
            .gap(8.0)
            .align(Align::Center)
            .children(children)
    };
    let block = col()
        .size(Size::Fixed(inner), Size::Fixed(2.0 * BUTTON_H + 8.0))
        .gap(8.0)
        .child(line(vec![
            button(
                state,
                "quick.edit.agent_id",
                &tr_args(
                    "chat_agents.ux.preset.agent",
                    &[("agent", Arg::Str(&agent))],
                ),
                false,
                true,
                |s: &mut State| s.quick_editor_next_agent(),
            ),
            button(
                state,
                "quick.edit.model",
                &tr_args(
                    "chat_agents.ux.preset.model",
                    &[("model", Arg::Str(&model))],
                ),
                false,
                true,
                |s: &mut State| s.quick_editor_next_model(),
            ),
        ]))
        .child(line(vec![button(
            state,
            "quick.edit.permission",
            &tr_args(
                "chat_agents.ux.preset.permission",
                &[("mode", Arg::Str(&permission))],
            ),
            false,
            true,
            |s: &mut State| s.quick_editor_next_permission(),
        )]));
    (block, 2.0 * BUTTON_H + 8.0)
}

fn delete_dialog(state: &State, index: usize, width: f32, height: f32) -> El {
    let panel_w = 340.0_f32.min(width - 16.0);
    let inner = panel_w - 2.0 * PAD - 2.0;
    let title = tr("terminal_browser.quick.delete_title");
    let name = state
        .quick_commands()
        .get(index)
        .map(|c| c.label.clone())
        .unwrap_or_default();
    let (title_el, title_h) = title_block(
        &title,
        &format!("{name}\n{}", tr("terminal_browser.quick.delete_desc")), // i18n-ignore
        inner,
    );
    let (buttons, buttons_h) = footer(
        vec![
            button(
                state,
                "quick.delete.cancel",
                &tr("terminal_browser.ports.cancel"),
                false,
                true,
                |s: &mut State| s.quick_delete_cancel(),
            ),
            danger_button(
                state,
                "quick.delete.confirm",
                &tr("terminal_browser.quick.delete_go"),
                |s: &mut State| s.quick_delete_confirm(),
            ),
        ],
        inner,
    );
    frame(
        "quick.delete.scrim",
        &title,
        stacked("quick.delete", vec![title_el, buttons]),
        (panel_w, panel_height(&[title_h, buttons_h])),
        (width, height),
        |s: &mut State| s.quick_delete_cancel(),
    )
}
