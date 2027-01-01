//! First-run onboarding card and the local crash report dialog.

use crate::icons::AppIcon;
use crate::state::{Connection, ConnectionStatus, FieldBox, OnboardingStep, Permission};
use crate::theme_tokens::fg_u8;
use crate::view::dialog_scroll::{DIALOG_MARGIN, Fitted, fit_panel};
use crate::view::field::{FieldLook, single_line_body};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    ALPHA_DIM, ALPHA_HOVER, ALPHA_SOFT, FS_BODY, FS_CAPTION, FS_SMALL, FS_XL, RADIUS_CHIP,
    RADIUS_MD, RADIUS_SM, RADIUS_XXS, SCRIM_ALPHA, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XL, SPACE_XS, control_border, dim, divider, edges, fg_body, fg_text, green, muted, red,
    yellow,
};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{
    dialog_surface, fixed_label, fixed_label_medium, hairline, modal_overlay, scrim, spacer,
};
use lumen_i18n::Arg;

const PANEL_PAD: f32 = 24.0;
/// Room the step keeps free for the scroll bar (and the focus ring beside it) when a short window
/// makes it scroll.
const SCROLL_GUTTER: f32 = 12.0;
/// Side padding inside a provider tile.
const TILE_PAD_X: f32 = 12.0;
const BODY_H: f32 = 421.0;
/// Height of the step body between the title and the footer.
const BODY_STEP_H: f32 = 204.0;

#[allow(
    clippy::too_many_arguments,
    reason = "one button builder covers plain, icon-leading and shortcut-hinted footer buttons"
)]
fn card_button_with(
    state: &State,
    key: &str,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    icon: Option<AppIcon>,
    hint: Option<&str>,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let hint_w = if hint.is_some() { 26.0 } else { 0.0 };
    let width = card_button_width(label, icon_w + hint_w);
    let mut spec = ButtonSpec::new(key, label)
        .variant(variant)
        .size(ButtonSize::Md32)
        .height(32.0)
        .width(width)
        .font(FS_SMALL)
        .enabled(enabled)
        .radius(RADIUS_MD);
    if let Some(icon) = icon {
        spec = spec.icon(icon);
    }
    if let Some(hint) = hint {
        spec = spec.hint(hint);
    }
    Button::new(spec).on_press(press).build(state)
}

fn card_button_width(label: &str, extra: f32) -> f32 {
    let text_w = text_width_px(label, FS_SMALL, true);
    ((text_w + 24.0 + extra).max(48.0) / 4.0).ceil() * 4.0
}

fn card_button(
    state: &State,
    key: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let variant = if primary {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Ghost
    };
    card_button_with(state, key, label, variant, enabled, None, None, press)
}

/// A ghost button whose text, not its hover box, starts on the content edge.
fn flush_ghost_button(
    state: &State,
    key: &str,
    label: &str,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let width = card_button_width(label, 0.0);
    let inset = ((width - text_width_px(label, FS_SMALL, true)) / 2.0).floor();
    row()
        .size(Size::Fixed(width - inset), Size::Fixed(32.0))
        .child(card_button(state, key, label, false, true, press).absolute(-inset, 0.0))
}

/// The onboarding card overlay, when the first-run flow is open.
pub(in crate::view) fn onboarding_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.onboarding_away() {
        return Some(return_pill(state, width));
    }
    if !state.onboarding_visible() {
        return None;
    }
    let step = state.onboarding().step();
    let panel_w = (width - 48.0).clamp(320.0, 580.0);
    let extra = if step == OnboardingStep::Provider {
        connect_extra(state.connections().len())
    } else {
        0.0
    };
    let panel_h = BODY_H + extra;
    let inner_w = panel_w - 2.0 * PANEL_PAD;
    let body_w = if panel_h > height - 2.0 * DIALOG_MARGIN {
        inner_w - SCROLL_GUTTER
    } else {
        inner_w
    };
    let title = tr("onboarding.welcome.title");
    let panel = dialog_surface("onboarding.dialog")
        .role("dialog")
        .label(title)
        .padding(Edges::all(PANEL_PAD))
        .gap(SPACE_XL)
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .child(progress_row(step, inner_w))
        .child(title_block(step, inner_w))
        .child(step_body(state, step, body_w, extra))
        .child(spacer())
        .child(footer_block(state, step, inner_w));
    // Progress and title stay above the buttons; the step itself scrolls in a short window.
    let Fitted {
        panel,
        panel_h,
        offset,
    } = fit_panel(state, "onboarding", panel, panel_w, panel_h, height, (2, 1));
    let panel = panel.size(Size::Fixed(panel_w), Size::Fixed(panel_h));
    let left = ((width - panel_w) / 2.0).round().max(8.0);
    let top = ((height - panel_h) / 2.0).round().max(16.0);
    if step == OnboardingStep::Folder {
        // Panel border 1 + padding, then progress (24+12), title (50+12), body to the field.
        let field_y =
            top - offset + 1.0 + PANEL_PAD + STEP_H + 12.0 + 50.0 + 12.0 + 16.0 + 6.0 + 9.0;
        state.report_field_box(
            "onboarding.folder",
            FieldBox {
                x: left + 1.0 + PANEL_PAD + 1.0 + 10.0,
                y: field_y,
                w: (body_w - 24.0).max(40.0),
                h: 18.0,
                font: FS_BODY,
            },
        );
    }
    let scrim_el = scrim(
        "onboarding.scrim",
        &tr("common.close_dialog"),
        width,
        height,
        SCRIM_ALPHA,
        |_s: &mut State| {},
    );
    Some(modal_overlay(
        width,
        height,
        scrim_el,
        panel.absolute(left, top),
    ))
}

