//! The terminal-first policy card and the keybindings file actions.

use super::*;
use crate::theme_tokens::HAIRLINE;
use crate::view::theme::{FS_EMPHASIS, over};

pub(super) fn fixed_h(el: &El) -> f32 {
    match el.style.height {
        Size::Fixed(h) => h,
        _ => 0.0,
    }
}

pub(super) fn fixed_w(el: &El) -> f32 {
    match el.style.width {
        Size::Fixed(w) => w,
        _ => 0.0,
    }
}

// ---- heading, file actions, banners ------------------------------------------------------

pub(super) fn button_w(label: &str) -> f32 {
    (text_width_px(label, FS_EMPHASIS, true) + 32.0)
        .ceil()
        .max(56.0)
}

/// The shortcut-priority card at the top: who handles a chord both the app and a terminal use.
pub(super) fn policy_card(state: &State, outer_w: f32, kp: &str) -> El {
    let content_w = outer_w - 42.0;
    let cols = SettingsCols {
        stacked: content_w < 214.0 + 12.0 + 8.0 + 180.0,
        content_w,
        small: true,
    };
    let policy = state
        .settings_ui()
        .workflow()
        .terminal_shortcut_policy
        .as_str();
    let options = [
        (
            "settings_b.shortcuts.lumen_first",
            "settings.shortcuts.policy.lumen",
            policy == "app-first",
            "app-first",
        ),
        (
            "settings_b.shortcuts.terminal_first",
            "settings.shortcuts.policy.terminal",
            policy == "terminal-first",
            "terminal-first",
        ),
    ];
    let policy_row = settings_select_row(
        state,
        cols,
        "settings_b.shortcuts.terminal_shortcuts",
        "settings_b.shortcuts.terminal_shortcuts_desc",
        &options,
        "terminal_shortcut_policy",
        kp,
        State::settings_set_terminal_shortcut_policy,
    );
    let inner_h = match policy_row.style.height {
        Size::Fixed(h) => h,
        _ => 56.0,
    };
    row()
        .size(Size::Fixed(outer_w), Size::Fixed(inner_h + 2.0))
        .fill(t().surface_raised)
        .border(over(t().border, t().surface_raised), 1.0)
        .radius(CARD_RADIUS_PX)
        .padding(Edges::xy(CARD_PAD_X_PX, HAIRLINE))
        .child(policy_row)
}

pub(super) fn file_actions(state: &State, kp: &str) -> (El, f32) {
    let id = "shortcut_file_actions";
    let title = tr("settings_b.shortcuts.file_actions");
    let width = (text_width_px(&title, FS_EMPHASIS, true) + 48.0)
        .ceil()
        .max(120.0);
    let open = state.settings_ui().open_select() == Some(id);
    let trigger = select::button(
        state,
        &select::trigger_key(kp, id),
        &title,
        &title,
        width,
        open,
    )
    .on_press(move |s: &mut State| s.settings_toggle_select(id));
    if open {
        let entries = vec![
            Entry {
                label: tr("settings.reload_shortcuts_from_file"),
                key: format!("{kp}settings.shortcuts.menu.reload"),
                selected: false,
                action: Arc::new(|s: &mut State| s.reload_shortcuts()),
            },
            Entry {
                label: tr("settings.export_keybindings_to_file"),
                key: format!("{kp}settings.shortcuts.menu.export"),
                selected: false,
                action: Arc::new(|s: &mut State| s.export_shortcuts()),
            },
            Entry {
                label: tr("settings.reset_all_shortcuts_to_defaults"),
                key: format!("{kp}settings.shortcuts.menu.reset"),
                selected: false,
                action: Arc::new(|s: &mut State| s.ask_reset_all_shortcuts()),
            },
        ];
        select::open_panel(state, kp, id, &title, width, entries);
    }
    (trigger, width)
}
