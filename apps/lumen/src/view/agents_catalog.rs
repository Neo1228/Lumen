//! External CLI agent catalog: the launcher overlay (installed agents, install hints, per-agent
//! launch settings, resumable Claude/Codex sessions) and the quick-failure card.

use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL,
    FS_TITLE, HAIRLINE, ICON_LG, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, ROW_DETAIL_H,
    SCRIM_ALPHA, SPACE_2XL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
    control_border, dim, divider, edges, fg_body, fg_text, green, muted, select_fill, yellow,
};
use std::fmt::Write as _;

use crate::state::{AgentCli, AgentCliStatus, AgentField, AgentSessionEntry, FieldBox};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{
    fit_mono_text, fit_text, fit_text_owned, format_tokens, short_time_ago, text_width_px,
};
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    is_hovered, modal_overlay, overlay_root, scrim, scroll_thumb, small_button, spacer, thumb_len,
};
use lumen_core::timeutil::now_secs;
use lumen_i18n::Arg;

/// Side of a CLI's brand mark in its row.
mod failure;

use failure::failure_overlay;

const ICON_MARK: f32 = ICON_LG;

const PANEL_W: f32 = 760.0;
const PANEL_MAX_H: f32 = 720.0;
const HEADER_H: f32 = 64.0;
const PAD_X: f32 = SPACE_2XL;
const BODY_PAD_Y: f32 = SPACE_MD;
const BLOCK_GAP: f32 = SPACE_MD;
const SECTION_H: f32 = CONTROL;
const AGENT_ROW_H: f32 = 56.0;
/// Padding, the model row and the four fields, 8 px apart.
const SETTINGS_H: f32 = 2.0 * SPACE_LG + CONTROL_LARGE + 4.0 * (FIELD_H + SPACE_MD);
/// The label line, a small gap and the field.
const FIELD_H: f32 = LINE_H_SMALL + SPACE_XS + CONTROL_LARGE;
/// The note line over the command and its buttons.
const INSTALL_H: f32 = 2.0 * SPACE_2XS + LINE_H_SMALL + SPACE_XS + CONTROL_LARGE;
const SESSION_ROW_H: f32 = 52.0;
const EMPTY_H: f32 = CONTROL_LARGE;

/// The catalog dialog while it is open, otherwise the agent command-failure card.
pub(in crate::view) fn agents_catalog_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if let Some(held) = crate::view::agents_registry::agent_change_overlay(state, width, height) {
        Some(held)
    } else if state.agent_catalog_open() {
        Some(catalog_dialog(state, width, height))
    } else {
        failure_overlay(state, width, height)
    }
}