/// Short name of a step: the tooltip and the accessible name of its stepper bar.
pub(in crate::view) fn step_name(step: OnboardingStep) -> String {
    tr(match step {
        OnboardingStep::Provider => "sidebar_home.onboarding.step.provider",
        OnboardingStep::Folder => "sidebar_home.onboarding.step.folder",
        OnboardingStep::Approval => "sidebar_home.onboarding.step.approval",
    })
}

/// Stepper targets: 24 px idle and 40 px current, 24 px tall with a 4 px bar inside.
const STEP_W: f32 = 24.0;
const STEP_ACTIVE_W: f32 = 40.0;
const STEP_H: f32 = 24.0;

fn progress_row(step: OnboardingStep, width: f32) -> El {
    let current = step.index() + 1;
    let label = tr_args(
        "onboarding.step",
        &[
            ("current", Arg::Usize(current)),
            ("total", Arg::Usize(OnboardingStep::ALL.len())),
        ],
    );
    let label = fit_text(&label, FS_CAPTION, (width * 0.3).max(40.0), false);
    let mut bars = row()
        .size(Size::Auto, Size::Fixed(STEP_H))
        .gap(SPACE_MD)
        .align(Align::Center);
    let active_fill = t().text;
    let done_base = muted();
    let done_fill =
        crate::view::theme::wash(done_base, (f32::from(done_base.a) * 0.7).round() as u8);
    let upcoming_fill =
        crate::view::theme::wash(done_base, (f32::from(done_base.a) * 0.25).round() as u8);
    for candidate in OnboardingStep::ALL {
        let active = candidate == step;
        let done = candidate.index() < step.index();
        let fill = if active {
            active_fill
        } else if done {
            done_fill
        } else {
            upcoming_fill
        };
        let bar_w = if active { STEP_ACTIVE_W } else { STEP_W };
        let title = tr_args(
            "sidebar_home.onboarding.step.go",
            &[
                ("n", Arg::Usize(candidate.index() + 1)),
                ("title", Arg::Str(&step_name(candidate))),
            ],
        );
        let key = format!("onboarding.step.{}", candidate.index());
        let mut item = crate::view::widgets::press::Pressable::new(key, title)
            .frame(row())
            .size(Size::Fixed(bar_w), Size::Fixed(STEP_H))
            .align(Align::Center)
            // The ring hugs the 4px bar, not the 24px target around it.
            .outline_inset(-4.0, 6.0)
            .on_press(move |s: &mut State| s.onboarding_go(candidate))
            .child(
                row()
                    .size(Size::Fixed(bar_w), Size::Fixed(4.0))
                    .radius(RADIUS_XXS)
                    .fill(fill),
            );
        if active {
            item = item.checked(true);
        }
        bars = bars.child(item);
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(STEP_H))
        .gap(SPACE_XL)
        .align(Align::Center)
        .child(bars)
        .child(spacer())
        .child(fixed_label(&label, FS_CAPTION, muted(), 16.0))
}

