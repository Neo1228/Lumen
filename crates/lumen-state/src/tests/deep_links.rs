//! Routed `lumen://` links: each route lands on the page or item it names and never acts
//! without the person confirming there.

use lumen_companion::cli_queue::CliRequest;

use super::support::*;
use crate::*;

#[test]
fn settings_links_open_the_named_pane() {
    let (mut state, _dir) = fresh_state("deep-settings");
    state.open_deep_link("lumen://settings/plugins");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Plugins);
    state.open_deep_link("lumen://settings/nothing-here");
    assert!(
        state.status.text().contains("nothing-here"),
        "{}",
        state.status.text()
    );
}

#[test]
fn plugin_links_fill_the_search_and_never_install() {
    let (mut state, _dir) = fresh_state("deep-plugin");
    state.open_deep_link("lumen://plugins/acme.tool?catalog=https%3A%2F%2Fcatalog.test%2Fa.git");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Plugins);
    assert_eq!(
        state.settings_ui().text(SettingsField::PluginSearch),
        "acme.tool"
    );
    assert_eq!(
        state.settings_ui().text(SettingsField::PluginSource),
        "https://catalog.test/a.git"
    );
    assert!(!state.plugin_is_installed("acme.tool"));
}

#[test]
fn bot_links_select_the_bot_and_its_numbered_item() {
    let (mut state, _dir) = fresh_state("deep-bot");
    let id = state.bots_create("").expect("bot");
    for title in ["one", "two"] {
        state.settings_set_text(SettingsField::BotItemAdd, title);
        state.bots_add_item();
    }
    let items = state.bots_items();
    state.open_deep_link(&format!("lumen://bot/{id}?botItem=2"));
    assert_eq!(state.bots_selected().map(|bot| bot.id.clone()), Some(id));
    assert_eq!(state.bots_selected_item(), Some(items[1].id.clone()));
    state.open_deep_link("lumen://bot/missing-bot");
    assert!(state.bots_selected().is_none());
    assert!(
        state.status.text().contains("No bot"),
        "{}",
        state.status.text()
    );
}

#[test]
fn share_connector_and_access_links_open_their_pages() {
    let (mut state, _dir) = fresh_state("deep-pages");
    state.open_deep_link("lumen://skills/share/abc");
    assert_eq!(state.page(), Some(PageKind::Skills));
    state.open_deep_link("lumen://github/link?t=tok");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Integrations);
    assert!(
        state.status.text().contains("GitHub"),
        "{}",
        state.status.text()
    );
    state.open_deep_link("lumen://bot/access-request?t=tok");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Bots);
}

#[test]
fn malformed_links_leave_a_message_and_the_queue_routes_valid_ones() {
    let (mut state, _dir) = fresh_state("deep-queue");
    state.open_deep_link("lumen://bot/../etc");
    assert!(!state.status.text().is_empty());
    state.apply_cli_request(CliRequest::OpenLink {
        url: "lumen://settings/agent".into(),
    });
    assert_eq!(state.settings_ui().pane(), SettingsPane::Agent);
    let reply = state.ipc_dispatch(
        "open.link",
        &serde_json::json!({ "url": "lumen://settings/mcp" }),
    );
    assert!(reply.is_ok());
    assert_eq!(state.settings_ui().pane(), SettingsPane::Mcp);
    assert!(
        state
            .ipc_dispatch(
                "open.link",
                &serde_json::json!({ "url": "lumen://open?path=1" })
            )
            .is_err()
    );
}