fn catalog_dialog(state: &State, width: f32, height: f32) -> El {
    let panel_w = PANEL_W.min((width - 48.0).max(320.0));
    let panel_h = (height - 48.0).clamp(320.0, PANEL_MAX_H);
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(12.0);
    let content_w = panel_w - 2.0 * PAD_X;
    let body_h = panel_h - HEADER_H - 1.0;
    let mut field_ys: Vec<(String, f32)> = Vec::new();
    let (inner, content_h) = catalog_column(state, content_w, BLOCK_GAP, &mut field_ys);
    let total_h = content_h + 2.0 * BODY_PAD_Y;
    let max_scroll = (total_h - body_h).max(0.0);
    let offset = state.agent_catalog_scroll().clamp(0.0, max_scroll);
    let body_top = top + HEADER_H + 1.0 + BODY_PAD_Y - offset;
    let text_x = left + PAD_X + 1.0 + 12.0 + 1.0 + 8.0;
    for (key, y) in &field_ys {
        state.report_field_box(
            key,
            FieldBox {
                x: text_x,
                y: body_top + *y,
                w: (content_w - 44.0).max(20.0),
                h: 16.0,
                font: FS_SMALL,
            },
        );
    }
    let padded = col()
        .size(Size::Fixed(panel_w), Size::Fixed(total_h))
        .padding(edges(PAD_X, BODY_PAD_Y, PAD_X, BODY_PAD_Y))
        .child(inner);
    let mut viewport = col()
        .size(Size::Fixed(panel_w), Size::Fixed(body_h))
        .clip()
        .child(padded.absolute(0.0, -offset));
    if max_scroll > 0.0 {
        let thumb_h = thumb_len(body_h, body_h, total_h);
        let thumb_y = (body_h - thumb_h) * (offset / max_scroll);
        viewport = viewport.child(scroll_thumb(
            ScrollThumb::Sleek,
            panel_w - 12.0,
            0.0,
            body_h,
            thumb_h,
            thumb_y,
        ));
    }
    let panel = dialog_surface("agents.dialog")
        .role("dialog")
        .label(tr("agents.agents"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(left, top)
        .child(catalog_header(state, panel_w))
        .child(hairline(divider(), 1.0))
        .child(viewport);
    let scrim_el = scrim(
        "agents.scrim",
        &tr("agents.close_catalog"),
        width,
        height,
        SCRIM_ALPHA,
        |s: &mut State| s.close_agent_catalog(),
    );
    modal_overlay(width, height, scrim_el, panel)
}

fn catalog_header(state: &State, panel_w: f32) -> El {
    let detecting = state.agent_detection_running();
    let refresh_label = if detecting {
        tr("agents.detecting")
    } else {
        tr("agents.refresh")
    };
    let title = tr("agents.agents");
    let subtitle = tr("agents.launch_subtitle");
    row()
        .size(Size::Fixed(panel_w), Size::Fixed(HEADER_H))
        .padding(edges(PAD_X, SPACE_LG, SPACE_LG, SPACE_MD))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(ROW_DETAIL_H))
                .gap(SPACE_XS)
                .child(
                    El::text(title.clone(), FS_TITLE, fg_text())
                        .semibold()
                        .size(
                            Size::Fixed(text_width_px(&title, FS_TITLE, true) + 1.0),
                            Size::Fixed(24.0),
                        ),
                )
                .child(
                    El::text(
                        fit_text(&subtitle, FS_SMALL, (panel_w - 240.0).max(120.0), false),
                        FS_SMALL,
                        muted(),
                    )
                    .size(
                        Size::Fixed((panel_w - 240.0).max(120.0)),
                        Size::Fixed(LINE_H_SMALL),
                    ),
                ),
        )
        .child(
            small_button(state, &refresh_label, "agents.refresh", 88.0)
                .on_press(|s: &mut State| s.refresh_agent_clis()),
        )
        .child(crate::view::widgets::controls::dialog_close(
            state,
            "agents.close",
            &tr("agents.close_catalog"),
            |s: &mut State| s.close_agent_catalog(),
        ))
}

