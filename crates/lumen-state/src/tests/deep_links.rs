//! Routed `lumen://` links: each route lands on the page or item it names and never acts
//! without the person confirming there.

use lumen_companion::cli_queue::CliRequest;

use super::support::*;
use crate::status::StatusMessage;
use crate::*;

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

#[test]
fn share_and_token_links_only_open_the_page_that_finishes_them() {
    let (mut state, _dir) = fresh_state("deep-token");
    state.open_deep_link("lumen://github/link?t=abc123");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Integrations);
    assert!(state.status.text().contains("GitHub"));
    for url in [
        "lumen://skills/share/abc",
        "lumen://bots/share/abc",
        "lumen://bot/access-request?t=abc123",
    ] {
        state.status = StatusMessage::info("");
        state.open_deep_link(url);
        assert!(!state.status.text().is_empty(), "{url}");
    }
}
