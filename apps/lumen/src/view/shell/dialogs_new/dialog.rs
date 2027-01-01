//! The new workspace dialog itself.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_SM, SPACE_XS};
use crate::theme_tokens::{SPACE_MD, SPACE_LG};
use crate::view::theme::{LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_INNER};
use crate::view::theme::FS_EMPHASIS;

/// Key, top, left inset and width of each text field, for the input method.
type Fields = Vec<(&'static str, f32, f32, f32)>;

pub(in super::super) fn new_workspace_dialog(
    state: &State,
    view: &NewWorkspaceView,
    width: f32,
    height: f32,
) -> El {
    let panel_w = NEW_W.min(width - 32.0);
    // 24px padding plus the 1px border.
    let inner = panel_w - 2.0 * (NEW_PAD + 1.0);
    if view.creating {
        return new_workspace_creating(state, view, panel_w, inner, width, height);
    }
    let mut stack = Stack::new();
    let mut fields: Fields = Vec::new();

    stack.push(title_row(inner), TITLE_ROW_H);

    project_rows(state, view, inner, &mut stack);
    source_rows(state, view, inner, &mut stack, &mut fields);
    agent_rows(state, view, inner, &mut stack, &mut fields);
    // Advanced.
    stack.gap(SPACE_SM);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(52.0))
            .align(Align::Center)
            .child(disclosure(
                state,
                "newws.advanced",
                &tr("newws.advanced"),
                view.advanced_open,
                FIELD_H,
                true,
                |s: &mut State| s.new_workspace_toggle_advanced(),
            )),
        52.0,
    );
    if view.advanced_open {
        stack.push(rule(), 1.0);
        branch_rows(state, view, inner, &mut stack, &mut fields);
        base_rows(state, view, inner, &mut stack, &mut fields);
        setup_row(state, view, inner, &mut stack);
        if view.more_open {
            queue_rows(state, view, inner, &mut stack, &mut fields);
            stack.push(sparse_row(view, inner), ROW_H);
            stack.push(rule(), 1.0);
        }
        stack.push(more_toggle(state, view), 40.0);
    }
    if !view.also.is_empty() {
        also_section(state, view, inner, &mut stack);
    }
    stack.gap(if view.advanced_open { 15.0 } else { 16.0 });
    if let Some(message) = view.error.as_deref() {
        let (block, h) = nav_error(message, inner);
        stack.push(block, h);
        stack.gap(SPACE_LG);
    }
    footer_row(state, view, &mut stack);
    let panel_h = stack.y + NEW_PAD - 0.5;
    let mut panel = dialog_surface("newws.panel")
        .padding(Edges::all(NEW_PAD + 1.0))
        .gap(0.0);
    for (block, _) in stack.blocks {
        panel = panel.child(block);
    }
    // `absolute` offsets measure from the content box, 25px inside the panel's corner.
    panel = panel.child(close_button(state).absolute(panel_w - 64.0, -15.5));
    let Fitted {
        panel,
        panel_h,
        offset,
    } = fit_panel(state, "newws", panel, panel_w, panel_h, height, (1, 1));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    for (key, y, dx, w) in fields {
        state.report_field_box(
            key,
            FieldBox {
                x: left + NEW_PAD + 1.0 + dx,
                y: top + y - offset + (FIELD_H - 18.0) / 2.0,
                w,
                h: 18.0,
                font: if matches!(key, "newws.link" | "newws.name" | "newws.prompt") {
                    INPUT_FS
                } else {
                    FS_BODY
                },
            },
        );
    }
    dialog_frame(
        "newws.scrim",
        &tr("newws.title"),
        panel,
        panel_w,
        panel_h,
        width,
        height,
    )
}

