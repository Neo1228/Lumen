//! Bodies of the first-run steps that pick settings: language, appearance, notifications,
//! integrations and chat-or-terminal. The card chrome (stepper, title, footer) stays in
//! `view/onboarding.rs`.

use crate::icons::{self, AppIcon};
use crate::state::{AgentSurface, Lang};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{ALPHA_DIM, RADIUS_CHIP, RADIUS_XXS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, dim, fg_text, green,
    muted, yellow,
};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered, switch_control};

/// Height of the single-line choice cells and rows.
const CELL_H: f32 = 32.0;
const ROW_GAP: f32 = 6.0;

/// A selectable card: the fill and border follow `selected` and hover, the radio dot sits on the
/// right when `radio` is set.
fn choice_shell(
    state: &State,
    key: &str,
    label: &str,
    selected: bool,
    width: f32,
    height: f32,
) -> El {
    let hovered = is_hovered(state, key);
    let fill = if selected {
        fg_u8(ALPHA_SOFT)
    } else if hovered {
        fg_u8(ALPHA_HOVER)
    } else {
        Color::TRANSPARENT
    };
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .checked(selected)
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(fill)
        .border(
            if selected {
                t().ring
            } else {
                crate::view::theme::divider()
            },
            1.0,
        )
        .radius(RADIUS_SM)
}

fn radio_dot(selected: bool) -> El {
    row()
        .size(Size::Fixed(12.0), Size::Fixed(12.0))
        .radius(RADIUS_SM)
        .border(
            if selected {
                t().primary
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
                    .fill(t().primary),
            )
        })
}

