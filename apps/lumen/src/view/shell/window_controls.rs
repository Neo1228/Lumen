//! Window controls drawn by the app: caption buttons off macOS, traffic lights on macOS.

use crate::icons::{self, AppIcon};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::ICON_SM;
use crate::view::theme::{TOPBAR_H, fg_text, muted};
use crate::view::widgets::is_hovered;
use crate::view::theme::{SPACE_MD};
use crate::view::theme::ICON_MD;

/// Window command button geometry shared by the three custom window controls.
const BUTTON_W: f32 = 46.0;

fn window_control(
    state: &State,
    key: &'static str,
    label: &str,
    icon: AppIcon,
    icon_size: f32,
    command: lumen_framework::WindowCommand,
    (hover_fill, hover_icon): (Color, Color),
) -> El {
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, label.to_owned()).build(
        row()
            .size(Size::Fixed(BUTTON_W), Size::Fixed(TOPBAR_H))
            .center()
            .then_if(hovered, |row_el| row_el.fill(hover_fill))
            .child(El::icon(
                icons::svg(icon),
                icon_size,
                if hovered { hover_icon } else { muted() },
            )),
        move |s: &mut State| s.request_window_command(command),
    )
}

/// Minimize / maximize / close buttons pinned to the top-right (non-macOS chrome).
pub(in crate::view) fn window_controls(state: &State, width: f32) -> El {
    let controls_w = BUTTON_W * 3.0;
    // Hover is the accent fill with the foreground glyph; close is the system red with a white
    // glyph.
    let neutral = t().selected;
    row()
        .size(Size::Fixed(controls_w), Size::Fixed(TOPBAR_H))
        .absolute(width - controls_w, 0.0)
        .align(Align::Center)
        .child(window_control(
            state,
            "window.minimize",
            &tr("shell.window.minimize"),
            AppIcon::Minus,
            ICON_MD,
            lumen_framework::WindowCommand::Minimize,
            (neutral, fg_text()),
        ))
        .child(window_control(
            state,
            "window.maximize",
            &tr("shell.window.maximize"),
            AppIcon::Maximize,
            ICON_SM,
            lumen_framework::WindowCommand::ToggleMaximize,
            (neutral, fg_text()),
        ))
        .child(window_control(
            state,
            "window.close",
            &tr("shell.window.close"),
            AppIcon::Close,
            ICON_MD,
            lumen_framework::WindowCommand::Close,
            (Color::rgb(0xc4, 0x2b, 0x1c), Color::rgb(255, 255, 255)),
        ))
}

/// Traffic lights: 12px circles whose
/// centres sit 18px below the top, the first at x=16; macOS spaces the buttons 8px apart.
const LIGHT_D: f32 = 12.0;
const LIGHT_GAP: f32 = SPACE_MD;
const LIGHT_X: f32 = 16.0;
/// Vertical centre of the traffic lights: the menu bar row when it is shown, else the header row.
fn light_y(state: &State) -> f32 {
    let menu_h = crate::view::app_menu::menu_bar_height(state);
    if menu_h > 0.0 {
        (menu_h - LIGHT_D) / 2.0
    } else {
        (crate::theme_tokens::APP_HEADER_H - LIGHT_D) / 2.0
    }
}

/// One traffic light: the coloured disc, with its glyph while the group is hovered.
fn traffic_light(
    state: &State,
    key: &'static str,
    label: &str,
    fill: Color,
    glyph: (AppIcon, Color),
    group_hovered: bool,
    command: lumen_framework::WindowCommand,
) -> El {
    let hovered = is_hovered(state, key);
    // Pressed/hovered buttons darken a touch, as the system ones do.
    let fill = if hovered {
        crate::theme_tokens::mix(Color::rgb(0, 0, 0), fill, 12.0)
    } else {
        fill
    };
    let mut light = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(fill)
        .build(
            row()
                .size(Size::Fixed(LIGHT_D), Size::Fixed(LIGHT_D))
                .border(Color::rgba(0, 0, 0, 36), 1.0)
                .radius(LIGHT_D / 2.0)
                .center(),
            move |s: &mut State| s.request_window_command(command),
        );
    if group_hovered {
        light = light.child(El::icon(icons::svg(glyph.0), ICON_SM, glyph.1));
    }
    light
}

/// macOS close / minimise / zoom discs at the traffic-light position, drawn by the app because
/// the window is titlebar-less (`AppSpec::custom_titlebar`). Green toggles fullscreen.
pub(in crate::view) fn traffic_lights(state: &State) -> El {
    let keys = ["window.close", "window.minimize", "window.maximize"];
    let group_hovered = keys.iter().any(|key| is_hovered(state, key));
    let width = LIGHT_D * 3.0 + LIGHT_GAP * 2.0;
    row()
        .size(Size::Fixed(width), Size::Fixed(LIGHT_D))
        .absolute(LIGHT_X, light_y(state))
        .gap(LIGHT_GAP)
        .align(Align::Center)
        .child(traffic_light(
            state,
            "window.close",
            &tr("shell.window.close"),
            Color::rgb(0xff, 0x5f, 0x57),
            (AppIcon::Close, Color::rgb(0x4c, 0x00, 0x02)),
            group_hovered,
            lumen_framework::WindowCommand::Close,
        ))
        .child(traffic_light(
            state,
            "window.minimize",
            &tr("shell.window.minimize"),
            Color::rgb(0xfe, 0xbc, 0x2e),
            (AppIcon::Minus, Color::rgb(0x99, 0x57, 0x00)),
            group_hovered,
            lumen_framework::WindowCommand::Minimize,
        ))
        .child(traffic_light(
            state,
            "window.maximize",
            &tr("shell.window.fullscreen"),
            Color::rgb(0x28, 0xc8, 0x40),
            (AppIcon::Plus, Color::rgb(0x00, 0x64, 0x10)),
            group_hovered,
            lumen_framework::WindowCommand::ToggleFullscreen,
        ))
}
