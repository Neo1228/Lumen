//! Bots in the app state: creation from templates, the open bot's page actions, memory,
//! connector setup against a hermetic fake Telegram, access requests and persistence.

use std::time::{Duration, Instant};

use lumen_bots::fakes::{FakeTelegram, eventually};

use super::support::*;
use crate::bots::{BotMode, BotScope, Category, ConnectorKind, ConnectorStatus};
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
    assert!(bot.paused && matches!(bot.scope, BotScope::Project { .. }));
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
    state.bots_set_template_category(Some(Category::Ops));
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

#[test]
fn items_board_actions_add_cycle_and_remove() {
    let (mut state, _dir) = fresh_state("bots-items");
    state.bots_create("").expect("bot");
    state.settings_set_text(SettingsField::BotItemAdd, "Review PR #412");
    state.bots_add_item();
    state.settings_set_text(SettingsField::BotItemAdd, "Draft notes");
    state.bots_add_item();
    let items = state.bots_items();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|item| item.status == bots::ItemStatus::Open)
    );
    let id = items[0].id.clone();
    state.bots_cycle_item(&id);
    assert_eq!(
        state
            .bots_items()
            .iter()
            .find(|i| i.id == id)
            .expect("item")
            .status,
        bots::ItemStatus::InProgress
    );
    state.bots_cycle_item(&id);
    state.bots_cycle_item(&id);
    assert_eq!(
        state
            .bots_items()
            .iter()
            .find(|i| i.id == id)
            .expect("item")
            .status,
        bots::ItemStatus::Done
    );
    state.bots_remove_item(&id);
    assert_eq!(state.bots_items().len(), 1);
}

#[test]
fn look_around_settings_save_and_reports_list_newest_first() {
    let (mut state, _dir) = fresh_state("bots-look");
    state.bots_create("").expect("bot");
    let bot = state.bots_selected().expect("bot").clone();
    state.bots_set_look_around(true);
    state.settings_set_text(SettingsField::BotLookSchedule, "not a cron");
    state.bots_commit_look_around();
    assert_eq!(
        state.bots_selected().expect("bot").look_around.schedule,
        "0 9 * * 1-5",
        "an invalid schedule is refused"
    );
    state.settings_set_text(SettingsField::BotLookSchedule, "0 8 * * 1-5");
    state.settings_set_text(SettingsField::BotLookPrompt, "Check open PRs");
    state.bots_commit_look_around();
    let saved = state.bots_selected().expect("bot").clone();
    assert!(saved.look_around.enabled && saved.look_around.schedule == "0 8 * * 1-5");
    assert_eq!(saved.look_around.prompt, "Check open PRs");
    let reports = state.bots_home_dir(&bot).join("reports");
    std::fs::create_dir_all(&reports).expect("dir");
    std::fs::write(reports.join("look-around-100.md"), "old").expect("write");
    std::fs::write(reports.join("look-around-200.md"), "new").expect("write");
    assert_eq!(
        state.bots_look_reports(&bot),
        vec![
            "look-around-200.md".to_owned(),
            "look-around-100.md".to_owned()
        ]
    );
}