/// Project and where it runs.
fn project_rows(state: &State, view: &NewWorkspaceView, inner: f32, stack: &mut Stack) {
    // Project and where it runs.
    let col_w = ((inner - 12.0) / 2.0).floor();
    // The label lines are 24px tall (the icon button's pointer target) around the 20px lines.
    stack.at(73.0);
    stack.push(
        row()
            .size(Size::Fixed(inner), Size::Fixed(CONTROL_COMPACT))
            .gap(SPACE_LG)
            .child(
                row()
                    .size(Size::Fixed(col_w), Size::Fixed(CONTROL_COMPACT))
                    .child(label_row_with(
                        &tr("newws.repository"),
                        false,
                        24.0,
                        Some(icon_button(
                            state,
                            "newws.add_repo",
                            &tr("newws.add_repo"),
                            FOLDER_PLUS,
                            |s: &mut State| s.open_add_repo(),
                        )),
                    )),
            )
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
                    .child(label_row_with(&tr("newws.run_on"), false, 24.0, None)),
            ),
        24.0,
    );
    stack.at(99.5);
    stack.push(
        row()
            .size(Size::Fixed(inner), Size::Fixed(FIELD_H))
            .gap(SPACE_LG)
            .child(repo_select(state, view, col_w))
            .child(run_target_select(state)),
        FIELD_H,
    );
}

/// Create from: the base chip, the source tabs and their field, then what a link lookup said.
fn source_rows(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    // Create from: label row with the base-branch chip, source tabs over the field.
    stack.at(151.5);
    stack.push(
        label_row_h(&tr("newws.create_from"), 24.0, Some(base_chip(state, view))),
        24.0,
    );
    stack.at(182.5);
    stack.push(source_tabs(state, view.tab), TABS_H);
    stack.at(215.5);
    if view.from_link {
        link_field(state, view, inner, stack, fields);
    } else if view.tab == SourceTab::Branch {
        stack.push(branch_picker(view, inner), FIELD_H);
    } else {
        name_field(state, view, inner, stack, fields);
    }
    let mut link_note = view.link_status.clone().or_else(|| view.link_error.clone());
    if view.linking {
        link_note = Some(tr("newws.looking_up"));
    }
    if view.from_link
        && let Some(note) = link_note
    {
        let failed = view.link_error.is_some() && !view.linking;
        let text = fit_text(&note, FS_CAPTION, inner, false);
        stack.gap(SPACE_XS);
        stack.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                .child(fixed_label(
                    &text,
                    FS_CAPTION,
                    if failed { red() } else { green() },
                    LINE_H_SMALL,
                )),
            16.0,
        );
    }
}

/// A pasted issue or pull request link, with its Fetch action.
fn link_field(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    let focused = view.focus == CreateField::Link;
    let fetch_label = if view.linking {
        "…".to_owned()
    } else {
        tr("newws.fetch")
    };
    let fetch_w = text_width_px(&fetch_label, FS_CAPTION, false) + 20.0;
    let text_w = (inner - 2.0 - 24.0 - 14.0 - 16.0 - fetch_w).max(60.0);
    let body = control(
        "newws.link",
        &tr("newws.link_label"),
        focused,
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Link);
        },
    )
    .child(El::icon(LINK, ICON_MD, muted()))
    .child(field_text_sized(
        state,
        "newws.link",
        &tr("newws.link_placeholder"),
        focused,
        text_w,
        INPUT_FS,
    ))
    .child(field_action(
        state,
        "newws.link.fetch",
        &fetch_label,
        !view.linking && !view.link.is_empty(),
        view.link_status.is_some(),
        |s: &mut State| s.new_workspace_lookup_link(),
    ));
    let source_y = stack.push(body, FIELD_H);
    fields.push(("newws.link", source_y, 1.0 + 12.0 + 14.0 + 8.0, text_w));
}

/// The base branch to start from; pressing cycles through them.
fn branch_picker(view: &NewWorkspaceView, inner: f32) -> El {
    let text = if view.base.is_empty() {
        tr("newws.base_default")
    } else {
        view.base.text()
    };
    let hint = (view.branch_count > 1).then(|| {
        tr_args(
            "newws.base_count",
            &[("count", Arg::Usize(view.branch_count))],
        )
    });
    let mut body = control(
        "newws.branch_pick",
        &tr("newws.tab_branch"),
        false,
        |s: &mut State| s.new_workspace_cycle_base(1),
    )
    .child(El::icon(icons::svg(AppIcon::GitBranch), ICON_MD, muted()))
    .child(fixed_label(
        &fit_text(&text, FS_BODY, inner - 100.0, false),
        FS_BODY,
        fg_text(),
        LINE_H_BODY,
    ))
    .child(spacer());
    if let Some(hint) = hint {
        body = body.child(fixed_label(&hint, FS_CAPTION, dim(), LINE_H_SMALL));
    }
    body
}

