//! External CLI agent catalog: the launcher overlay (installed agents, install hints, per-agent
//! launch settings, resumable Claude/Codex sessions) and the quick-failure card.

use crate::view::theme::RADIUS_XS;
use crate::view::theme::{
    FS_MD, FS_XL, SPACE_2XL, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
};
use crate::view::theme::{HAIRLINE, ICON_LG, SPACE_2XS_PLUS, SPACE_XS_PLUS};
use std::fmt::Write as _;

use crate::state::{AgentCli, AgentCliStatus, AgentField, AgentSessionEntry, FieldBox};
use crate::theme_tokens::fg_u8;
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{
    fit_mono_text, fit_text, fit_text_owned, format_tokens, short_time_ago, text_width_px,
};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_HOVER_STRONG, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_MD, RADIUS_SM,
    SCRIM_ALPHA, control_border, dim, divider, edges, fg_body, fg_text, green, muted, over, red,
    select_fill, yellow,
};
use crate::view::widgets::{
    ScrollThumb, dialog_surface, fixed_label, fixed_label_medium, fixed_label_semibold, hairline,
    is_hovered, modal_overlay, overlay_root, scrim, scroll_thumb, small_button, spacer, thumb_len,
};
use lumen_core::timeutil::now_secs;
use lumen_i18n::Arg;

/// Side of a CLI's brand mark in its row.
const ICON_MARK: f32 = ICON_LG;

const PANEL_W: f32 = 760.0;
const PANEL_MAX_H: f32 = 720.0;
const HEADER_H: f32 = 62.0;
const PAD_X: f32 = 20.0;
const BODY_PAD_Y: f32 = 10.0;
const BLOCK_GAP: f32 = 8.0;
const SECTION_H: f32 = 28.0;
const AGENT_ROW_H: f32 = 54.0;
const SETTINGS_H: f32 = 312.0;
const FIELD_H: f32 = 56.0;
const INSTALL_H: f32 = 74.0;
const SESSION_ROW_H: f32 = 52.0;
const EMPTY_H: f32 = 32.0;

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
        .padding(edges(PAD_X, SPACE_XL, SPACE_XL, SPACE_LG))
        .gap(SPACE_LG)
        .align(Align::Center)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(42.0))
                .gap(SPACE_2XS)
                .child(El::text(title.clone(), FS_XL, fg_text()).semibold().size(
                    Size::Fixed(text_width_px(&title, FS_XL, true) + 1.0),
                    Size::Fixed(24.0),
                ))
                .child(
                    El::text(
                        fit_text(&subtitle, FS_SMALL, (panel_w - 240.0).max(120.0), false),
                        FS_SMALL,
                        muted(),
                    )
                    .size(Size::Fixed((panel_w - 240.0).max(120.0)), Size::Fixed(16.0)),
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
        .child(fixed_label_semibold(title, FS_SMALL, fg_text(), 16.0));
    if let Some(note) = note {
        line = line.child(fixed_label(
            &fit_text(note, FS_TINY, (content_w - 220.0).max(60.0), false),
            FS_TINY,
            muted(),
            15.0,
        ));
    }
    line
}

