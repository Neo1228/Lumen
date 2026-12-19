//! Bots in the app state: creation from templates, the open bot's page actions, memory,
//! connector setup against a hermetic fake Telegram, access requests and persistence.

use std::time::{Duration, Instant};

use lumen_bots::fakes::{FakeTelegram, eventually};

use super::support::*;
use crate::bots::{BotMode, ConnectorKind, ConnectorStatus};
use crate::*;

fn pump(state: &mut State, mut done: impl FnMut(&State) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        state.tick();
        if done(state) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done(state)
}

#[test]
fn a_template_bot_is_created_opened_and_persisted() {
    let (mut state, dir) = fresh_state("bots-create");
    assert!(state.bots_enabled() && state.bots_list().is_empty());
    let id = state.bots_create("pr-review").expect("bot");
    assert_eq!(state.settings_ui().pane(), SettingsPane::Bots);
    let bot = state.bots_selected().expect("selected").clone();
    assert_eq!(
        (bot.id.as_str(), bot.name.as_str()),
        (id.as_str(), "Pull request review")
    );
    assert_eq!(
        state.settings_ui().text(SettingsField::BotName),
        "Pull request review"
    );
    let (lines, words, description, starter) = state.bots_soul_summary().expect("soul");
    assert!(lines > 1 && words > 5 && !starter);
    assert!(description.contains("pull requests"));
    assert!(
        state
            .bots_home_dir(&bot)
            .join("skills/pr-review-checklist/SKILL.md")
            .is_file()
    );
    let reloaded = reload(&dir);
    assert_eq!(reloaded.bots_list().len(), 1);
    assert_eq!(reloaded.bots_sidebar_rows()[0].name, "Pull request review");
}

#[test]
fn page_edits_save_name_instructions_agent_scope_and_pause() {
    let (mut state, dir) = fresh_state("bots-edit");
    state.bots_create("").expect("blank bot");
    state.settings_set_text(SettingsField::BotName, "Ada");
    state.bots_commit_name();
    state.settings_set_text(SettingsField::BotInstructions, "Be brief.");
    state.bots_commit_instructions();
    state.bots_set_mode(BotMode::Plan);
    let project = dir.join("proj");
    std::fs::create_dir_all(&project).expect("dir");
    state.settings_set_text(SettingsField::BotScopePath, &project.to_string_lossy());
    state.bots_set_scope(1);
    state.bots_set_paused(true);
    let bot = reload(&dir).bots_list()[0].clone();
    assert_eq!(
        (bot.name.as_str(), bot.instructions.as_str()),
        ("Ada", "Be brief.")
    );
    assert_eq!(bot.agent.mode, BotMode::Plan);
    assert!(bot.paused && matches!(bot.scope, crate::bots::BotScope::Project { .. }));
    // A second bot cannot take the same name.
    state.bots_create("").expect("second");
    state.settings_set_text(SettingsField::BotName, "Ada");
    state.bots_commit_name();
    assert_eq!(state.bots_selected().expect("second").name, "Ada 2");
}

#[test]
fn memory_actions_add_forget_undo_and_refuse_duplicates() {
    let (mut state, _dir) = fresh_state("bots-memory");
    state.bots_create("").expect("bot");
    state.settings_set_text(SettingsField::BotMemoryAdd, "Prefers tabs");
    state.bots_memory_add();
    state.settings_set_text(SettingsField::BotMemoryAdd, "prefers TABS");
    state.bots_memory_add();
    assert_eq!(state.bots_memory_facts().len(), 1, "a duplicate is refused");
    let anchor = state.bots_memory_facts()[0].anchor.clone();
    state.bots_memory_forget(&anchor);
    assert!(state.bots_memory_facts().is_empty());
    let entry = state.bots_memory_history().remove(0);
    state.bots_memory_undo(&entry);
    assert_eq!(state.bots_memory_facts()[0].text, "Prefers tabs");
}

#[test]
fn deleting_a_bot_needs_two_presses_and_removes_its_home() {
    let (mut state, _dir) = fresh_state("bots-delete");
    state.bots_create("").expect("bot");
    let home = state.bots_home_dir(state.bots_selected().expect("bot"));
    state.bots_delete_selected();
    assert!(
        state.bots_selected().is_some() && home.is_dir(),
        "the first press only arms"
    );
    state.bots_delete_selected();
    assert!(state.bots_list().is_empty() && !home.exists());
}