/// The workspace name, or what to search for on the smart tab.
fn name_field(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    let focused = view.focus == CreateField::Name;
    let text_w = (inner - 2.0 - 24.0 - 14.0 - 8.0 - 22.0).max(60.0);
    let placeholder = if view.tab == SourceTab::Smart {
        tr("newws.smart_placeholder")
    } else {
        tr("newws.name_placeholder")
    };
    let body = control("newws.name", &tr("newws.name"), focused, |s: &mut State| {
        s.new_workspace_focus(CreateField::Name);
    })
    .child(El::icon(SEARCH, ICON_MD, muted()))
    .child(field_text(
        state,
        "newws.name",
        &placeholder,
        focused,
        text_w,
    ))
    .child(spacer())
    .child(El::icon(SMILE, ICON_MD, muted()));
    let source_y = stack.push(body, FIELD_H);
    fields.push(("newws.name", source_y, 1.0 + 12.0 + 14.0 + 8.0, text_w));
}

/// Opens the options under "more".
fn more_toggle(state: &State, view: &NewWorkspaceView) -> El {
    disclosure(
        state,
        "newws.more",
        &tr("newws.more"),
        view.more_open,
        40.0,
        false,
        |s: &mut State| s.new_workspace_toggle_more(),
    )
}

/// A blank terminal, or an agent with its first prompt.
fn agent_rows(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    // Agent: a blank terminal, or an agent with its first prompt.
    let agent_top = stack.y.max(273.5);
    stack.at(agent_top - 2.0);
    stack.push(
        label_row_with(
            &tr("newws.agent"),
            true,
            24.0,
            Some(icon_button(
                state,
                "newws.agent_settings",
                &tr("newws.agent_settings"),
                SLIDERS,
                |s: &mut State| s.new_workspace_open_agent_settings(),
            )),
        ),
        24.0,
    );
    stack.at(agent_top + 22.0);
    let chosen = match (&view.agent_cli, view.agent_on) {
        (_, false) => WorkspaceAgent::Blank,
        (Some(id), true) => WorkspaceAgent::Cli(id.clone()),
        (None, true) => WorkspaceAgent::Chat,
    };
    let agent_label = view
        .agent_choices
        .iter()
        .find(|(choice, _)| *choice == chosen)
        .map_or_else(|| tr("newws.agent_chat"), |(_, label)| label.clone());
    stack.push(
        control("newws.agent", &tr("newws.agent"), false, |s: &mut State| {
            s.new_workspace_toggle_agent_menu();
        })
        .hover_wash(state)
        .child(fixed_label(
            &fit_text(&agent_label, FS_EMPHASIS, inner - 60.0, false),
            FS_EMPHASIS,
            fg_text(),
            LINE_H_BODY,
        ))
        .child(spacer())
        .child(El::icon(icons::svg(AppIcon::ChevronDown), ICON_MD, muted())),
        FIELD_H,
    );
    if view.agent_menu {
        for (index, (choice, label)) in view.agent_choices.iter().enumerate() {
            stack.gap(SPACE_2XS);
            let picked = choice.clone();
            stack.push(
                control(
                    &format!("newws.agent.{index}"),
                    label,
                    *choice == chosen,
                    move |s: &mut State| s.new_workspace_pick_agent(picked.clone()),
                )
                .hover_wash(state)
                .child(fixed_label(
                    &fit_text(label, FS_BODY, inner - 24.0, false),
                    FS_BODY,
                    fg_text(),
                    LINE_H_BODY,
                )),
                FIELD_H,
            );
        }
    }
    if view.agent_on {
        stack.gap(SPACE_MD);
        let prompt_focus = view.focus == CreateField::Prompt;
        let prompt_w = (inner - 2.0 - 24.0).max(60.0);
        let prompt_y = stack.push(
            control(
                "newws.prompt",
                &tr("newws.prompt_short"),
                prompt_focus,
                |s: &mut State| {
                    s.new_workspace_focus(CreateField::Prompt);
                },
            )
            .child(field_text_sized(
                state,
                "newws.prompt",
                &tr("newws.prompt_placeholder"),
                prompt_focus,
                prompt_w,
                INPUT_FS,
            )),
            FIELD_H,
        );
        fields.push(("newws.prompt", prompt_y, 1.0 + 12.0, prompt_w));
    }
}