#[test]
fn tools_mcp_pr_watch_and_webhooks_are_saved_and_validated() {
    let (mut state, dir) = fresh_state("bots-tools");
    state.bots_create("").expect("bot");
    state.settings_set_text(SettingsField::BotTools, "read_file, run_tests");
    state.bots_commit_tools();
    state.settings_set_text(SettingsField::BotMcpServers, "docs, repo");
    state.bots_commit_mcp();
    let home = state.bots_home_dir(state.bots_selected().expect("bot"));
    std::fs::write(
        home.join("mcp.json"),
        r#"{"mcpServers":{"docs":{"command":"docs-mcp"},"repo":{"command":"repo-mcp"}}}"#,
    )
    .expect("write");
    assert_eq!(
        state.bots_mcp_configured(),
        vec!["docs".to_owned(), "repo".to_owned()]
    );
    state.bots_set_pr_watch(true);
    state.settings_set_text(SettingsField::BotPrRepos, "bad-repo");
    state.bots_commit_pr_repos();
    assert!(
        state
            .bots_selected()
            .expect("bot")
            .pr_watch
            .repos
            .is_empty(),
        "an invalid repository is refused"
    );
    state.settings_set_text(SettingsField::BotPrRepos, "o/r, a/b");
    state.bots_commit_pr_repos();
    state.settings_set_text(SettingsField::BotPrToken, "ghp-token");
    state.bots_field_enter(SettingsField::BotPrToken);
    let bot = state.bots_selected().expect("bot").clone();
    assert_eq!(bot.pr_watch.repos, vec!["o/r".to_owned(), "a/b".to_owned()]);
    assert!(bot.pr_watch.enabled);
    // Webhooks need a long enough signing secret.
    state.settings_set_text(SettingsField::BotWebhookSecret, "short");
    state.bots_add_webhook(bots::WebhookProvider::GitHub);
    assert!(state.bots_selected().expect("bot").webhooks.is_empty());
    state.settings_set_text(SettingsField::BotWebhookSecret, "gh-secret-1234");
    state.bots_add_webhook(bots::WebhookProvider::GitHub);
    let bot = state.bots_selected().expect("bot").clone();
    let hook = bot.webhooks[0].clone();
    assert_eq!(hook.provider, bots::WebhookProvider::GitHub);
    assert!(
        state
            .bots_webhook_path(&bot, &hook)
            .starts_with("/api/bots/webhooks/")
    );
    let reloaded = reload(&dir);
    assert_eq!(reloaded.bots_list()[0].webhooks, vec![hook.clone()]);
    let secret_path = dir.join("data/bots/secrets.json");
    let secrets = std::fs::read_to_string(&secret_path).expect("secrets");
    assert!(secrets.contains(&hook.id));
    state.bots_remove_webhook(&hook.id);
    assert!(reload(&dir).bots_list()[0].webhooks.is_empty());
    let secrets = std::fs::read_to_string(&secret_path).expect("secrets");
    assert!(!secrets.contains(&hook.id));
}

#[test]
fn group_rooms_add_the_open_bot_and_persist() {
    let (mut state, dir) = fresh_state("bots-rooms");
    state.bots_create("").expect("bot");
    let bot_id = state.bots_selected().expect("bot").id.clone();
    state.settings_set_text(SettingsField::BotRoomName, "");
    state.settings_set_text(SettingsField::BotRoomChat, "-100200");
    state.bots_add_room(ConnectorKind::Telegram);
    assert!(state.bots_rooms().is_empty(), "a name is required");
    state.settings_set_text(SettingsField::BotRoomName, "Ops");
    state.bots_add_room(ConnectorKind::Telegram);
    let rooms = state.bots_rooms().to_vec();
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0].chat, "-100200");
    assert_eq!(rooms[0].bots, vec![bot_id.clone()]);
    assert!(rooms[0].mention_only);
    assert_eq!(state.bots_rooms_for(&bot_id).len(), 1);
    let id = rooms[0].id.clone();
    state.bots_remove_room(&id);
    assert!(state.bots_rooms().is_empty());
    state.settings_set_text(SettingsField::BotRoomName, "Ops");
    state.settings_set_text(SettingsField::BotRoomChat, "-100200");
    state.bots_add_room(ConnectorKind::Telegram);
    assert_eq!(reload(&dir).bots_rooms().len(), 1);
}

#[test]
fn the_home_chat_opens_and_continues_as_one_lumen_session() {
    let (mut state, _dir) = fresh_state("bots-home-chat");
    state.bots_create("").expect("bot");
    let bot = state.bots_selected().expect("bot").clone();
    state.bots_open_home_chat(&bot.id);
    assert_eq!(state.center_tab(), CenterTab::Chat);
    let bound = state.bots_selected().expect("bot").home_session.clone();
    assert!(!bound.is_empty());
    let session = state
        .sessions
        .iter()
        .find(|s| s.id == bound)
        .expect("session");
    assert!(session.title.contains("chat") || session.title == bot.name);
    assert_eq!(
        state.cwd.canonicalize().expect("cwd"),
        state.bots_home_dir(&bot).canonicalize().expect("home")
    );
    // Opening again continues the same session instead of making another.
    let count = state.sessions.len();
    state.bots_open_home_chat(&bot.id);
    assert_eq!(state.sessions.len(), count);
    assert_eq!(state.active_session().expect("active").id, bound);
    assert_eq!(state.bots_selected().expect("bot").home_session, bound);
}