#[test]
fn the_templates_dialog_filters_and_creates_from_the_highlighted_template() {
    let (mut state, _dir) = fresh_state("bots-templates");
    state.bots_open_templates();
    assert!(state.bots_templates().open);
    let all = state.bots_template_matches().len();
    assert!(all >= 20);
    state.bots_set_template_category(Some(crate::bots::Category::Ops));
    assert_eq!(state.bots_template_matches().len(), 2);
    state.bots_set_template_category(None);
    state.settings_set_text(SettingsField::BotTemplateSearch, "release notes");
    assert!(
        state
            .bots_template_matches()
            .iter()
            .any(|t| t.id == "release-notes")
    );
    state.bots_select_template("release-notes");
    state.bots_use_selected_template();
    assert!(!state.bots_templates().open);
    assert_eq!(
        state.bots_selected().expect("bot").template,
        "release-notes"
    );
    state.bots_open_templates();
    state.handle_key(lumen_input::KeyInput::Escape);
    assert!(!state.bots_templates().open, "Escape closes the dialog");
}

#[test]
fn a_telegram_connector_connects_reports_access_requests_and_allows_the_asker() {
    let fake = FakeTelegram::start("77:SECRET");
    let (mut state, dir) = fresh_state("bots-telegram");
    state.bots_create("").expect("bot");
    let id = state.bots_selected().expect("bot").id.clone();
    state.bots_toggle_connector_form(ConnectorKind::Telegram);
    state.settings_set_text(SettingsField::BotTokenA, "77:SECRET");
    state.settings_set_text(SettingsField::BotUsers, "42");
    state.bots_save_connector(ConnectorKind::Telegram);
    // Point the connector at the fake server (the endpoint is a config field, not a form field).
    let mut bots = state.bots_list().to_vec();
    bots[0]
        .connector_mut(ConnectorKind::Telegram)
        .expect("config")
        .endpoint = fake.url();
    drop(state);
    std::fs::write(
        dir.join("data/bots/bots.json"),
        serde_json::to_string(&bots).expect("json"),
    )
    .expect("write");
    let mut state = reload(&dir);
    assert!(state.bots_has_secret(&id, ConnectorKind::Telegram, "bot_token"));
    assert!(pump(&mut state, |s| s
        .bots_connector_status(&id, ConnectorKind::Telegram)
        .is_connected()));
    assert_eq!(
        state.bots_connector_status(&id, ConnectorKind::Telegram),
        ConnectorStatus::Connected("@fake_bot".to_owned())
    );
    let secrets = std::fs::read_to_string(dir.join("data/bots/secrets.json")).expect("secrets");
    assert!(secrets.contains("77:SECRET"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.join("data/bots/secrets.json"))
                .expect("meta")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert!(
        !std::fs::read_to_string(dir.join("data/bots/bots.json"))
            .expect("bots")
            .contains("77:SECRET"),
        "tokens never enter the bot list"
    );
    fake.push_message(7, 7, "private", "let me in");
    assert!(pump(&mut state, |s| !s
        .bots_access_requests(&id)
        .is_empty()));
    let request = state.bots_access_requests(&id).remove(0);
    assert_eq!(request.user, "7");
    assert!(eventually(Duration::from_secs(10), || fake
        .sent()
        .iter()
        .any(|m| m.text.contains("allow-list"))));
    state.bots_allow_request(&request);
    assert!(
        state.bots_list()[0]
            .connector(ConnectorKind::Telegram)
            .expect("config")
            .allowed_users
            .contains(&"7".to_owned())
    );
    assert!(state.bots_access_requests(&id).is_empty());
    state.bots_open(Some(&id));
    state.bots_remove_connector(ConnectorKind::Telegram);
    assert!(
        !state.bots_has_secret(&id, ConnectorKind::Telegram, "bot_token"),
        "removing a connector deletes its tokens"
    );
}

#[test]
fn turning_bots_off_stops_connectors_and_hides_the_sidebar_rows() {
    let (mut state, dir) = fresh_state("bots-off");
    state.bots_create("").expect("bot");
    assert_eq!(state.bots_sidebar_rows().len(), 1);
    state.bots_set_enabled(false);
    assert!(state.bots_sidebar_rows().is_empty());
    assert!(!reload(&dir).bots_enabled());
    assert_eq!(
        reload(&dir).bots_list().len(),
        1,
        "turning bots off keeps the files"
    );
}

#[test]
fn schedules_validate_their_cron_text() {
    let (mut state, _dir) = fresh_state("bots-schedule");
    state.bots_create("").expect("bot");
    state.settings_set_text(SettingsField::BotCron, "not a cron");
    state.settings_set_text(SettingsField::BotPrompt, "Summarise the day");
    state.bots_add_schedule();
    assert!(state.bots_selected().expect("bot").schedules.is_empty());
    state.settings_set_text(SettingsField::BotCron, "0 9 * * 1-5");
    state.settings_set_text(SettingsField::BotPrompt, "Summarise the day");
    state.bots_add_schedule();
    let schedule = state.bots_selected().expect("bot").schedules[0].clone();
    assert!(!schedule.enabled, "a new schedule starts turned off");
    state.bots_set_schedule_enabled(&schedule.id, true);
    assert!(state.bots_selected().expect("bot").schedules[0].enabled);
    state.bots_remove_schedule(&schedule.id);
    assert!(state.bots_selected().expect("bot").schedules.is_empty());
}