fn catalog_column(
    state: &State,
    content_w: f32,
    gap: f32,
    field_ys: &mut Vec<(String, f32)>,
) -> (El, f32) {
    let clis = state.agent_clis();
    let installed_count = clis.iter().filter(|cli| cli.status.installed()).count();
    let others_count = clis.len() - installed_count;
    let mut column = col().gap(gap);
    let blocks = std::cell::Cell::new(0usize);
    let content = std::cell::Cell::new(0.0_f32);
    let add = |column: El, (block, height): (El, f32)| -> El {
        blocks.set(blocks.get() + 1);
        content.set(content.get() + height);
        column.child(block)
    };
    column = add(
        column,
        (
            section_header(
                &tr("agents.installed"),
                Some(&tr_args(
                    "agents.detected_n",
                    &[("n", Arg::Usize(installed_count))],
                )),
                content_w,
            ),
            SECTION_H,
        ),
    );
    if installed_count == 0 {
        let text = if state.agent_detection_running() {
            tr("agents.detecting_installed")
        } else {
            tr("agents.no_agents")
        };
        column = add(column, empty_row(&text, content_w));
    }
    for cli in clis.iter().filter(|cli| cli.status.installed()) {
        column = add(column, (agent_row(state, cli, content_w), AGENT_ROW_H));
        if state.agent_expanded() == Some(cli.id) {
            let card_y = content.get() + gap * blocks.get() as f32;
            let card = settings_card(state, cli, content_w, card_y, field_ys);
            column = add(column, card);
        }
    }
    for block in crate::view::agents_registry::registry_blocks(state, content_w) {
        column = add(column, block);
    }
    column = add(
        column,
        (
            section_header(
                &tr("agents.available"),
                Some(&tr_args(
                    "a11y_i18n.plural.agents.others_n",
                    &[("n", Arg::Usize(others_count))],
                )),
                content_w,
            ),
            SECTION_H,
        ),
    );
    if others_count == 0 {
        column = add(column, empty_row(&tr("agents.all_installed"), content_w));
    }
    for cli in clis.iter().filter(|cli| !cli.status.installed()) {
        column = add(column, (agent_row(state, cli, content_w), AGENT_ROW_H));
        column = add(column, install_card(state, cli, content_w));
    }
    column = add(
        column,
        (
            section_header(
                &tr("agents.continue_session"),
                Some(&tr("agents.continue_hint")),
                content_w,
            ),
            SECTION_H,
        ),
    );
    if state.agent_sessions_loading() {
        column = add(column, empty_row(&tr("agents.loading_sessions"), content_w));
    } else {
        let sessions = state.agent_sessions();
        if sessions.is_empty() {
            column = add(column, empty_row(&tr("agents.no_sessions"), content_w));
        } else {
            let now = now_secs();
            for entry in sessions {
                column = add(
                    column,
                    (session_row(state, entry, content_w, now), SESSION_ROW_H),
                );
            }
        }
    }
    let total = content.get() + gap * blocks.get().saturating_sub(1) as f32;
    (
        column.size(Size::Fixed(content_w), Size::Fixed(total)),
        total,
    )
}

