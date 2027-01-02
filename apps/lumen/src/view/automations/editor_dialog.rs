//! The create and edit dialog and the delete confirmation.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_BODY, FS_SMALL, FS_TITLE, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, SPACE_2XL, SPACE_MD, SPACE_XL, SPACE_XS, dim, edges, muted,
    reading_height, reading_line, red,
};
use crate::view::widgets::{line_label, line_label_semibold};

/// Overlay layer for the editor dialog and the delete confirmation.
pub(in crate::view) fn automations_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.automation_delete_target().is_some() {
        return Some(delete_dialog(state, width, height));
    }
    if state.automation_editor_open() {
        return Some(editor_dialog(state, width, height));
    }
    None
}

/// A labelled field: the label line, a small gap and the field.
const FIELD_BLOCK_H: f32 = LINE_H_SMALL + SPACE_XS + CONTROL_LARGE;
/// The agent picker: the same label over a regular control.
const AGENT_BLOCK_H: f32 = LINE_H_SMALL + SPACE_XS + CONTROL;
/// The prompt's text box.
const PROMPT_FIELD_H: f32 = 112.0;

pub(super) fn editor_dialog(state: &State, width: f32, height: f32) -> El {
    let Some(draft) = state.automation_editor() else {
        return row().size(Size::Fixed(width), Size::Fixed(height));
    };
    let is_edit = draft.id.is_some();
    let dialog_w = crate::view::widgets::frame::DialogWidth::Workbench.fit(width);
    let dialog_h = (760.0_f32).min(height - 40.0).max(320.0);
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let pad = 20.0;
    let header_h = crate::view::widgets::frame::HEADER_H;
    let footer_h = 52.0;
    let body_h = dialog_h - header_h - footer_h - 2.0;
    // Two columns need room for both; otherwise the schedule follows the other fields and the
    // whole body scrolls between header and footer.
    let single = dialog_w < 720.0 || body_h < 560.0;
    let sidebar_w = if single { 0.0 } else { 320.0 };
    let main_w = dialog_w - sidebar_w - if single { 2.0 } else { 3.0 };

    let title = if is_edit {
        tr("automations.editor.title_edit")
    } else {
        tr("automations.editor.title_new")
    };
    let header = row()
        .size(Size::Fixed(dialog_w), Size::Fixed(header_h))
        .padding(crate::view::widgets::frame::header_pad())
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(line_label_semibold(&title, FS_TITLE, fg_text()).key("frame.title"))
        .child(spacer())
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "automations.editor.close",
            &tr("automations.editor.close"),
            |s: &mut State| s.automation_editor_close(),
        ));

    let mut main_blocks: Vec<(El, f32)> = Vec::new();
    let main_inner = main_w - pad * 2.0;

    // Name
    main_blocks.push((
        field_block(
            state,
            "automations.editor.name",
            "automation.field.name",
            &tr("automations.editor.name"),
            &tr("automations.editor.name_placeholder"),
            main_inner,
            &draft.name,
            draft.field == AutomationField::Name,
            34.0,
        ),
        FIELD_BLOCK_H,
    ));

    main_blocks.push(prompt_block(
        state,
        draft.field == AutomationField::Prompt,
        main_inner,
    ));
    // Workspace
    main_blocks.push((
        field_block(
            state,
            "automations.editor.workspace",
            "automation.field.workspace",
            &tr("automations.editor.workspace"),
            &tr("automations.editor.workspace_placeholder"),
            main_inner,
            &draft.workspace,
            draft.field == AutomationField::Workspace,
            34.0,
        ),
        FIELD_BLOCK_H,
    ));

    // Agent
    main_blocks.push((agent_block(state, main_inner), AGENT_BLOCK_H));

    // Precheck
    main_blocks.push((
        field_block(
            state,
            "automations.editor.precheck",
            "automation.field.precheck",
            &tr("automations.editor.precheck"),
            &tr("automations.editor.precheck_placeholder"),
            main_inner,
            &draft.precheck,
            draft.field == AutomationField::Precheck,
            34.0,
        ),
        FIELD_BLOCK_H,
    ));
    main_blocks.push(wrapped_text(
        &tr("automations.editor.precheck_hint"),
        FS_SMALL,
        muted(),
        main_inner,
        17.0,
    ));
    if let Some(error) = draft.error.as_deref() {
        main_blocks.push((
            line_label(
                &fit_text(error, FS_SMALL, main_inner, false),
                FS_SMALL,
                red(),
            ),
            17.0,
        ));
    }
    let mut blocks: Vec<El> = main_blocks.into_iter().map(|(el, _)| el).collect();
    if single {
        blocks.append(&mut editor_sidebar(state, main_w, body_h).children);
    }
    let main_col = col()
        .key("automations.editor.main")
        .size(Size::Fixed(main_w), Size::Fixed(body_h))
        .padding(edges(SPACE_2XL, SPACE_XL, SPACE_2XL, SPACE_XL))
        .gap(SPACE_MD)
        .children(blocks);
    let (main_col, _, offset) = if single {
        scroll_body(state, "automations.editor", main_col, main_w, body_h)
    } else {
        (main_col, body_h, 0.0)
    };
    let mut body = row()
        .key("automations.editor.body")
        .size(Size::Fixed(dialog_w), Size::Fixed(body_h))
        .align(Align::Start)
        .child(main_col);
    if !single {
        body = body
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(body_h))
                    .fill(divider()),
            )
            .child(editor_sidebar(state, sidebar_w, body_h));
    }

    let footer = editor_footer(state, dialog_w, footer_h);
    let panel = dialog_surface("automations.editor")
        .role("dialog")
        .label(title)
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .child(header)
        .child(hairline(divider(), 1.0))
        .child(body)
        .child(hairline(divider(), 1.0))
        .child(footer);
    report_editor_fields(state, left, top - offset, header_h, pad, main_w);
    modal_overlay(
        width,
        height,
        scrim(
            "automations.editor.scrim",
            &tr("automations.editor.cancel"),
            width,
            height,
            crate::view::theme::SCRIM_ALPHA,
            |s: &mut State| s.automation_editor_close(),
        ),
        panel,
    )
}

