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
fn the_sidebar_has_no_bots_section_until_a_bot_exists() {
    let (_dir, state) = bots_state("bots_view_sidebar_empty");
    let runtime = runtime_for(state, (1512.0, 948.0));
    assert!(!runtime.tree_text().contains("key=sidebar.bots"));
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
fn the_sidebar_row_opens_the_bot_and_new_bot_opens_the_dialog() {
    let (_dir, mut state) = bots_state("bots_view_sidebar");
    state.bots_create("").expect("bot");
    state.settings_back();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let id = runtime.state().bots_list()[0].id.clone();
    assert!(
        runtime
            .tree_text()
            .contains(&format!("key=sidebar.bot.{id}"))
    );
    assert!(runtime.tree_text().contains("key=sidebar.bots.new"));
    click(&mut runtime, "sidebar.bots.new");
    assert!(runtime.state().bots_templates().open);
    runtime.state_mut().bots_close_templates();
    runtime.frame(0.0);
    click(&mut runtime, &format!("sidebar.bot.{id}"));
    assert!(runtime.tree_text().contains("settings.field.bot-name"));
    assert_eq!(
        runtime.state().bots_selected().map(|b| b.id.clone()),
        Some(id)
    );
}

#[test]
fn the_bot_page_edits_through_its_controls() {
    let (_dir, mut state) = bots_state("bots_view_page");
    state.bots_create("").expect("bot");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "settings.bots.paused");
    assert!(runtime.state().bots_selected().expect("bot").paused);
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

#[test]
fn turning_bots_off_hides_the_section_and_the_nav_children() {
    let (_dir, mut state) = bots_state("bots_view_off");
    state.bots_create("").expect("bot");
    state.bots_open(None);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert!(runtime.tree_text().contains("settings.nav.bot."));
    click(&mut runtime, "settings.bots.enabled");
    assert!(!runtime.state().bots_enabled());
    assert!(!runtime.tree_text().contains("settings.nav.bot."));
}

#[test]
fn new_bot_sections_render_with_unique_keys_and_controls_act() {
    let (_dir, mut state) = bots_state("bots_view_sections");
    state.bots_create("").expect("bot");
    state.handle_resize(1512.0, 4000.0);
    let mut runtime = runtime_for(state, (1512.0, 4000.0));
    let focus_type = |runtime: &mut Runtime<State>, field: SettingsField, text: &str| {
        runtime.state_mut().settings_focus_field(field);
        runtime
            .state_mut()
            .handle_key(lumen_framework::KeyInput::Text(text.into()));
        runtime.frame(0.0);
    };
    focus_type(&mut runtime, SettingsField::BotItemAdd, "Review PR #412");
    click(&mut runtime, "settings.field.bot-item-add");
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Enter);
    runtime.frame(0.0);
    click(&mut runtime, "settings.bots.look_enabled");
    click(&mut runtime, "settings.bots.pr_watch");
    focus_type(&mut runtime, SettingsField::BotRoomName, "Ops");
    focus_type(&mut runtime, SettingsField::BotRoomChat, "-100200");
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    click(&mut runtime, "settings.bots.room.add.telegram");
    focus_type(
        &mut runtime,
        SettingsField::BotWebhookSecret,
        "gh-secret-1234",
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    click(&mut runtime, "settings.bots.webhook.add.github");
    let text = runtime.tree_text().to_owned();
    for needle in [
        "key=settings.bots.home_chat",
        "key=settings.bots.look.now",
        "key=settings.bots.room.add.telegram",
        "key=settings.bots.webhook.add.github",
        "settings.field.bot-item-add",
        "settings.field.bot-tools",
        "settings.field.bot-mcp-servers",
        "settings.field.bot-pr-repos",
    ] {
        assert!(text.contains(needle), "missing {needle}");
    }
    assert_keys_unique(&runtime);
    assert_eq!(runtime.state().bots_rooms().len(), 1);
    assert_eq!(
        runtime.state().bots_selected().expect("bot").webhooks.len(),
        1
    );
    let item_id = runtime.state().bots_items()[0].id.clone();
    let key = format!("settings.bots.item.cycle.{item_id}");
    click(&mut runtime, &key);
    assert_eq!(
        runtime.state().bots_items()[0].status,
        crate::state::bots::ItemStatus::InProgress
    );
    click(&mut runtime, "settings.bots.home_chat");
    let bound = runtime
        .state()
        .bots_selected()
        .expect("bot")
        .home_session
        .clone();
    assert!(!bound.is_empty());
    assert_eq!(
        runtime.state().active_session().map(|s| s.id.clone()),
        Some(bound)
    );
}