fn title_block(step: OnboardingStep, width: f32) -> El {
    let (title_id, subtitle_id) = match step {
        OnboardingStep::Provider => ("onboarding.provider.title", "onboarding.provider.subtitle"),
        OnboardingStep::Folder => ("onboarding.folder.title", "onboarding.folder.subtitle"),
        OnboardingStep::Approval => (
            "permission.onboarding.title",
            "permission.onboarding.subtitle",
        ),
    };
    let title = tr(title_id);
    let subtitle = tr(subtitle_id);
    // Up to two lines, so no language loses the end of the sentence.
    let lines = if text_width_px(&subtitle, FS_BODY, false) > width {
        2.0
    } else {
        1.0
    };
    col()
        .size(Size::Grow(1.0), Size::Fixed(32.0 + 18.0 * lines))
        .gap(SPACE_XS)
        .child(
            El::text(fit_text(&title, 18.0, width, true), FS_XL, fg_text())
                .semibold()
                .size(Size::Fixed(width), Size::Fixed(26.0)),
        )
        .child(
            El::text(subtitle, FS_BODY, muted())
                .wrap()
                .max_lines(2)
                .size(Size::Fixed(width), Size::Fixed(18.0 * lines)),
        )
}

/// Most CLIs and providers the step lists.
const MAX_TILES: usize = 8;
/// Tile rows the card is sized for; each further row makes it taller.
const BASE_TILE_ROWS: usize = 3;

/// Height the provider step needs beyond the card's usual one.
fn connect_extra(connections: usize) -> f32 {
    let rows = connections.min(MAX_TILES).div_ceil(2);
    rows.saturating_sub(BASE_TILE_ROWS) as f32 * (TILE_NAME_H + TILE_STATUS_H + 14.0 + 6.0)
}
/// Line heights of a tile: the name, then each line of its status.
const TILE_NAME_H: f32 = 17.0;
const TILE_STATUS_H: f32 = 16.0;

fn status_label(status: ConnectionStatus) -> (String, Color) {
    match status {
        ConnectionStatus::SignedIn => (tr("sidebar_home.connect.status.signed_in"), green()),
        ConnectionStatus::Ready => (tr("sidebar_home.connect.status.ready"), green()),
        ConnectionStatus::NotSignedIn => {
            (tr("sidebar_home.connect.status.not_signed_in"), yellow())
        }
        ConnectionStatus::NotInstalled => (tr("sidebar_home.connect.status.not_installed"), dim()),
        ConnectionStatus::KeyNeeded => (tr("onboarding.provider.key_needed"), dim()),
    }
}

/// The way back to the card while a sign-in terminal or the key form is in front.
fn return_pill(state: &State, width: f32) -> El {
    let label = tr("sidebar_home.onboarding.back_to_setup");
    let button_w = card_button_width(&label, 20.0);
    row()
        .key("onboarding.away")
        .size(Size::Fixed(button_w), Size::Fixed(32.0))
        .fill(t().surface_raised)
        .radius(RADIUS_MD)
        .child(card_button_with(
            state,
            "onboarding.return",
            &label,
            ButtonVariant::Primary,
            true,
            Some(AppIcon::ChevronLeft),
            None,
            |s: &mut State| s.onboarding_return(),
        ))
        // Centred in the page header's band, clear of the text that scrolls under it.
        .absolute(((width - button_w) / 2.0).round().max(8.0), 36.0)
}

