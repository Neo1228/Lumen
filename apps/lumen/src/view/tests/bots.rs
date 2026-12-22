//! Bots in the view: the sidebar section, the Bots pane, the templates dialog flow and the
//! per-bot page, driven through real pointer events.

use super::*;
use crate::state::SettingsField;

fn bots_state(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.join("data"));
    (dir, state)
}

fn assert_keys_unique(runtime: &Runtime<State>) {
    let mut seen = std::collections::HashSet::new();
    for token in runtime.tree_text().split_whitespace() {
        if let Some(key) = token.strip_prefix("key=") {
            assert!(seen.insert(key.to_owned()), "duplicate key {key}");
        }
    }
}

#[test]
fn templates_dialog_flow_creates_a_bot_and_the_sidebar_lists_it() {
    let (_dir, mut state) = bots_state("bots_view_flow");
    state.bots_open_templates();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(
        text.contains("key=bots.templates.dialog") && text.contains("key=bots.templates.scrim")
    );
    assert!(
        text.contains("key=bots.templates.row.pr-review")
            && text.contains("key=bots.templates.cat.coding")
    );
    assert_keys_unique(&runtime);
    click(&mut runtime, "bots.templates.cat.ops");
    let ops = runtime.tree_text().to_owned();
    assert!(
        ops.contains("key=bots.templates.row.incident-notes")
            && !ops.contains("key=bots.templates.row.pr-review")
    );
    click(&mut runtime, "bots.templates.cat.all");
    click(&mut runtime, "bots.templates.row.release-notes");
    assert_eq!(
        runtime.state().bots_templates().selected,
        Some("release-notes")
    );
    click(&mut runtime, "bots.templates.use_selected");
    assert!(!runtime.state().bots_templates().open);
    assert_eq!(runtime.state().bots_list().len(), 1);
    let id = runtime.state().bots_list()[0].id.clone();
    // The bot's page is open in Settings with its name field and sections.
    let page = runtime.tree_text().to_owned();
    assert!(page.contains("settings.field.bot-name"), "{page}");
    assert!(page.contains(&format!("key=settings.nav.bot.{id}")));
    assert_keys_unique(&runtime);
}

#[test]
fn the_bot_page_edits_through_its_controls() {
    let (_dir, mut state) = bots_state("bots_view_page");
    state.bots_create("").expect("bot");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "settings.bots.overview.pause");
    assert!(runtime.state().bots_selected().expect("bot").paused);
    runtime.state_mut().bots_set_paused(false);
    runtime.frame(0.0);
    assert!(is_pressable(&runtime, "settings.bots.connector.telegram"));
    runtime
        .state_mut()
        .bots_toggle_connector_form(crate::state::bots::ConnectorKind::Telegram);
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(
        text.contains("settings.field.bot-token-a") && text.contains("settings.field.bot-users"),
        "{text}"
    );
    // Typing reaches the focused token field; nothing is saved, so no connector starts.
    for (field, text) in [
        (SettingsField::BotTokenA, "1:abc"),
        (SettingsField::BotUsers, "42"),
    ] {
        runtime.state_mut().settings_focus_field(field);
        runtime
            .state_mut()
            .handle_key(lumen_framework::KeyInput::Text(text.into()));
    }
    runtime.frame(0.0);
    assert!(is_pressable(&runtime, "settings.bots.connector.save"));
    click(&mut runtime, "settings.bots.back");
    assert!(runtime.state().bots_selected().is_none());
}