fn section_header(title: &str, note: Option<&str>, content_w: f32) -> El {
    let mut line = row()
        .heading(2)
        .label(title)
        .size(Size::Fixed(content_w), Size::Fixed(SECTION_H))
        .padding(edges(SPACE_XS, 0.0, SPACE_XS, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label_semibold(
            title,
            FS_SMALL,
            fg_text(),
            LINE_H_SMALL,
        ));
    if let Some(note) = note {
        line = line.child(fixed_label(
            &fit_text(note, FS_CAPTION, (content_w - 220.0).max(60.0), false),
            FS_CAPTION,
            muted(),
            LINE_H_SMALL,
        ));
    }
    line
}

fn empty_row(text: &str, content_w: f32) -> (El, f32) {
    (
        row()
            .size(Size::Fixed(content_w), Size::Fixed(EMPTY_H))
            .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
            .align(Align::Center)
            .child(
                El::text(
                    fit_text(text, FS_SMALL, (content_w - 24.0).max(80.0), false),
                    FS_SMALL,
                    muted(),
                )
                .size(
                    Size::Fixed((content_w - 24.0).max(80.0)),
                    Size::Fixed(LINE_H_SMALL),
                ),
            ),
        EMPTY_H,
    )
}

fn agent_row(state: &State, cli: &AgentCli, content_w: f32) -> El {
    let installed = cli.status.installed();
    let checking = matches!(&cli.status, AgentCliStatus::Checking);
    let detail = match (cli.status.version(), cli.status.path()) {
        (Some(version), Some(path)) => tr_args(
            "agents.version_path",
            &[("version", Arg::Str(version)), ("path", Arg::Str(path))],
        ),
        (None, Some(path)) => path.to_owned(),
        _ if checking => tr("agents.checking"),
        _ => tr("agents.not_installed"),
    };
    let dot_color = if installed {
        green()
    } else if checking {
        yellow()
    } else {
        muted()
    };
    let name_color = if installed || checking {
        fg_text()
    } else {
        muted()
    };
    let update_to = state.agent_update_available(cli.id).map(str::to_owned);
    let can_update = update_to.is_some() && state.agent_updatable(cli.id);
    let detail_w =
        (content_w - 260.0 - ICON_MARK - 10.0 - if can_update { 74.0 } else { 0.0 }).max(80.0);
    let detail = match &update_to {
        Some(latest) => tr_args(
            "agents.update_to",
            &[("detail", Arg::Str(&detail)), ("latest", Arg::Str(latest))],
        ),
        None => detail,
    };
    let key = format!("agents.row.{}", cli.id);
    let hovered = is_hovered(state, &key);
    let mut line = row()
        .key(key)
        .size(Size::Fixed(content_w), Size::Fixed(AGENT_ROW_H))
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_MD)
        .align(Align::Center)
        .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER / 2)))
        .child(dot(dot_color))
        .child(
            crate::view::brand_marks::mark_el(cli.id, ICON_MARK, name_color)
                .unwrap_or_else(|| row().size(Size::Fixed(ICON_MARK), Size::Fixed(ICON_MARK))),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(2.0 * LINE_H_SMALL))
                .gap(0.0)
                .child(fixed_label_semibold(
                    cli.name,
                    FS_SMALL,
                    name_color,
                    LINE_H_SMALL,
                ))
                .child(
                    El::text(
                        fit_text_owned(detail, FS_CAPTION, detail_w, false),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(Size::Fixed(detail_w), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    if installed {
        let expanded = state.agent_expanded() == Some(cli.id);
        let id = cli.id.to_owned();
        let toggle_id = cli.id.to_owned();
        let toggle_label = if expanded {
            tr("agents.hide")
        } else {
            tr("agents.settings")
        };
        if can_update {
            let update_id = cli.id.to_owned();
            line = line.child(primary_button(
                state,
                &tr("agents.update"),
                &format!("agents.update.{}", cli.id),
                66.0,
                move |s: &mut State| {
                    s.request_agent_update(&update_id);
                },
            ));
        }
        line = line
            .child(
                small_button(
                    state,
                    &toggle_label,
                    &format!("agents.settings.{}", cli.id),
                    66.0,
                )
                .on_press(move |s: &mut State| s.toggle_agent_expanded(&toggle_id)),
            )
            .child(primary_button(
                state,
                &tr("agents.launch"),
                &format!("agents.launch.{}", cli.id),
                66.0,
                move |s: &mut State| {
                    s.launch_agent_cli(&id);
                },
            ));
    }
    line
}

fn dot(color: Color) -> El {
    row()
        .size(Size::Fixed(SPACE_MD), Size::Fixed(SPACE_MD))
        .fill(color)
        .radius(RADIUS_XS)
}

pub(in crate::view) fn primary_button(
    state: &State,
    label: &str,
    key: &str,
    width: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Primary)
        .height(CONTROL_COMPACT)
        .width(width)
        .font(FS_SMALL)
        .radius(RADIUS_SM);
    Button::new(spec).on_press(press).build(state)
}

fn install_card(state: &State, cli: &AgentCli, content_w: f32) -> (El, f32) {
    let id = cli.id.to_owned();
    let home_id = cli.id.to_owned();
    let inner_w = (content_w - 16.0).max(120.0);
    let installable = state.agent_installable(cli.id);
    let command_w = (inner_w - 172.0 - if installable { 74.0 } else { 0.0 }).max(80.0);
    let run_id = cli.id.to_owned();
    let note = tr_args("agents.install_note", &[("cli", Arg::Str(cli.name))]);
    let card = col()
        .key(format!("agents.install.{}", cli.id))
        .size(Size::Fixed(content_w), Size::Fixed(INSTALL_H))
        .padding(edges(SPACE_XL, SPACE_2XS, 0.0, SPACE_2XS))
        .gap(SPACE_XS)
        .child(
            El::text(fit_text(&note, FS_SMALL, inner_w, false), FS_SMALL, muted())
                .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(command_w), Size::Fixed(CONTROL_LARGE))
                        .fill(t().surface)
                        .border(divider(), 1.0)
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                        .align(Align::Center)
                        .clip()
                        .child(
                            El::mono(
                                fit_mono_text(cli.install_hint, FS_SMALL, command_w - 16.0),
                                FS_SMALL,
                                fg_body(),
                            )
                            .size(
                                Size::Fixed((command_w - 16.0).max(20.0)),
                                Size::Fixed(LINE_H_SMALL),
                            ),
                        ),
                )
                .then_if(installable, |line| {
                    line.child(primary_button(
                        state,
                        &tr("agents.install"),
                        &format!("agents.install.run.{}", cli.id),
                        66.0,
                        move |s: &mut State| {
                            s.request_agent_install(&run_id);
                        },
                    ))
                })
                .child(
                    small_button(
                        state,
                        &tr("agents.copy"),
                        &format!("agents.install.copy.{}", cli.id),
                        58.0,
                    )
                    .on_press(move |s: &mut State| s.copy_agent_install_hint(&id)),
                )
                .child(
                    small_button(
                        state,
                        &tr("agents.open_page"),
                        &format!("agents.install.home.{}", cli.id),
                        84.0,
                    )
                    .on_press(move |s: &mut State| s.open_agent_homepage(&home_id)),
                ),
        );
    (card, INSTALL_H)
}