/// `slot` is the room every tile reserves for a fix button, so both columns are equally wide.
fn connection_tile(
    state: &State,
    connection: Connection,
    width: f32,
    slot: f32,
    tile_h: f32,
) -> El {
    let key = format!("onboarding.connect.{}", connection.provider);
    let (status, color) = status_label(connection.status);
    let selected = connection.selected && connection.status.usable();
    // The next step for a row that is not ready sits beside it: Install, Sign in or Add key.
    let fix = connection.status.fix();
    let button = fix.map(|fix| {
        let label = tr(fix.label_id());
        let provider = connection.provider.clone();
        card_button_with(
            state,
            &format!("onboarding.fix.{}", connection.provider),
            &label,
            ButtonVariant::Outline,
            true,
            None,
            None,
            move |s: &mut State| s.apply_provider_fix(&provider, fix),
        )
        .label(format!("{label}: {}", connection.label)) // i18n-ignore
    });
    let cell_w = width;
    let width = width - slot;
    let text_w = width - TILE_PAD_X * 2.0;
    let status_lines = wrap_to_width(&status, FS_CAPTION, text_w - 14.0, false);
    let words_h = TILE_NAME_H + TILE_STATUS_H * status_lines.len().max(1) as f32;
    let content = row()
        .size(Size::Fixed(width), Size::Fixed(tile_h))
        .border(if selected { t().ring } else { divider() }, 1.0)
        .radius(RADIUS_SM)
        .padding(Edges::xy(TILE_PAD_X, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .radius(RADIUS_CHIP)
                .fill(color),
        )
        .child(
            status_lines.iter().fold(
                col()
                    .size(Size::Fixed(text_w - 14.0), Size::Fixed(words_h))
                    .justify(Justify::Center)
                    .child(fixed_label_medium(
                        &fit_text(&connection.label, FS_SMALL, text_w - 14.0, true),
                        FS_SMALL,
                        fg_text(),
                        TILE_NAME_H,
                    )),
                |words, line| words.child(fixed_label(line, FS_CAPTION, muted(), TILE_STATUS_H)),
            ),
        );
    let name = format!("{}, {status}", connection.label); // i18n-ignore
    let main = if connection.status.usable() {
        let fill = if state.input().hovered == Some(key.as_str()) {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        };
        let provider = connection.provider;
        crate::view::widgets::press::Pressable::new(key, name)
            .rest(fill)
            .build(content.pressed(selected), move |s: &mut State| {
                s.connect_provider(&provider)
            })
    } else {
        content.key(key).role("text").label(name)
    };
    let cell = row()
        .size(Size::Fixed(cell_w), Size::Fixed(tile_h))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(main);
    match button {
        Some(button) => cell.child(button),
        None => cell,
    }
}

/// Step one: what was found on this machine, to pick from, and how to add the rest.
fn connect_body(state: &State, width: f32) -> El {
    let connections = state.connections();
    let summary = if connections.iter().any(|c| c.status.usable()) {
        None
    } else {
        Some(tr("sidebar_home.connect.none"))
    };
    let tile_w = ((width - 8.0) / 2.0).floor();
    // Each column reserves room only for its own buttons, so a column without one is not left
    // with a hole beside its tiles.
    let mut slots = [0.0_f32; 2];
    for (index, connection) in connections.iter().take(MAX_TILES).enumerate() {
        if let Some(fix) = connection.status.fix() {
            let need = card_button_width(&tr(fix.label_id()), 0.0) + 6.0;
            slots[index % 2] = slots[index % 2].max(need);
        }
    }
    // Twelve px of air above and below the longest tile's words.
    let lines = connections
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let room = tile_w - slots[index % 2] - TILE_PAD_X * 2.0 - 14.0;
            wrap_to_width(&status_label(c.status).0, FS_CAPTION, room, false).len()
        })
        .max()
        .unwrap_or(1)
        .max(1);
    let tile_h = TILE_NAME_H + TILE_STATUS_H * lines as f32 + 14.0;
    let body_h = BODY_STEP_H + connect_extra(connections.len());
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(SPACE_SM);
    // Only an empty list needs words: the tiles under the subtitle speak for themselves.
    body = body.children(summary.map(|summary| {
        fixed_label(
            &fit_text(&summary, FS_CAPTION, width, false),
            FS_CAPTION,
            muted(),
            16.0,
        )
    }));
    let mut tiles = connections.into_iter().take(MAX_TILES).peekable();
    while tiles.peek().is_some() {
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(tile_h))
            .gap(SPACE_MD);
        for (column, connection) in tiles.by_ref().take(2).enumerate() {
            line = line.child(connection_tile(
                state,
                connection,
                tile_w,
                slots[column],
                tile_h,
            ));
        }
        body = body.child(line);
    }
    body.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(32.0))
            .gap(SPACE_MD)
            .child(card_button_with(
                state,
                "onboarding.provider_settings",
                &tr("onboarding.provider.open_settings"),
                ButtonVariant::Outline,
                true,
                None,
                None,
                |s: &mut State| s.onboarding_open_settings(),
            ))
            .child(card_button(
                state,
                "onboarding.check_again",
                &tr("sidebar_home.connect.check_again"),
                false,
                true,
                |s: &mut State| s.connections_check_again(),
            )),
    )
}

/// The sentence of a choice, in as many lines as it needs, and their height beyond the first.
fn choice_words(text: &str, width: f32) -> (El, f32) {
    // Padding, the gap and the mark of the choice leave this much.
    let lines = wrap_to_width(
        text,
        FS_CAPTION,
        width - 2.0 * SPACE_LG - SPACE_MD - 12.0,
        false,
    );
    let height = 16.0 * lines.len().max(1) as f32;
    let words = col().size(Size::Grow(1.0), Size::Fixed(height)).children(
        lines
            .iter()
            .map(|line| fixed_label(line, FS_CAPTION, muted(), 16.0)),
    );
    (words, height - 16.0)
}

