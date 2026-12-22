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
fn who_can_ask_page_adds_and_removes_people_and_greys_out_empty_adds() {
    use crate::state::BotPage;
    use crate::state::bots::ConnectorKind;
    let (_dir, mut state) = bots_state("bots_view_who");
    state.bots_create("").expect("bot");
    state.bots_toggle_connector_form(ConnectorKind::Telegram);
    state.settings_focus_field(SettingsField::BotTokenA);
    state.handle_key(lumen_framework::KeyInput::Text("1:abc".into()));
    state.bots_save_connector(ConnectorKind::Telegram);
    state.bots_go(BotPage::WhoCanAsk(ConnectorKind::Telegram));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(
        !is_pressable(&runtime, "settings.bots.who.person.add"),
        "an empty add field greys the button out"
    );
    runtime
        .state_mut()
        .settings_focus_field(SettingsField::BotUsers);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("42".into()));
    runtime.frame(0.0);
    assert!(is_pressable(&runtime, "settings.bots.who.person.add"));
    click(&mut runtime, "settings.bots.who.person.add");
    let users = |runtime: &Runtime<State>| {
        runtime
            .state()
            .bots_selected()
            .and_then(|bot| bot.connector(ConnectorKind::Telegram))
            .map(|config| config.allowed_users.clone())
            .unwrap_or_default()
    };
    assert_eq!(users(&runtime), vec!["42".to_owned()]);
    assert!(
        runtime
            .tree_text()
            .contains("key=settings.bots.who.person.remove.0")
    );
    click(&mut runtime, "settings.bots.who.person.remove.0");
    assert!(users(&runtime).is_empty());
    assert_keys_unique(&runtime);
    click(&mut runtime, "settings.bots.page.back");
    assert_eq!(runtime.state().bots_page(), &BotPage::Overview);
}

#[test]
fn the_item_pane_saves_comments_and_removing_needs_two_presses() {
    let (_dir, mut state) = bots_state("bots_view_item");
    state.bots_create("").expect("bot");
    state.settings_focus_field(SettingsField::BotItemAdd);
    state.handle_key(lumen_framework::KeyInput::Text("Review PR".into()));
    state.bots_add_item();
    let id = state.bots_items().remove(0).id;
    state.bots_select_item(Some(&id));
    let mut runtime = runtime_for(state, (1512.0, 3200.0));
    assert!(!is_pressable(&runtime, "settings.bots.item.comment.add"));
    runtime
        .state_mut()
        .settings_focus_field(SettingsField::BotItemComment);
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Text("ship it".into()));
    runtime.frame(0.0);
    assert!(is_pressable(&runtime, "settings.bots.item.comment.add"));
    // The buttons sit far below the fold of the scrolling pane, so press through the state.
    runtime.state_mut().bots_add_item_comment();
    assert_eq!(
        runtime
            .state()
            .bots_open_item()
            .expect("item")
            .comments
            .len(),
        1
    );
    runtime.frame(0.0);
    assert_keys_unique(&runtime);
    runtime.state_mut().bots_remove_item(&id);
    assert!(
        runtime.state().bots_open_item().is_some(),
        "first press arms"
    );
    runtime.state_mut().bots_remove_item(&id);
    assert!(runtime.state().bots_items().is_empty());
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