fn empty_row(text: &str, content_w: f32) -> (El, f32) {
    (
        row()
            .size(Size::Fixed(content_w), Size::Fixed(EMPTY_H))
            .padding(edges(SPACE_LG, 0.0, SPACE_LG, 0.0))
            .align(Align::Center)
            .child(
                El::text(
                    fit_text(text, FS_SMALL, (content_w - 24.0).max(80.0), false),
                    FS_SMALL,
                    muted(),
                )
                .size(Size::Fixed((content_w - 24.0).max(80.0)), Size::Fixed(16.0)),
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
        .padding(edges(SPACE_LG, SPACE_SM, SPACE_MD, SPACE_SM))
        .gap(SPACE_LG)
        .align(Align::Center)
        .then_if(hovered, |el| el.fill(fg_u8(ALPHA_HOVER / 2)))
        .child(dot(dot_color))
        .child(
            crate::view::brand_marks::mark_el(cli.id, ICON_MARK, name_color)
                .unwrap_or_else(|| row().size(Size::Fixed(ICON_MARK), Size::Fixed(ICON_MARK))),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .gap(SPACE_2XS)
                .child(fixed_label_semibold(cli.name, FS_LABEL, name_color, 18.0))
                .child(
                    El::text(
                        fit_text_owned(detail, FS_TINY, detail_w, false),
                        FS_TINY,
                        muted(),
                    )
                    .size(Size::Fixed(detail_w), Size::Fixed(15.0)),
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
        .size(Size::Fixed(7.0), Size::Fixed(7.0))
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
        .height(26.0)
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
        .padding(edges(SPACE_2XL, SPACE_2XS, 0.0, SPACE_2XS))
        .gap(SPACE_SM)
        .child(
            El::text(fit_text(&note, FS_SMALL, inner_w, false), FS_SMALL, muted())
                .size(Size::Fixed(inner_w), Size::Fixed(16.0)),
        )
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(32.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(command_w), Size::Fixed(32.0))
                        .fill(t().background)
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
                            .size(Size::Fixed((command_w - 16.0).max(20.0)), Size::Fixed(16.0)),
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
        .size(Size::Fixed(inner_w), Size::Fixed(32.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(fixed_label_medium(
            &tr("agents.model"),
            FS_SMALL,
            muted(),
            16.0,
        ));
    let id = cli.id.to_owned();
    for (label, value) in cli.model_options() {
        let key_slug = if value.is_empty() { "default" } else { value };
        let key = format!("agents.{}.model.{}", cli.id, key_slug);
        let selected = cli.model == value;
        let hovered = is_hovered(state, &key);
        let chip_w = text_width_px(label, FS_TINY, true) + 20.0;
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
                        .size(Size::Fixed(chip_w), Size::Fixed(24.0))
                        .border(if selected { t().ring } else { control_border() }, 1.0)
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(label, FS_TINY, if selected { fg_text() } else { muted() })
                                .medium()
                                .size(Size::Fixed(chip_w - 8.0), Size::Fixed(15.0)),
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
        .fill(t().background)
        .border(divider(), 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::all(SPACE_XL))
        .gap(SPACE_MD)
        .child(model_row);
    for (index, field) in AgentField::ALL.into_iter().enumerate() {
        let key = format!("agents.{}.field.{}", cli.id, field.slug());
        // Card padding 12, model row 32, gap 8, then field rows of 56 with gap 8; the input
        // box sits 19 px into its row and its text is centered in the 32 px box.
        let y = card_y + 1.0 + 12.0 + 32.0 + 8.0 + index as f32 * (FIELD_H + 8.0) + 19.0 + 8.0;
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
        .size(Size::Fixed(box_w), Size::Fixed(32.0))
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
            .size(Size::Fixed((box_w - 20.0).max(20.0)), Size::Fixed(16.0)),
        );
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(FIELD_H))
        .gap(SPACE_2XS_PLUS)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(16.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(fixed_label_semibold(
                    field.label(),
                    FS_SMALL,
                    fg_text(),
                    16.0,
                ))
                .child(
                    El::text(
                        fit_text(field.hint(), FS_TINY, hint_w, false),
                        FS_TINY,
                        muted(),
                    )
                    .size(Size::Fixed(hint_w), Size::Fixed(15.0)),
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
        .padding(edges(SPACE_LG, SPACE_XS_PLUS, SPACE_SM, SPACE_XS_PLUS))
        .gap(SPACE_LG)
        .align(Align::Center)
        .child(dot(t().callout_note))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .gap(SPACE_2XS)
                .child(
                    El::text(
                        fit_text(title, FS_LABEL, text_w, false),
                        FS_LABEL,
                        fg_text(),
                    )
                    .medium()
                    .size(Size::Fixed(text_w), Size::Fixed(18.0)),
                )
                .child(
                    El::text(
                        fit_text_owned(detail, FS_TINY, text_w, false),
                        FS_TINY,
                        muted(),
                    )
                    .size(Size::Fixed(text_w), Size::Fixed(15.0)),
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

/// Catalog id of the label for a failure kind.
fn kind_key(kind: crate::state::AgentFailureKind) -> &'static str {
    use crate::state::AgentFailureKind as K;
    match kind {
        K::CommandNotFound => "agents.failure.kind.command_not_found",
        K::PermissionDenied => "agents.failure.kind.permission_denied",
        K::MissingRuntime => "agents.failure.kind.missing_runtime",
        K::TrustPrompt => "agents.failure.kind.trust_prompt",
        K::Auth => "agents.failure.kind.auth",
        K::UsageLimit => "agents.failure.kind.usage_limit",
        K::Network => "agents.failure.kind.network",
        K::Crash => "agents.failure.kind.crash",
        K::Exited => "agents.failure.kind.exited",
    }
}

/// Label id and button width of a failure follow-up; `None` for actions the card shows
/// elsewhere (Retry has its own button, the homepage link lives in the catalog).
fn action_label(action: &crate::state::AgentFailureAction) -> Option<(&'static str, f32)> {
    use crate::state::AgentFailureAction as A;
    match action {
        A::Install(_) => Some(("agents.failure.action.install", 150.0)),
        A::SignIn(_) => Some(("agents.failure.action.sign_in", 74.0)),
        A::SignInSlash(_) => Some(("agents.failure.action.sign_in_slash", 110.0)),
        A::EnableFolderTrust => Some(("agents.failure.action.enable_trust", 100.0)),
        A::CopyOutput => Some(("agents.failure.action.copy_output", 100.0)),
        A::Retry | A::OpenHomepage(_) => None,
    }
}

fn failure_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let failure = state.agent_failure()?;
    let card_w = 560.0_f32.min((width - 32.0).max(280.0));
    let inner_w = (card_w - 32.0).max(100.0);
    let output_count = failure
        .output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(4)
        .count();
    let output_h = if output_count == 0 {
        0.0
    } else {
        output_count as f32 * 16.0 + 12.0
    };
    let gaps = if output_h > 0.0 { 3.0 } else { 2.0 };
    let card_h = 32.0 + 20.0 + 28.0 + output_h + 30.0 + 6.0 * gaps;
    let left = ((width - card_w) / 2.0).round().max(8.0);
    let top = ((height - card_h - 36.0).max(12.0)).round();
    let title_text = tr_args("agents.failed", &[("name", Arg::Str(&failure.name))]);
    let mut card = col()
        .key("agent.failure")
        .role("alert")
        .label(title_text.clone())
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .fill(t().panel_surface)
        .border(over(red(), t().panel_surface), 1.0)
        .radius(RADIUS_LG)
        .padding(Edges::all(SPACE_2XL))
        .gap(SPACE_SM)
        .absolute(left, top)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(20.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(dot(red()))
                .child(El::text(title_text, FS_MD, red()).semibold().size(
                    Size::Fixed(text_width_px(&failure.name, 14.0, true) + 60.0),
                    Size::Fixed(20.0),
                ))
                .child(spacer())
                .child(fixed_label(
                    &format!("{} · {}", tr(kind_key(failure.kind)), failure.summary),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
        )
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(28.0))
                .fill(t().background)
                .border(divider(), 1.0)
                .radius(RADIUS_SM)
                .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                .align(Align::Center)
                .clip()
                .child(
                    El::mono(
                        fit_text(&failure.command, FS_SMALL, inner_w - 16.0, false),
                        FS_SMALL,
                        fg_body(),
                    )
                    .size(Size::Fixed((inner_w - 16.0).max(20.0)), Size::Fixed(16.0)),
                ),
        );
    if output_h > 0.0 {
        let mut output = col()
            .size(Size::Fixed(inner_w), Size::Fixed(output_h))
            .fill(t().background)
            .border(divider(), 1.0)
            .radius(RADIUS_SM)
            .padding(Edges::xy(SPACE_MD, SPACE_SM))
            .gap(0.0);
        for line in failure
            .output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(4)
        {
            output = output.child(
                El::mono(
                    fit_text(line.trim_end(), FS_TINY, inner_w - 20.0, false),
                    FS_TINY,
                    muted(),
                )
                .size(Size::Fixed((inner_w - 20.0).max(20.0)), Size::Fixed(16.0)),
            );
        }
        card = card.child(output);
    }
    let mut buttons = row()
        .size(Size::Fixed(inner_w), Size::Fixed(30.0))
        .gap(SPACE_MD)
        .justify(Justify::End)
        .align(Align::Center);
    // Up to two follow-ups the classification suggests (install, sign in, trust the folder, copy
    // the output), then Dismiss and Retry.
    // Dismiss, Retry and the gaps always fit; follow-ups are added while the card has room.
    let mut used = 74.0 + 68.0 + 8.0 * 2.0;
    for (index, action) in failure.actions.iter().enumerate() {
        let Some((label, width)) = action_label(action) else {
            continue;
        };
        if used + width + 8.0 > inner_w {
            continue;
        }
        used += width + 8.0;
        buttons = buttons.child(
            small_button(
                state,
                &tr(label),
                &format!("agent.failure.action.{index}"),
                width,
            )
            .on_press(move |s: &mut State| s.agent_failure_act(index)),
        );
    }
    card = card.child(
        buttons
            .child(
                small_button(state, &tr("agents.dismiss"), "agent.failure.dismiss", 74.0)
                    .on_press(|s: &mut State| s.dismiss_agent_failure()),
            )
            .child(primary_button(
                state,
                &tr("agents.retry"),
                "agent.failure.retry",
                68.0,
                |s: &mut State| {
                    s.retry_agent_launch();
                },
            )),
    );
    Some(overlay_root(width, height).child(card))
}