fn settings_card(
    state: &State,
    cli: &AgentCli,
    content_w: f32,
    card_y: f32,
    field_ys: &mut Vec<(String, f32)>,
) -> (El, f32) {
    let inner_w = (content_w - 24.0).max(120.0);
    let mut model_row = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CONTROL_LARGE))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(fixed_label_medium(
            &tr("agents.model"),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ));
    let id = cli.id.to_owned();
    for (label, value) in cli.model_options() {
        let key_slug = if value.is_empty() { "default" } else { value };
        let key = format!("agents.{}.model.{}", cli.id, key_slug);
        let selected = cli.model == value;
        let hovered = is_hovered(state, &key);
        let chip_w = text_width_px(label, FS_CAPTION, true) + 20.0;
        let chip_id = id.clone();
        let chosen = value.to_owned();
        let chip_name = tr_args(
            "agents.model_chip",
            &[("cli", Arg::Str(cli.name)), ("label", Arg::Str(label))],
        );
        model_row = model_row.child(
            crate::view::widgets::press::Pressable::new(key, chip_name)
                .rest(if selected {
                    fg_u8(ALPHA_HOVER_STRONG)
                } else if hovered {
                    fg_u8(ALPHA_HOVER / 2)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(chip_w), Size::Fixed(CONTROL_COMPACT))
                        .border(if selected { t().ring } else { control_border() }, 1.0)
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(
                                label,
                                FS_CAPTION,
                                if selected { fg_text() } else { muted() },
                            )
                            .medium()
                            .size(Size::Fixed(chip_w - 8.0), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| {
                        s.set_agent_model(&chip_id, &chosen);
                    },
                ),
        );
    }
    let mut card = col()
        .key(format!("agents.settings.card.{}", cli.id))
        .size(Size::Fixed(content_w), Size::Fixed(SETTINGS_H))
        .fill(t().surface)
        .border(divider(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_LG))
        .gap(SPACE_MD)
        .child(model_row);
    for (index, field) in AgentField::ALL.into_iter().enumerate() {
        let key = format!("agents.{}.field.{}", cli.id, field.slug());
        // Card padding, model row, gap, then the field rows; the input
        // box sits under its label and its text is centred in the box.
        let y = card_y
            + SPACE_LG
            + CONTROL_LARGE
            + SPACE_MD
            + index as f32 * (FIELD_H + SPACE_MD)
            + LINE_H_SMALL
            + SPACE_XS
            + (CONTROL_LARGE - LINE_H_SMALL) / 2.0;
        field_ys.push((key, y));
        card = card.child(field_row(state, cli, field, inner_w));
    }
    (card, SETTINGS_H)
}