/// Language: the system choice plus every built-in language, three to a line.
pub(in crate::view) fn language_body(state: &State, width: f32) -> El {
    let current = state.settings_ui().prefs().lang;
    let columns = 3usize;
    let cell_w = ((width - ROW_GAP * (columns as f32 - 1.0)) / columns as f32).floor();
    let mut grid = col().size(Size::Fixed(width), Size::Auto).gap(ROW_GAP);
    let langs: Vec<Lang> = Lang::ALL.to_vec();
    for chunk in langs.chunks(columns) {
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(CELL_H))
            .gap(ROW_GAP);
        for lang in chunk {
            let lang = *lang;
            let selected = current == lang;
            let name = if lang == Lang::System {
                tr("settings.system")
            } else {
                lang.native_name().to_owned()
            };
            let slug = lang.catalog_key().rsplit('.').next().unwrap_or_default();
            let key = format!("onboarding.lang.{slug}");
            let color = if selected { fg_text() } else { muted() };
            let shown = fit_text(&name, FS_SMALL, (cell_w - 20.0 - 14.0).max(24.0), selected);
            let mut cell = choice_shell(state, &key, &name, selected, cell_w, CELL_H)
                .padding(Edges::xy(10.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .on_press(move |s: &mut State| s.set_language(lang))
                .child(if selected {
                    fixed_label_medium(&shown, FS_SMALL, color, 16.0)
                } else {
                    fixed_label(&shown, FS_SMALL, color, 16.0)
                });
            if selected {
                cell = cell.child(spacer_grow()).child(El::icon(
                    icons::svg(AppIcon::Check),
                    ICON_SM,
                    t().primary,
                ));
            }
            line = line.child(cell);
        }
        grid = grid.child(line);
    }
    grid
}

fn spacer_grow() -> El {
    row().size(Size::Grow(1.0), Size::Fixed(1.0))
}

/// Mini window preview of one appearance mode: a sidebar strip and a few text bars.
fn theme_preview_side(light: bool, w: f32, h: f32) -> El {
    let (bg, side, line, accent) = if light {
        (
            Color::rgb(0xf6, 0xf6, 0xf8), // token-ignore: illustration art
            Color::rgb(0xe8, 0xe8, 0xed), // token-ignore: illustration art
            Color::rgb(0x9a, 0x9a, 0xa4), // token-ignore: illustration art
            Color::rgb(0x4f, 0x7c, 0xff), // token-ignore: illustration art
        )
    } else {
        (
            Color::rgb(0x17, 0x17, 0x1b), // token-ignore: illustration art
            Color::rgb(0x23, 0x23, 0x29), // token-ignore: illustration art
            Color::rgb(0x8e, 0x8e, 0x9a), // token-ignore: illustration art
            Color::rgb(0x5b, 0x8c, 0xff), // token-ignore: illustration art
        )
    };
    let side_w = (w * 0.28).floor();
    let main_w = (w - side_w - 8.0).max(8.0);
    row()
        .size(Size::Fixed(w), Size::Fixed(h))
        .fill(bg)
        .clip()
        .child(
            col()
                .size(Size::Fixed(side_w), Size::Fixed(h))
                .fill(side)
                .padding(Edges::xy(4.0, 6.0))
                .gap(3.0)
                .children((0..3).map(|index| {
                    row()
                        .size(
                            Size::Fixed(if index == 2 {
                                (side_w * 0.45).floor()
                            } else {
                                side_w - 8.0
                            }),
                            Size::Fixed(3.0),
                        )
                        .radius(RADIUS_XXS)
                        .fill(line)
                })),
        )
        .child(spacer_grow())
        .child(
            col()
                .size(Size::Fixed(main_w), Size::Fixed(h))
                .padding(Edges::xy(4.0, 7.0))
                .gap(4.0)
                .child(
                    row()
                        .size(Size::Fixed((main_w * 0.30).floor()), Size::Fixed(4.0))
                        .radius(RADIUS_XXS)
                        .fill(accent),
                )
                .child(
                    row()
                        .size(Size::Fixed((main_w * 0.82).floor()), Size::Fixed(3.0))
                        .radius(RADIUS_XXS)
                        .fill(line),
                )
                .child(
                    row()
                        .size(Size::Fixed((main_w * 0.58).floor()), Size::Fixed(3.0))
                        .radius(RADIUS_XXS)
                        .fill(line),
                ),
        )
}

fn theme_preview(mode: usize, w: f32, h: f32) -> El {
    match mode {
        1 => theme_preview_side(false, w, h),
        2 => theme_preview_side(true, w, h),
        _ => {
            let half = (w / 2.0).floor();
            row()
                .size(Size::Fixed(w), Size::Fixed(h))
                .clip()
                .child(theme_preview_side(true, half, h))
                .child(theme_preview_side(false, w - half, h))
        }
    }
}

fn theme_card(state: &State, mode: usize, label: &str, card_w: f32, selected: bool) -> El {
    const CARD_H: f32 = 76.0;
    let key = format!(
        "onboarding.theme.{}",
        match mode {
            1 => "dark",
            2 => "light",
            _ => "system",
        }
    );
    let hovered = is_hovered(state, &key);
    let inner_w = card_w - 10.0;
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(if selected {
            fg_u8(ALPHA_SOFT)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(selected)
                .size(Size::Fixed(card_w), Size::Fixed(CARD_H))
                .padding(Edges::all(5.0))
                .border(
                    if selected {
                        t().ring
                    } else if hovered {
                        fg_u8(ALPHA_HOVER * 2)
                    } else {
                        crate::view::theme::divider()
                    },
                    if selected { 2.0 } else { 1.0 },
                )
                .radius(RADIUS_SM)
                .child(
                    col()
                        .size(Size::Fixed(inner_w), Size::Fixed(CARD_H - 10.0))
                        .gap(4.0)
                        .child(theme_preview(mode, inner_w, 40.0))
                        .child(
                            row()
                                .size(Size::Grow(1.0), Size::Fixed(18.0))
                                .padding(Edges::xy(3.0, 0.0))
                                .align(Align::Center)
                                .gap(4.0)
                                .child(
                                    El::text(
                                        fit_text(label, FS_SMALL, inner_w - 24.0, selected),
                                        FS_SMALL,
                                        if selected { fg_text() } else { muted() },
                                    )
                                    .medium()
                                    .fit_content()
                                    .height(Size::Fixed(16.0)),
                                )
                                .child(spacer_grow())
                                .then_if(selected, |line| {
                                    line.child(El::icon(
                                        icons::svg(AppIcon::CircleCheck),
                                        ICON_MD,
                                        t().primary,
                                    ))
                                }),
                        ),
                ),
            move |s: &mut State| s.onboarding_set_theme(mode),
        )
}

/// Appearance: System / Dark / Light preview cards in two columns, then the change-later note.
pub(in crate::view) fn theme_body(state: &State, width: f32) -> El {
    let mode = state.onboarding_theme();
    let system = tr("sidebar_home.onboarding.theme.system");
    let dark = tr("sidebar_home.onboarding.theme.dark");
    let light = tr("sidebar_home.onboarding.theme.light");
    let gap = ROW_GAP;
    let card_w = ((width - gap) / 2.0).floor();
    let card_gap = width - card_w * 2.0;
    let hint = tr(match mode {
        0 => "sidebar_home.onboarding.theme.hint_system",
        1 => "sidebar_home.onboarding.theme.hint_dark",
        _ => "sidebar_home.onboarding.theme.hint_light",
    });
    let row1 = row()
        .size(Size::Fixed(width), Size::Fixed(76.0))
        .gap(card_gap)
        .child(theme_card(state, 0, &system, card_w, mode == 0))
        .child(theme_card(state, 1, &dark, card_w, mode == 1));
    col()
        .size(Size::Fixed(width), Size::Auto)
        .gap(ROW_GAP)
        .child(row1)
        .child(theme_card(state, 2, &light, card_w, mode == 2))
        .child(fixed_label(&hint, FS_CAPTION, muted(), 16.0))
        .child(fixed_label(
            &fit_text(
                &tr("sidebar_home.onboarding.theme.change_later"),
                FS_CAPTION,
                width,
                false,
            ),
            FS_CAPTION,
            dim(),
            16.0,
        ))
}

/// A settings line: title and description on the left, a switch on the right.
fn switch_row(
    state: &State,
    key: &str,
    title: &str,
    desc: &str,
    on: bool,
    width: f32,
    action: fn(&mut State, bool),
) -> El {
    let text_w = (width - 36.0 - 10.0 * 2.0 - 8.0).max(60.0);
    row()
        .key(format!("{key}.row"))
        .size(Size::Fixed(width), Size::Fixed(44.0))
        .border(crate::view::theme::divider(), 1.0)
        .radius(RADIUS_SM)
        .padding(Edges::xy(10.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .justify(Justify::Center)
                .gap(1.0)
                .child(fixed_label_medium(
                    &fit_text(title, FS_SMALL, text_w, true),
                    FS_SMALL,
                    fg_text(),
                    16.0,
                ))
                .child(fixed_label(
                    &fit_text(desc, FS_CAPTION, text_w, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
        )
        .child(switch_control(state, key, title, on, action))
}

/// Notifications: the desktop switch, the sound switch and a test button.
pub(in crate::view) fn notifications_body(state: &State, width: f32) -> El {
    let status = state.notification_status();
    let mut body = col()
        .size(Size::Fixed(width), Size::Auto)
        .gap(ROW_GAP)
        .child(switch_row(
            state,
            "onboarding.notifications.desktop",
            &tr("sidebar_home.onboarding.notifications.desktop"),
            &tr("sidebar_home.onboarding.notifications.desktop_desc"),
            status.enabled,
            width,
            |s: &mut State, on: bool| s.onboarding_set_notifications(on),
        ))
        .child(switch_row(
            state,
            "onboarding.notifications.sound",
            &tr("sidebar_home.onboarding.notifications.sound"),
            &tr("sidebar_home.onboarding.notifications.sound_desc"),
            status.sound_enabled,
            width,
            |s: &mut State, on: bool| s.set_notify_sound(on),
        ))
        .child(text_button(
            state,
            "onboarding.notifications.test",
            &tr("sidebar_home.onboarding.notifications.test"),
            |s: &mut State| s.onboarding_send_test_notification(),
        ));
    if !status.desktop_supported {
        let note = tr("sidebar_home.onboarding.notifications.unsupported");
        for line in wrap_to_width(&note, FS_CAPTION, width, false)
            .into_iter()
            .take(2)
        {
            body = body.child(fixed_label(&line, FS_CAPTION, yellow(), 16.0));
        }
    }
    body
}

/// A secondary button sized to its label.
fn text_button(state: &State, key: &str, label: &str, press: impl Fn(&mut State) + 'static) -> El {
    let hovered = is_hovered(state, key);
    let text_w = text_width_px(label, FS_SMALL, true);
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(text_w.ceil() + 24.0), Size::Fixed(CELL_H))
                .border(crate::view::theme::divider(), 1.0)
                .radius(RADIUS_MD)
                .center()
                .child(fixed_label_medium(label, FS_SMALL, fg_text(), 16.0)),
            press,
        )
}

fn tool_row(
    title: &str,
    desc: &str,
    found: bool,
    ok_label: &str,
    bad_label: &str,
    width: f32,
) -> El {
    let (icon, tone, status) = if found {
        (AppIcon::Check, green(), ok_label)
    } else {
        (AppIcon::CircleAlert, yellow(), bad_label)
    };
    let status_w = text_width_px(status, FS_CAPTION, false).ceil() + 1.0;
    let text_w = (width - 14.0 - 8.0 * 2.0 - status_w - 10.0 * 2.0).max(60.0);
    row()
        .size(Size::Fixed(width), Size::Fixed(42.0))
        .border(crate::view::theme::divider(), 1.0)
        .radius(RADIUS_SM)
        .padding(Edges::xy(10.0, 4.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(icon), ICON_MD, tone))
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(34.0))
                .justify(Justify::Center)
                .gap(1.0)
                .child(fixed_label_medium(
                    &fit_text(title, FS_SMALL, text_w, true),
                    FS_SMALL,
                    fg_text(),
                    16.0,
                ))
                .child(fixed_label(
                    &fit_text(desc, FS_CAPTION, text_w, false),
                    FS_CAPTION,
                    muted(),
                    16.0,
                )),
        )
        .child(fixed_label(status, FS_CAPTION, tone, 16.0))
}

/// Integrations: what the probe found for git, the GitHub CLI and Linear.
pub(in crate::view) fn integrations_body(state: &State, width: f32) -> El {
    let onboarding = state.onboarding();
    let installed = tr("sidebar_home.onboarding.integrations.installed");
    let not_found = tr("sidebar_home.onboarding.integrations.not_found");
    let connected = tr("sidebar_home.onboarding.integrations.connected");
    let not_connected = tr("sidebar_home.onboarding.integrations.not_connected");
    let buttons = row()
        .size(Size::Fixed(width), Size::Fixed(CELL_H))
        .gap(8.0)
        .child(text_button(
            state,
            "onboarding.integrations.recheck",
            &tr("sidebar_home.onboarding.integrations.recheck"),
            |s: &mut State| s.onboarding_probe_integrations(),
        ))
        .child(text_button(
            state,
            "onboarding.integrations.settings",
            &tr("sidebar_home.onboarding.integrations.open_settings"),
            |s: &mut State| s.onboarding_open_integrations(),
        ));
    col()
        .size(Size::Fixed(width), Size::Auto)
        .gap(4.0)
        .child(tool_row(
            &tr("sidebar_home.onboarding.integrations.git"),
            &tr("sidebar_home.onboarding.integrations.git_desc"),
            onboarding.has_git(),
            &installed,
            &not_found,
            width,
        ))
        .child(tool_row(
            &tr("sidebar_home.onboarding.integrations.github"),
            &tr("sidebar_home.onboarding.integrations.github_desc"),
            onboarding.has_github_cli(),
            &installed,
            &not_found,
            width,
        ))
        .child(tool_row(
            &tr("sidebar_home.onboarding.integrations.linear"),
            &tr("sidebar_home.onboarding.integrations.linear_desc"),
            onboarding.has_linear(),
            &connected,
            &not_connected,
            width,
        ))
        .child(row().size(Size::Fixed(width), Size::Fixed(4.0)))
        .child(buttons)
}

/// Chat or terminal: two cards for where new agents open.
pub(in crate::view) fn agent_surface_body(state: &State, width: f32) -> El {
    let current = state.pane_prefs().agent_default_surface;
    let cards = [
        (
            AgentSurface::Chat,
            "onboarding.surface.chat",
            tr("sidebar_home.onboarding.agent_surface.chat_label"),
            tr("sidebar_home.onboarding.agent_surface.chat_desc"),
            Some(tr("sidebar_home.onboarding.agent_surface.recommended")),
        ),
        (
            AgentSurface::Terminal,
            "onboarding.surface.terminal",
            tr("sidebar_home.onboarding.agent_surface.terminal_label"),
            tr("sidebar_home.onboarding.agent_surface.terminal_desc"),
            None,
        ),
    ];
    let mut body = col().size(Size::Fixed(width), Size::Auto).gap(ROW_GAP);
    for (surface, key, title, desc, chip) in cards {
        let selected = current == surface;
        let text_w = (width - 20.0 - 12.0 - 8.0).max(60.0);
        let lines: Vec<String> = wrap_to_width(&desc, FS_CAPTION, text_w, false)
            .into_iter()
            .take(2)
            .collect();
        let height = 8.0 + 16.0 + 1.0 + 16.0 * lines.len() as f32 + 8.0;
        let mut head = row()
            .size(Size::Fixed(text_w), Size::Fixed(16.0))
            .gap(6.0)
            .align(Align::Center)
            .child(fixed_label_medium(&title, FS_SMALL, fg_text(), 16.0));
        if let Some(chip) = chip {
            head = head.child(fixed_label(&chip, FS_CAPTION, green(), 16.0));
        }
        let mut text = col()
            .size(Size::Grow(1.0), Size::Fixed(height - 16.0))
            .justify(Justify::Center)
            .gap(1.0)
            .child(head);
        for line in lines {
            text = text.child(fixed_label(&line, FS_CAPTION, muted(), 16.0));
        }
        body = body.child(
            choice_shell(state, key, &title, selected, width, height)
                .padding(Edges::xy(10.0, 8.0))
                .gap(8.0)
                .align(Align::Center)
                .on_press(move |s: &mut State| s.onboarding_set_surface(surface))
                .child(text)
                .child(radio_dot(selected)),
        );
    }
    body.child(fixed_label(
        &fit_text(
            &tr("sidebar_home.onboarding.agent_surface.note"),
            FS_CAPTION,
            width,
            false,
        ),
        FS_CAPTION,
        dim(),
        16.0,
    ))
}