/// The prompt field with its label, and the height the block takes.
fn prompt_block(state: &State, focused: bool, main_inner: f32) -> (El, f32) {
    // Prompt: taller editor area.
    let prompt_field_h = PROMPT_FIELD_H;
    let prompt_body = state
        .automation_editor_field(AutomationField::Prompt)
        .map_or_else(
            || row().size(Size::Fixed(main_inner - 20.0), Size::Fixed(LINE_H_SMALL)),
            |field| {
                let mut display = field.clone();
                if !focused {
                    let fitted =
                        fit_text(field.text(), FS_BODY, (main_inner - 26.0).max(20.0), false);
                    if fitted != field.text() {
                        display.set_text(&fitted);
                    }
                }
                single_line_body(
                    state,
                    "automation.field.prompt",
                    &display,
                    focused,
                    &tr("automations.editor.prompt_placeholder"),
                    main_inner - 2.0 * SPACE_MD,
                    FieldLook {
                        font: FS_BODY,
                        color: if display.is_empty() { dim() } else { fg_text() },
                        placeholder_color: dim(),
                        height: LINE_H_BODY,
                    },
                    None,
                )
            },
        );
    let prompt_card = col()
        .key("automations.editor.prompt_card")
        .size(Size::Fixed(main_inner), Size::Fixed(prompt_field_h))
        .fill(t().surface)
        .border(if focused { t().ring } else { t().border_strong }, 1.0)
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_MD, SPACE_MD, SPACE_MD))
        .child(prompt_body)
        // The press target lies over the card's first line and takes no room above the text.
        .child(
            crate::view::widgets::press::Pressable::new(
                "automation.field.prompt",
                tr("automations.editor.prompt"),
            )
            .build(
                row()
                    .role("text")
                    .size(
                        Size::Fixed(main_inner - 2.0 * SPACE_MD),
                        Size::Fixed(CONTROL_COMPACT),
                    )
                    .absolute(SPACE_MD, SPACE_XS),
                |_s: &mut State| {},
            ),
        );
    let prompt_label = tr("automations.editor.prompt");
    let prompt_block = col()
        .size(
            Size::Fixed(main_inner),
            Size::Fixed(LINE_H_SMALL + SPACE_XS + prompt_field_h),
        )
        .gap(SPACE_XS)
        .child(line_label_semibold(&prompt_label, FS_SMALL, fg_text()))
        .child(prompt_card);
    (prompt_block, LINE_H_SMALL + SPACE_XS + prompt_field_h)
}