fn field_row(state: &State, cli: &AgentCli, field: AgentField, width: f32) -> El {
    let editing = state.agent_editing();
    let focused = editing.is_some_and(|(id, active, _)| id == cli.id && active == field);

    let committed = match field {
        AgentField::Command => cli.command.as_str(),
        AgentField::Args => cli.args.as_str(),
        AgentField::Env => cli.env.as_str(),
        AgentField::Prompt => cli.prompt.as_str(),
    };
    let key = format!("agents.{}.field.{}", cli.id, field.slug());
    let label = format!("{} {}", cli.name, field.label());
    let no_prompt = tr("agents.no_default_prompt");
    let placeholder = if field == AgentField::Prompt {
        no_prompt.as_str()
    } else {
        field.placeholder()
    };
    let hint_w = (width - 150.0).max(60.0);
    let box_w = width.max(60.0);
    let mut input = row()
        .key(key.clone())
        .role("text")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(box_w), Size::Fixed(CONTROL_LARGE))
        .fill(select_fill())
        .border(if focused { t().ring } else { control_border() }, 1.0)
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
        .gap(HAIRLINE)
        .clip();
    let id = cli.id.to_owned();
    input = input.on_press(move |s: &mut State| s.begin_agent_edit(&id, field));
    if let Some(inner) = state.field_by_key(&key) {
        let text_w = (box_w - 20.0).max(20.0);
        let body = single_line_body(
            state,
            &key,
            inner,
            focused,
            placeholder,
            text_w,
            FieldLook::small(),
            None,
        );
        input = input.child(body);
    } else if committed.is_empty() && !focused {
        input = input.child(
            El::text(
                fit_text(placeholder, FS_SMALL, box_w - 20.0, false),
                FS_SMALL,
                dim(),
            )
            .size(
                Size::Fixed((box_w - 20.0).max(20.0)),
                Size::Fixed(LINE_H_SMALL),
            ),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(FIELD_H))
        .gap(SPACE_XS)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(fixed_label_semibold(
                    field.label(),
                    FS_SMALL,
                    fg_text(),
                    LINE_H_SMALL,
                ))
                .child(
                    El::text(
                        fit_text(field.hint(), FS_CAPTION, hint_w, false),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(Size::Fixed(hint_w), Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .child(input)
}

fn session_row(state: &State, entry: &AgentSessionEntry, content_w: f32, now: u64) -> El {
    let mut detail = entry.agent_name().to_owned();
    if !entry.model.is_empty() {
        detail.push_str(" · ");
        detail.push_str(&entry.model);
    }
    if entry.tokens > 0 {
        detail.push_str(" · ");
        let _ = detail.write_str(&tr_args(
            "a11y_i18n.plural.agents.tokens_n",
            &[("n", Arg::Str(&format_tokens(entry.tokens)))],
        ));
    }
    detail.push_str(" · ");
    detail.push_str(&short_time_ago(entry.updated, now));
    let text_w = (content_w - 118.0).max(80.0);
    let agent = entry.agent;
    let session_id = entry.id.clone();
    let untitled = tr("agents.untitled");
    let title = if entry.title.trim().is_empty() {
        untitled.as_str()
    } else {
        entry.title.as_str()
    };
    row()
        .key(format!("agents.session.{}.{}", entry.agent, entry.id))
        .size(Size::Fixed(content_w), Size::Fixed(SESSION_ROW_H))
        .padding(edges(SPACE_MD, SPACE_XS, SPACE_SM, SPACE_XS))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(dot(t().info))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(2.0 * LINE_H_SMALL))
                .gap(0.0)
                .child(
                    El::text(
                        fit_text(title, FS_SMALL, text_w, false),
                        FS_SMALL,
                        fg_text(),
                    )
                    .medium()
                    .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                )
                .child(
                    El::text(
                        fit_text_owned(detail, FS_CAPTION, text_w, false),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .child(primary_button(
            state,
            &tr("agents.resume"),
            &format!("agents.resume.{}.{}", entry.agent, entry.id),
            68.0,
            move |s: &mut State| {
                s.resume_agent_session(agent, &session_id);
            },
        ))
}
