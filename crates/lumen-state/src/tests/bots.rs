//! Bots in the app state: creation from templates, the open bot's page actions, memory,
//! connector setup against a hermetic fake Telegram, access requests and persistence.

use std::time::{Duration, Instant};

use lumen_bots::fakes::FakeTelegram;

use super::support::*;
use crate::bots::{ConnectorKind, ConnectorStatus};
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
fn new_bot_dialog_enter_submits_from_text_fields() {
    let (mut state, _dir) = fresh_state("bots-enter");
    state.bots_open_new();
    assert!(state.bots_new_open());
    state.settings_set_text(SettingsField::BotNewName, "Release notes");
    state.handle_key(lumen_input::KeyInput::Enter);
    assert!(
        !state.bots_new_open(),
        "Enter creates and closes the dialog"
    );
    assert_eq!(state.bots_list().len(), 1, "Enter creates exactly one bot");
    assert_eq!(state.bots_list()[0].name, "Release notes");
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
fn a_telegram_connector_connects_reports_access_requests_and_allows_the_asker() {
    let fake = FakeTelegram::start("77:SECRET");
    let (mut state, dir) = fresh_state("bots-telegram");
    state.bots_create("").expect("bot");
    let id = state.bots_selected().expect("bot").id.clone();
    assert!(
        !state.bots_set_connector_endpoint(ConnectorKind::Telegram, "http://gateway.bots.invalid"),
        "remote http is refused"
    );
    assert!(state.bots_set_connector_endpoint(ConnectorKind::Telegram, &fake.url()));
    state.bots_toggle_connector_form(ConnectorKind::Telegram);
    state.settings_set_text(SettingsField::BotTokenA, "77:SECRET");
    state.settings_set_text(SettingsField::BotUsers, "42");
    state.bots_save_connector(ConnectorKind::Telegram);
    drop(state);
    let mut state = reload(&dir);
    assert!(state.bots_has_secret(&id, ConnectorKind::Telegram, "bot_token"));
    assert!(pump(&mut state, |s| s
        .bots_connector_status(&id, ConnectorKind::Telegram)
        .is_connected()));
    assert_eq!(
        state.bots_connector_status(&id, ConnectorKind::Telegram),
        ConnectorStatus::Connected("@fake_bot".to_owned())
    );
    let secrets = std::fs::read_to_string(dir.join("data/secrets.json")).expect("secrets");
    assert!(secrets.contains("77:SECRET"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.join("data/secrets.json"))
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
    // Pump state while waiting: the host thread posts the decline before recording the access
    // request, but ticks flush its hub events under heavy parallel test load.
    assert!(pump(&mut state, |_| fake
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
        state.bots_has_secret(&id, ConnectorKind::Telegram, "bot_token"),
        "the first press only arms the confirmation"
    );
    state.bots_remove_connector(ConnectorKind::Telegram);
    assert!(
        !state.bots_has_secret(&id, ConnectorKind::Telegram, "bot_token"),
        "removing a connector deletes its tokens"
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
    assert_eq!(
        state.bots_selected().expect("bot").schedules.len(),
        1,
        "the first press only arms the confirmation"
    );
    state.bots_remove_schedule(&schedule.id);
    assert!(state.bots_selected().expect("bot").schedules.is_empty());
}

#[test]
fn verified_webhook_inbox_events_start_the_bot_on_tick() {
    let (mut state, dir) = fresh_state("bots-webhook-inbox");
    state.bots_create("").expect("bot");
    let bot = state.bots_selected().expect("bot").clone();
    state.settings_set_text(SettingsField::BotWebhookSecret, "gh-secret-1234");
    state.bots_add_webhook(bots::WebhookProvider::GitHub);
    let hook = state.bots_selected().expect("bot").webhooks[0].clone();
    let event = lumen_bots::webhooks::WebhookEvent {
        at: 10,
        bot_id: bot.id.clone(),
        hook_id: hook.id.clone(),
        provider: bots::WebhookProvider::GitHub,
        event: "pull_request".into(),
        delivery: "d-1".into(),
        payload: serde_json::json!({"action": "opened", "number": 7}),
    };
    let inbox = dir.join("data/bots/webhook-inbox.jsonl");
    std::fs::create_dir_all(inbox.parent().expect("parent")).expect("dir");
    std::fs::write(
        &inbox,
        format!("{}\n", lumen_bots::webhooks::encode_event(&event)),
    )
    .expect("write");
    state.tick();
    assert!(!inbox.exists(), "the inbox is claimed once");
    assert!(
        state.bots_events(&bot.id).iter().any(|e| {
            e.kind == lumen_bots::EventKind::Webhook && e.text.contains("pull_request")
        })
    );
    // A rejected event (hook event filter mismatch) is dropped without a run.
    let mut other = event.clone();
    other.event = "push".into();
    std::fs::write(
        &inbox,
        format!("{}\n", lumen_bots::webhooks::encode_event(&other)),
    )
    .expect("write");
    state.automation.bots.bots[0].webhooks[0].events = vec!["pull_request".into()];
    std::thread::sleep(Duration::from_millis(750));
    state.tick();
    assert!(!inbox.exists());
    assert!(
        !state
            .bots_events(&bot.id)
            .iter()
            .any(|e| e.kind == lumen_bots::EventKind::Webhook && e.text.contains("push"))
    );
}

#[test]
fn a_webhook_run_cut_short_by_a_crash_is_listed_as_interrupted_and_not_run_again() {
    let (mut state, dir) = fresh_state("bots-webhook-interrupted");
    state.bots_create("").expect("bot");
    let bot = state.bots_selected().expect("bot").clone();
    state.settings_set_text(SettingsField::BotWebhookSecret, "gh-secret-1234");
    state.bots_add_webhook(bots::WebhookProvider::GitHub);
    let hook = state.bots_selected().expect("bot").webhooks[0].clone();
    let event = lumen_bots::webhooks::WebhookEvent {
        at: 10,
        bot_id: bot.id.clone(),
        hook_id: hook.id,
        provider: bots::WebhookProvider::GitHub,
        event: "pull_request".into(),
        delivery: "d-crash".into(),
        payload: serde_json::json!({"number": 7}),
    };
    let root = dir.join("data/bots");
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("webhook-inbox.jsonl"),
        format!("{}\n", lumen_bots::webhooks::encode_event(&event)),
    )
    .expect("write");
    // An earlier process marked the run as started and died before it finished.
    let mut held = lumen_bots::webhooks::claim_inbox(&root);
    let claimed = root.join("webhook-claimed");
    std::fs::write(
        claimed.join(format!("{}.started", held[0].key())),
        "run_1\n",
    )
    .expect("mark");
    held.clear();
    state.tick();
    let listed = state.bots_events(&bot.id);
    let note = lumen_i18n::tr_args(
        "surfaces.webhook.interrupted",
        &[("event", lumen_i18n::Arg::Str("GitHub pull_request"))],
    );
    assert!(
        listed
            .iter()
            .any(|e| e.kind == lumen_bots::EventKind::Webhook && e.text == note),
        "{listed:?}"
    );
    assert!(
        !listed.iter().any(|e| e.text == "GitHub pull_request"),
        "no new run: {listed:?}"
    );
    assert!(lumen_bots::webhooks::claim_inbox(&root).is_empty());
    let log = std::fs::read_to_string(state.bots_home_dir(&bot).join("chats/home.jsonl"))
        .expect("home log");
    assert!(log.contains("GitHub pull_request"), "{log}");
}

#[test]
fn a_bot_row_quotes_the_latest_log_line_and_is_unread_until_opened() {
    let (mut state, _dir) = fresh_state("bots-activity");
    let id = state.bots_create("").expect("bot");
    let bot = state.bots_list()[0].clone();
    let chats = state.bots_home_dir(&bot).join("chats");
    std::fs::create_dir_all(&chats).expect("chats");
    // The first look baselines what already exists as seen.
    state.tick();
    std::fs::write(
        chats.join("slack-C1.jsonl"),
        "{\"role\":\"user\",\"text\":\"Flaky login test\",\"at\":5}\n\
         {\"role\":\"assistant\",\"text\":\"Fix is ready\",\"at\":9}\n",
    )
    .expect("log");
    assert!(pump(&mut state, |s| s.bots_sidebar_rows()[0].unread));
    let row = state.bots_sidebar_rows().remove(0);
    assert_eq!((row.preview.as_str(), row.last_at), ("Fix is ready", 9));
    let titles: Vec<_> = row.chats.iter().map(|chat| chat.title.as_str()).collect();
    assert_eq!(titles, ["", "Flaky login test"]);
    state.bots_open(Some(&id));
    assert!(!state.bots_sidebar_rows()[0].unread);
}