/// The branch the worktree gets (editable), then where the folder goes.
fn branch_rows(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    let branch_focus = view.focus == CreateField::Branch;
    let branch_w = (inner - KEY_W - 8.0).max(40.0);
    let value = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(field_text(
            state,
            "newws.branch",
            &tr("newws.branch_auto"),
            branch_focus,
            branch_w,
        ));
    let branch_row = row()
        .key("newws.branch.row")
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new("newws.branch", tr("newws.branch")).build(
                row()
                    .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                    .align(Align::Center)
                    .child(fixed_label(
                        &tr("newws.branch"),
                        FS_BODY,
                        if branch_focus { fg_text() } else { muted() },
                        LINE_H_BODY,
                    )),
                |s: &mut State| s.new_workspace_focus(CreateField::Branch),
            ),
        )
        .child(value);
    let branch_y = stack.push(branch_row, ROW_H);
    fields.push(("newws.branch", branch_y, KEY_W, branch_w));
    if !view.destination.is_empty() && !view.name.is_empty() {
        let destination = fit_text(&view.destination, FS_CAPTION, inner - KEY_W, false);
        stack.push(
            property_row("", fixed_label(&destination, FS_CAPTION, dim(), LINE_H_SMALL)),
            20.0,
        );
    }
    stack.push(rule(), 1.0);
}

/// Base branch with a fetch toggle, and how far behind it is.
fn base_rows(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    let base_focus = view.focus == CreateField::Base;
    let hint = (view.branch_count > 1).then(|| {
        tr_args(
            "newws.base_count",
            &[("count", Arg::Usize(view.branch_count))],
        )
    });
    let fetch = tr("newws.fetch");
    let fetch_w = text_width_px(&fetch, FS_CAPTION, false) + 20.0;
    let hint_w = hint
        .as_ref()
        .map_or(0.0, |text| text_width_px(text, FS_CAPTION, false) + 9.0);
    let base_w = (inner - KEY_W - 8.0 - fetch_w - hint_w - 8.0).max(40.0);
    let mut value = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(field_text(state, "newws.base", "main", base_focus, base_w));
    value = value.child(spacer());
    if let Some(hint) = hint {
        value = value.child(fixed_label(&hint, FS_CAPTION, dim(), LINE_H_SMALL));
    }
    value = value.child(field_action(
        state,
        "newws.fetch",
        &fetch,
        true,
        view.fetch_base,
        |s: &mut State| s.new_workspace_toggle_fetch(),
    ));
    let base_row = row()
        .key("newws.base.row")
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new("newws.base", tr("newws.base")).build(
                row()
                    .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                    .align(Align::Center)
                    .child(fixed_label(
                        &tr("newws.base"),
                        FS_BODY,
                        if base_focus { fg_text() } else { muted() },
                        LINE_H_BODY,
                    )),
                |s: &mut State| s.new_workspace_focus(CreateField::Base),
            ),
        )
        .child(value);
    let base_y = stack.push(base_row, ROW_H);
    fields.push(("newws.base", base_y, KEY_W, base_w));
    if let Some(count) = view.base_behind {
        let text = tr_args("review_loop.create.behind", &[("count", Arg::Usize(count))]);
        let text = fit_text(&text, FS_CAPTION, inner - KEY_W, false);
        stack.push(
            row()
                .key("newws.base.behind")
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                .padding(edges(KEY_W, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .child(fixed_label(&text, FS_CAPTION, yellow(), LINE_H_SMALL)),
            LINE_H_BODY,
        );
    }
    stack.push(rule(), 1.0);
}

/// Run setup.
fn setup_row(state: &State, view: &NewWorkspaceView, inner: f32, stack: &mut Stack) {
    let (detail, enabled) = setup_detail(view);
    let detail_w = (inner - KEY_W - 36.0 - 12.0 - 4.0).max(40.0);
    let detail = fit_text(&detail, FS_SMALL, detail_w, false);
    stack.push(
        property_row(
            &tr("newws.run_setup"),
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .align(Align::Center)
                .gap(SPACE_LG)
                .child(fixed_label(&detail, FS_SMALL, dim(), LINE_H_SMALL))
                .child(spacer())
                .child(switch_control(
                    state,
                    "newws.setup",
                    &tr("newws.run_setup"),
                    view.run_setup && enabled,
                    |s: &mut State, _on| s.new_workspace_toggle_setup(),
                )),
        ),
        ROW_H,
    );
    stack.push(rule(), 1.0);
}

/// Prompt queue.
fn queue_rows(
    state: &State,
    view: &NewWorkspaceView,
    inner: f32,
    stack: &mut Stack,
    fields: &mut Fields,
) {
    let queue_focus = view.focus == CreateField::Queue;
    let count = (!view.queued.is_empty()).then(|| {
        tr_args(
            "newws.queued_count",
            &[("n", Arg::Usize(view.queued.len()))],
        )
    });
    let count_w = count
        .as_ref()
        .map_or(0.0, |text| text_width_px(text, FS_CAPTION, false) + 9.0);
    let queue_w = (inner - KEY_W - count_w - 8.0).max(40.0);
    let mut queue_value = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(field_text(
            state,
            "newws.queue",
            &tr("newws.queue_placeholder"),
            queue_focus,
            queue_w,
        ))
        .child(spacer());
    if let Some(count) = count {
        queue_value = queue_value.child(fixed_label(&count, FS_CAPTION, muted(), LINE_H_SMALL));
    }
    let queue_row = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new("newws.queue", tr("newws.queue_label"))
                .build(
                    row()
                        .size(Size::Fixed(KEY_W), Size::Fixed(ROW_H))
                        .align(Align::Center)
                        .child(fixed_label(
                            &fit_text(&tr("newws.queue_label"), FS_BODY, KEY_W - 8.0, false),
                            FS_BODY,
                            if queue_focus { fg_text() } else { muted() },
                            LINE_H_BODY,
                        )),
                    |s: &mut State| s.new_workspace_focus(CreateField::Queue),
                ),
        )
        .child(queue_value);
    let queue_y = stack.push(queue_row, ROW_H);
    fields.push(("newws.queue", queue_y, KEY_W, queue_w));
    if !view.queued.is_empty() {
        let listed: Vec<String> = view
            .queued
            .iter()
            .enumerate()
            .map(|(i, prompt)| format!("{}. {}", i + 1, prompt.replace('\n', " ")))
            .collect();
        let text = fit_text(&listed.join("  "), FS_CAPTION, inner - KEY_W, false);
        stack.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
                .padding(edges(KEY_W, 0.0, 0.0, 0.0))
                .child(fixed_label(&text, FS_CAPTION, muted(), LINE_H_SMALL)),
            20.0,
        );
    }
    stack.push(rule(), 1.0);
}

