//! Browser pane: how the address bar searches, the home page and the browser's stored data.

use crate::state::{BrowserClearKind, SearchEngine, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_select_row,
};

pub(super) fn browser_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 130.0).max(80.0)
    } else {
        214.0 + 40.0
    };
    let engine = state.browser_search_engine();
    let keys: Vec<String> = SearchEngine::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.browser.engine.{index}"))
        .collect();
    let options: Vec<(&str, &str, bool, SearchEngine)> = SearchEngine::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                keys[index].as_str(),
                engine == *choice,
                *choice,
            )
        })
        .collect();
    vec![
        settings_group_marker("Address bar"),
        anchored(
            state,
            kp,
            "search-engine",
            settings_select_row(
                state,
                small,
                "Search engine",
                "Text typed in the address bar that is not a web address is searched with this engine.",
                &options,
                "browser_engine",
                kp,
                State::settings_set_search_engine,
            ),
        ),
        anchored(
            state,
            kp,
            "browser-home",
            settings_action_row(
                cols,
                "Home page",
                "Opened when the browser starts. Empty starts on a blank page.",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::BrowserHome,
                        "https://docs.rs",
                        field_w,
                    ),
                    action_button(state, kp, "browser.home.save", "Save", |s| {
                        s.settings_save_browser_home();
                    }),
                    action_button(state, kp, "browser.home.open", "Open", |s| {
                        s.settings_open_browser_home();
                    }),
                ],
            ),
        ),
        settings_group_marker("Stored data"),
        anchored(
            state,
            kp,
            "browser-clear",
            settings_action_row(
                cols,
                "Clear browsing data",
                "Removes cookies, cache or site storage from the browser Lumen drives.",
                vec![
                    action_button(state, kp, "browser.clear.cookies", "Cookies", |s| {
                        s.browser_clear_data(BrowserClearKind::Cookies);
                    }),
                    action_button(state, kp, "browser.clear.cache", "Cache", |s| {
                        s.browser_clear_data(BrowserClearKind::Cache);
                    }),
                    action_button(state, kp, "browser.clear.all", "Everything", |s| {
                        s.browser_clear_data(BrowserClearKind::All);
                    }),
                ],
            ),
        ),
    ]
}