fn step_body(state: &State, step: OnboardingStep, width: f32, extra: f32) -> El {
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(BODY_STEP_H + extra))
        .gap(SPACE_SM);
    match step {
        OnboardingStep::Provider => body = body.child(connect_body(state, width)),
        OnboardingStep::Approval => {
            // What runs commands unasked is not offered before the first turn; Settings has it.
            let choices = [
                (Permission::Ask, "onboarding.approval.ask"),
                (Permission::Plan, "onboarding.approval.plan"),
                (Permission::Edit, "onboarding.approval.edit"),
            ];
            for (value, key) in choices {
                let label = tr(value.label_id());
                let (desc, extra_h) = choice_words(&tr(value.desc_id()), width);
                let selected = state.permission() == value;
                let hovered = state.input().hovered == Some(key);
                let fill = if selected {
                    fg_u8(ALPHA_SOFT)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                };
                body = body.child(
                    crate::view::widgets::press::Pressable::new(key, label.clone())
                        .rest(fill)
                        .build(
                            row()
                                .pressed(selected)
                                .size(Size::Fixed(width), Size::Fixed(44.0 + extra_h))
                                .border(
                                    if selected {
                                        t().ring
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                    1.0,
                                )
                                .radius(RADIUS_SM)
                                .padding(Edges::xy(SPACE_LG, SPACE_XS))
                                .gap(SPACE_MD)
                                .align(Align::Center)
                                .child(
                                    col()
                                        .size(Size::Grow(1.0), Size::Fixed(34.0 + extra_h))
                                        .justify(Justify::Center)
                                        .gap(SPACE_2XS)
                                        .child(
                                            El::text(label, FS_SMALL, fg_text())
                                                .medium()
                                                .fit_content()
                                                .height(Size::Fixed(16.0)),
                                        )
                                        .child(desc),
                                )
                                .child(
                                    row()
                                        .size(Size::Fixed(12.0), Size::Fixed(12.0))
                                        .radius(RADIUS_SM)
                                        .border(
                                            if selected {
                                                t().accent
                                            } else {
                                                fg_u8(ALPHA_DIM)
                                            },
                                            1.5,
                                        )
                                        .center()
                                        .then_if(selected, |dot| {
                                            dot.child(
                                                row()
                                                    .size(Size::Fixed(5.0), Size::Fixed(5.0))
                                                    .radius(RADIUS_CHIP)
                                                    .fill(t().accent),
                                            )
                                        }),
                                ),
                            move |s: &mut State| s.select_permission(value),
                        ),
                );
            }
        }
        OnboardingStep::Folder => {
            let field_label = tr("onboarding.folder.path_label");
            let budget = (width - 24.0).max(60.0);
            let body_el = state
                .field_by_key("onboarding.folder")
                .map(|field| {
                    single_line_body(
                        state,
                        "onboarding.folder",
                        field,
                        true,
                        &tr("onboarding.folder.placeholder"),
                        budget,
                        FieldLook {
                            font: FS_BODY,
                            color: fg_text(),
                            placeholder_color: dim(),
                            height: 18.0,
                        },
                        None,
                    )
                })
                .unwrap_or_else(|| row().size(Size::Fixed(budget), Size::Fixed(18.0)));
            let field = crate::view::widgets::press::Pressable::new(
                "onboarding.folder",
                field_label.clone(),
            )
            .rest(t().surface)
            .build(
                row()
                    .role("text")
                    .size(Size::Fixed(width), Size::Fixed(36.0))
                    // The focus ring marks focus; at rest this is a field like any other.
                    .border(control_border(), 1.0)
                    .radius(RADIUS_MD)
                    .padding(Edges::xy(SPACE_LG, 0.0))
                    .gap(SPACE_2XS)
                    .align(Align::Center)
                    .child(body_el),
                |_s: &mut State| {},
            );
            let current_label = tr("onboarding.folder.current_label");
            let current = tr_args(
                "onboarding.folder.current",
                &[
                    ("label", Arg::Str(&current_label)),
                    ("path", Arg::Str(&state.cwd_display())),
                ],
            );
            body = body
                .child(fixed_label_medium(&field_label, FS_SMALL, fg_body(), 16.0))
                .child(field)
                .then_if(state.folder_chooser_available(), |el| {
                    el.child(card_button_with(
                        state,
                        "onboarding.browse",
                        &tr("nav_flows.addrepo.browse"),
                        ButtonVariant::Outline,
                        true,
                        None,
                        None,
                        |s: &mut State| s.onboarding_browse(),
                    ))
                })
                .child(fixed_label(
                    &fit_text(&current, FS_CAPTION, width, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                ));
            if let Some(error) = state.onboarding().folder_error() {
                body = body.child(fixed_label(
                    &fit_text(error, FS_SMALL, width, false),
                    FS_SMALL,
                    red(),
                    16.0,
                ));
            }
        }
    }
    body
}

fn footer_block(state: &State, step: OnboardingStep, width: f32) -> El {
    col()
        .size(Size::Grow(1.0), Size::Fixed(45.0))
        .gap(0.0)
        .child(hairline(divider(), 1.0))
        .child(
            footer_row(state, step, width)
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .padding(edges(0.0, SPACE_XL, 0.0, 0.0)),
        )
}

/// The skip confirmation: the question on the left, "No, keep going" and Skip on the right.
fn skip_confirm_row(state: &State, width: f32) -> El {
    let question = format!(
        "{} {}",
        tr("sidebar_home.onboarding.skip_title"),
        tr("sidebar_home.onboarding.skip_body")
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(fixed_label(
            &fit_text(&question, FS_SMALL, (width - 220.0).max(60.0), false),
            FS_SMALL,
            muted(),
            16.0,
        ))
        .child(spacer())
        .child(card_button(
            state,
            "onboarding.keep_going",
            &tr("sidebar_home.onboarding.keep_going"),
            true,
            true,
            |s: &mut State| s.onboarding_cancel_skip(),
        ))
        .child(card_button(
            state,
            "onboarding.skip_confirm",
            &tr("onboarding.skip"),
            false,
            true,
            |s: &mut State| s.onboarding_skip(),
        ))
}

fn footer_row(state: &State, step: OnboardingStep, width: f32) -> El {
    if state.onboarding().skip_confirming() {
        return skip_confirm_row(state, width);
    }
    let mut row_el = row()
        .size(Size::Grow(1.0), Size::Fixed(32.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(flush_ghost_button(
            state,
            "onboarding.skip",
            &tr("onboarding.skip"),
            |s: &mut State| s.onboarding_request_skip(),
        ))
        .child(spacer());
    if step.previous().is_some() {
        row_el = row_el.child(card_button_with(
            state,
            "onboarding.back",
            &tr("onboarding.back"),
            ButtonVariant::Ghost,
            true,
            Some(AppIcon::ChevronLeft),
            None,
            |s: &mut State| s.onboarding_back(),
        ));
    }
    if step == OnboardingStep::Folder {
        row_el = row_el
            .child(card_button(
                state,
                "onboarding.open_folder",
                &tr("onboarding.open_folder"),
                true,
                true,
                |s: &mut State| s.onboarding_open_folder(),
            ))
            .child(card_button(
                state,
                "onboarding.next",
                &tr("onboarding.next"),
                false,
                true,
                |s: &mut State| s.onboarding_next(),
            ));
    } else {
        let label = tr(if step.next().is_some() {
            "onboarding.next"
        } else {
            "onboarding.finish"
        });
        row_el = row_el.child(card_button_with(
            state,
            "onboarding.next",
            &label,
            ButtonVariant::Primary,
            true,
            None,
            Some("↵"),
            |s: &mut State| s.onboarding_next(),
        ));
    }
    row_el
}

/// The dialog shown on the first start after a crash (built with the shared dialog parts in
/// `overlay_dialogs::platform`).
pub(in crate::view) fn crash_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    crate::view::overlay_dialogs::crash_overlay(state, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three sentences are read whole in every language: the step keeps its height.
    #[test]
    fn the_sentences_of_the_permissions_fit_the_step() {
        for language in lumen_i18n::Language::ALL {
            let used: f32 = [Permission::Ask, Permission::Plan, Permission::Edit]
                .iter()
                .map(|value| {
                    let text = lumen_i18n::text(language, value.desc_id());
                    44.0 + choice_words(&text, 532.0).1
                })
                .sum();
            let used = used + 2.0 * SPACE_SM;
            assert!(used <= BODY_STEP_H, "{}: {used}", language.code());
        }
    }
}
