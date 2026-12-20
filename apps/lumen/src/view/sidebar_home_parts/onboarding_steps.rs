//! Bodies of the first-run steps that pick settings: language, appearance, notifications,
//! integrations and chat-or-terminal. The card chrome (stepper, title, footer) stays in
//! `view/onboarding.rs`.

use crate::icons::{self, AppIcon};
use crate::state::{AgentSurface, Lang};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_CAPTION, FS_SMALL, RADIUS_MD, RADIUS_SM, dim, fg_text, green,
    muted, yellow,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, is_hovered, segment_group, switch_control,
};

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
    row()
        .button(key, label.to_owned())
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
        .radius(6.0)
        .border(if selected { t().primary } else { fg_u8(70) }, 1.5)
        .center()
        .then_if(selected, |dot| {
            dot.child(
                row()
                    .size(Size::Fixed(5.0), Size::Fixed(5.0))
                    .radius(2.5)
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
                    12.0,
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

/// Appearance: System / Dark / Light, then the colour theme with previous and next buttons.
pub(in crate::view) fn theme_body(state: &State, width: f32) -> El {
    let mode = state.onboarding_theme();
    let system = tr("sidebar_home.onboarding.theme.system");
    let dark = tr("sidebar_home.onboarding.theme.dark");
    let light = tr("sidebar_home.onboarding.theme.light");
    let options: [(&str, &str, bool, usize); 3] = [
        (&system, "system", mode == 0, 0),
        (&dark, "dark", mode == 1, 1),
        (&light, "light", mode == 2, 2),
    ];
    let hint = tr(match mode {
        0 => "sidebar_home.onboarding.theme.hint_system",
        1 => "sidebar_home.onboarding.theme.hint_dark",
        _ => "sidebar_home.onboarding.theme.hint_light",
    });
    let group = segment_group(
        state,
        &tr("sidebar_home.onboarding.theme.mode_label"),
        &options,
        width,
        "onboarding.theme.",
        false,
        |s: &mut State, choice: usize| s.onboarding_set_theme(choice),
    );
    let theme_name = if state.active_theme().is_some() {
        state.active_theme_label()
    } else if state.base_theme_dark() {
        dark.clone()
    } else {
        light.clone()
    };
    let name = fit_text(
        &theme_name,
        FS_SMALL,
        (width - 32.0 * 2.0 - 120.0).max(40.0),
        true,
    );
    let label = tr("sidebar_home.onboarding.theme.color_theme");
    let arrow = |key: &str, text: String, icon: AppIcon, delta: i32| -> El {
        let hovered = is_hovered(state, key);
        row()
            .button(key, text)
            .size(Size::Fixed(CELL_H), Size::Fixed(CELL_H))
            .radius(RADIUS_MD)
            .fill(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .center()
            .on_press(move |s: &mut State| s.step_colour_theme(delta))
            .child(El::icon(
                icons::svg(icon),
                14.0,
                if hovered { fg_text() } else { muted() },
            ))
    };
    let theme_row = row()
        .size(Size::Fixed(width), Size::Fixed(CELL_H))
        .gap(4.0)
        .align(Align::Center)
        .child(fixed_label_medium(&label, FS_SMALL, muted(), 16.0))
        .child(spacer_grow())
        .child(arrow(
            "onboarding.theme.prev",
            tr("sidebar_home.onboarding.theme.previous"),
            AppIcon::ChevronLeft,
            -1,
        ))
        .child(
            row()
                .size(
                    Size::Fixed(text_width_px(&name, FS_SMALL, true) + 8.0),
                    Size::Fixed(CELL_H),
                )
                .center()
                .child(fixed_label_medium(&name, FS_SMALL, fg_text(), 16.0)),
        )
        .child(arrow(
            "onboarding.theme.next",
            tr("sidebar_home.onboarding.theme.next"),
            AppIcon::ChevronRight,
            1,
        ));
    col()
        .size(Size::Fixed(width), Size::Auto)
        .gap(ROW_GAP)
        .child(group)
        .child(fixed_label(&hint, FS_CAPTION, muted(), 16.0))
        .child(theme_row)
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
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(text_w.ceil() + 24.0), Size::Fixed(CELL_H))
        .border(crate::view::theme::divider(), 1.0)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .radius(RADIUS_MD)
        .center()
        .on_press(press)
        .child(fixed_label_medium(label, FS_SMALL, fg_text(), 16.0))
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
        .child(El::icon(icons::svg(icon), 14.0, tone))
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