/// The note beside Cancel and Save.
fn editor_footer(state: &State, dialog_w: f32, footer_h: f32) -> El {
    let cancel = tr("automations.editor.cancel");
    let save = tr("automations.editor.save");
    let cancel_w = button_width(&cancel, 76.0, dialog_w / 3.0);
    let save_w = button_width(&save, 108.0, dialog_w / 2.0);
    // Padding, the spacer's two gaps and the gap between the buttons.
    let note_w =
        (dialog_w - 2.0 * crate::view::theme::SPACE_3XL - cancel_w - save_w - 32.0).max(80.0);
    let (note, _) = wrapped_text(
        &tr("automations.editor.footer_note"),
        FS_SMALL,
        muted(),
        note_w,
        17.0,
    );

    row()
        .key("frame.footer")
        .size(Size::Fixed(dialog_w), Size::Fixed(footer_h))
        .padding(edges(
            crate::view::theme::SPACE_3XL,
            0.0,
            crate::view::theme::SPACE_3XL,
            0.0,
        ))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(note)
        .child(spacer())
        .child(
            outline_button(state, &cancel, "automations.editor.cancel", cancel_w)
                .on_press(|s: &mut State| s.automation_editor_close()),
        )
        .child(
            primary_button(state, &save, "automations.editor.save", None, save_w)
                .on_press(|s: &mut State| s.automation_editor_save()),
        )
}

/// Agent picker: a list of Lumen chat and the installed agent CLIs.
pub(super) fn agent_block(state: &State, width: f32) -> El {
    let label = state.automation_editor_agent_label();
    let title = tr("chat_agents.automations.agent");
    let aria = tr_args(
        "chat_agents.automations.agent_aria",
        &[("agent", Arg::Str(&label))],
    );
    col()
        .size(Size::Fixed(width), Size::Fixed(AGENT_BLOCK_H))
        .gap(SPACE_XS)
        .child(line_label_semibold(&title, FS_SMALL, fg_text()))
        .child(
            row()
                .key("automations.editor.agent")
                .size(Size::Fixed(width), Size::Fixed(CONTROL))
                .align(Align::Center)
                .child(crate::view::settings::select::menu_button(
                    state,
                    "automations.editor.agent.value",
                    &aria,
                    &label,
                    width,
                )),
        )
}

#[allow(clippy::too_many_arguments, reason = "editor field geometry")]
pub(super) fn field_block(
    state: &State,
    key: &str,
    field_key: &str,
    label: &str,
    placeholder: &str,
    width: f32,
    field: &lumen_core::textfield::TextField,
    focused: bool,
    field_h: f32,
) -> El {
    let Some(value) = state.field_by_key(field_key) else {
        return row().size(Size::Fixed(width), Size::Fixed(FIELD_BLOCK_H));
    };
    let _ = field;
    let body = single_line_body(
        state,
        field_key,
        value,
        focused,
        placeholder,
        width - 2.0 * SPACE_MD,
        FieldLook {
            font: FS_BODY,
            color: if value.is_empty() { dim() } else { fg_text() },
            placeholder_color: dim(),
            height: LINE_H_BODY,
        },
        None,
    );
    let _ = field_h;
    let control = crate::view::widgets::press::Pressable::new(field_key, label.to_owned())
        .rest(t().surface)
        .build(
            row()
                .role("text")
                .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                .border(if focused { t().ring } else { t().border_strong }, 1.0)
                .radius(RADIUS_MD)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .child(body),
            |_s: &mut State| {},
        );
    col()
        .key(key)
        .size(Size::Fixed(width), Size::Fixed(FIELD_BLOCK_H))
        .gap(SPACE_XS)
        .child(line_label_semibold(label, FS_SMALL, fg_text()))
        .child(if focused {
            // The dialog opens on the field the editor types into.
            crate::view::widgets::frame::safe_start(control)
        } else {
            control
        })
}