/// Sparse checkout preset.
fn sparse_row(view: &NewWorkspaceView, inner: f32) -> El {
    let preset = fit_text(&view.preset_label, FS_BODY, inner - KEY_W - 8.0, false);

    crate::view::widgets::press::Pressable::new("newws.sparse", tr("newws.sparse_preset")).build(
        row()
            .size(Size::Grow(1.0), Size::Fixed(ROW_H))
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(KEY_W), Size::Fixed(LINE_H_SMALL))
                    .align(Align::Center)
                    .child(fixed_label(
                        &fit_text(&tr("newws.sparse_preset"), FS_BODY, KEY_W - 8.0, false),
                        FS_BODY,
                        muted(),
                        LINE_H_BODY,
                    )),
            )
            .child(fixed_label(&preset, FS_BODY, dim(), LINE_H_BODY)),
        |s: &mut State| {
            s.new_workspace_focus(CreateField::Sparse);
            s.new_workspace_cycle_sparse(1);
        },
    )
}

/// The `Create more` switch and the primary Create.
fn footer_row(state: &State, view: &NewWorkspaceView, stack: &mut Stack) {
    // Footer: the `Create more` switch and the primary Create.
    let can_create = view.problem.is_none();
    let footer_top = if view.advanced_open || !view.also.is_empty() {
        stack.y + 16.0
    } else {
        405.5
    };
    stack.at(footer_top);
    stack.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(BUTTON_H))
            .gap(SPACE_LG)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(110.0), Size::Fixed(CONTROL_COMPACT))
                    .gap(SPACE_MD)
                    .align(Align::Center)
                    .child(switch_control(
                        state,
                        "newws.create_more",
                        &tr("newws.create_more"),
                        view.create_more,
                        |s: &mut State, _on| s.new_workspace_toggle_create_more(),
                    ))
                    .child(fixed_label(
                        &tr("newws.create_more"),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
                    )),
            )
            .child(spacer())
            .child(create_button(
                state,
                can_create,
                view.also.iter().filter(|project| project.selected).count(),
            )),
        BUTTON_H,
    );
}