#[test]
fn korean_template_bots_get_korean_skill_text() {
    let (mut state, _dir) = fresh_state("bots-ko-skills");
    state.set_language(Lang::Ko);
    state.bots_create("email-digest").expect("bot");
    let bot = state.bots_selected().expect("bot").clone();
    let skill = std::fs::read_to_string(
        state
            .bots_home_dir(&bot)
            .join("skills/email-digest/SKILL.md"),
    )
    .expect("skill");
    assert!(skill.contains("받은 메일") || skill.contains("메일 요약"));
    assert!(
        state
            .bots_template_matches()
            .iter()
            .any(|t| t.id == "meeting-prep")
    );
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
    state.bots.bots[0].webhooks[0].events = vec!["pull_request".into()];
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
fn dragging_an_item_card_to_another_lane_moves_it() {
    use crate::Board;
    let (mut state, _dir) = fresh_state("bots-items-drag");
    state.bots_create("").expect("bot");
    state.settings_set_text(SettingsField::BotItemAdd, "Review PR #412");
    state.bots_add_item();
    let id = state.bots_items()[0].id.clone();
    // The view registers lanes and cards every frame.
    let register = |state: &State| {
        state.kanban_reset(Board::Items);
        for status in bots::ItemStatus::ALL {
            state.kanban_lane(
                &format!("lane.{}", status.slug()),
                Board::Items,
                status.slug(),
            );
        }
        state.kanban_card("card.1", Board::Items, "open", &id);
    };
    register(&state);
    state.hovered = Some("card.1".to_owned());
    state.handle_pointer_down(10.0, 10.0, Some("card.1".to_owned()));
    assert!(state.kanban_drag().is_none(), "pressed is not yet a drag");
    state.handle_pointer_move(11.0, 11.0);
    assert!(
        state.kanban_drag().is_none(),
        "inside the slop it stays a click"
    );
    state.hovered = Some("lane.waiting".to_owned());
    state.handle_pointer_move(10.0, 90.0);
    let view = state.kanban_drag().expect("moving");
    assert_eq!(
        (view.board, view.card.as_str(), view.over.as_deref()),
        (Board::Items, id.as_str(), Some("waiting"))
    );
    // Over its own lane there is nothing to drop into.
    state.hovered = Some("lane.open".to_owned());
    state.handle_pointer_move(10.0, 12.0);
    assert_eq!(state.kanban_drag().and_then(|v| v.over), None);
    state.hovered = Some("lane.waiting".to_owned());
    state.handle_pointer_move(10.0, 90.0);
    state.handle_pointer_up(10.0, 90.0, Some("lane.waiting".to_owned()));
    assert_eq!(state.bots_items()[0].status, bots::ItemStatus::Waiting);
    assert!(state.kanban_drag().is_none());

    // Released over nothing, or over a lane of another board: nothing moves.
    register(&state);
    state.kanban_lane("dash.idle", Board::Dashboard, "idle");
    state.handle_pointer_down(10.0, 10.0, Some("card.1".to_owned()));
    state.hovered = Some("dash.idle".to_owned());
    state.handle_pointer_move(10.0, 90.0);
    state.handle_pointer_up(10.0, 90.0, None);
    assert_eq!(state.bots_items()[0].status, bots::ItemStatus::Waiting);
    assert!(!state.kanban_move(Board::Items, &id, "no-such-lane"));
    assert!(!state.kanban_move(Board::Items, "missing", "done"));
    assert!(state.kanban_move(Board::Items, &id, "done"));
    assert!(
        !state.kanban_move(Board::Items, &id, "done"),
        "already there"
    );
}