/// Report absolute text origins for the editor's main fields so pointer clicks place the caret.
pub(super) fn report_editor_fields(
    state: &State,
    left: f32,
    top: f32,
    header_h: f32,
    pad: f32,
    main_w: f32,
) {
    let x = left + pad + SPACE_MD;
    let width = main_w - pad * 2.0 - 2.0 * SPACE_MD;
    let base = top + header_h + 1.0 + SPACE_XL;
    // The text line inside a labelled field.
    let line = LINE_H_SMALL + SPACE_XS + (CONTROL_LARGE - LINE_H_BODY) / 2.0;
    let step = FIELD_BLOCK_H + SPACE_MD;
    let boxed = |y: f32| crate::state::FieldBox {
        x,
        y,
        w: width,
        h: LINE_H_BODY,
        font: FS_BODY,
    };
    state.report_field_box("automation.field.name", boxed(base + line));
    let prompt_y = base + step + LINE_H_SMALL + SPACE_XS + SPACE_MD;
    state.report_field_box("automation.field.prompt", boxed(prompt_y));
    let workspace_top = base + step + LINE_H_SMALL + SPACE_XS + PROMPT_FIELD_H + SPACE_MD;
    let workspace_y = workspace_top + line;
    state.report_field_box("automation.field.workspace", boxed(workspace_y));
    let precheck_y = workspace_y + step + AGENT_BLOCK_H + SPACE_MD;
    state.report_field_box("automation.field.precheck", boxed(precheck_y));
}

pub(super) fn delete_dialog(state: &State, width: f32, height: f32) -> El {
    let target = state.automation_delete_target().unwrap_or_default();
    let name = state.automation_name(target);
    let dialog_w = crate::view::widgets::frame::DialogWidth::Confirm.fit(width);
    let inner = dialog_w - 2.0 * DIALOG_PAD;
    // The sentence says what is lost, so it wraps instead of ending in an ellipsis.
    let detail = wrap_to_width(
        &tr_args("automations.delete.detail", &[("name", Arg::Str(&name))]),
        FS_SMALL,
        inner,
        false,
    );
    let detail_h = reading_height(FS_SMALL, detail.len());
    let dialog_h =
        2.0 + 2.0 * DIALOG_PAD + DIALOG_TITLE_LINE + detail_h + FOOTER_H + 2.0 * DIALOG_GAP;
    let left = ((width - dialog_w) / 2.0).round().max(0.0);
    let top = ((height - dialog_h) / 2.0).round().max(0.0);
    let panel = dialog_surface("automation.delete.dialog")
        .role("dialog")
        .label(tr("automations.delete.title"))
        .size(Size::Fixed(dialog_w), Size::Fixed(dialog_h))
        .absolute(left, top)
        .padding(Edges::all(DIALOG_PAD))
        .gap(DIALOG_GAP)
        .child(
            fixed_label_semibold(
                &tr("automations.delete.title"),
                DIALOG_TITLE_PX,
                fg_text(),
                DIALOG_TITLE_LINE,
            )
            .key("frame.title"),
        )
        .child(
            col()
                .size(Size::Fixed(inner), Size::Fixed(detail_h))
                .children(detail.iter().map(|line| {
                    fixed_label(
                        line,
                        FS_SMALL,
                        muted(),
                        reading_line(FS_SMALL, detail.len()),
                    )
                })),
        )
        .child(
            row()
                .key("frame.footer")
                .size(Size::Fixed(inner), Size::Fixed(FOOTER_H))
                .gap(SPACE_MD)
                .justify(Justify::End)
                .align(Align::Center)
                .child(footer_button(
                    state,
                    "automation.delete.cancel",
                    &tr("automations.delete.cancel"),
                    ButtonVariant::Outline,
                    true,
                    |s: &mut State| s.automation_cancel_delete(),
                ))
                .child(footer_button(
                    state,
                    "automation.delete.confirm",
                    &tr("automations.delete.confirm"),
                    ButtonVariant::Danger,
                    true,
                    |s: &mut State| s.automation_confirm_delete(),
                )),
        );
    modal_overlay(
        width,
        height,
        scrim(
            "automation.delete.scrim",
            &tr("automations.delete.cancel"),
            width,
            height,
            120,
            |s: &mut State| s.automation_cancel_delete(),
        ),
        panel,
    )
}
