//! Snapshot scenes of the Bots UI.

use super::*;

// ---- scenes ------------------------------------------------------------------------------------

impl State {
    /// Two fixed bots, held in memory only, so scenes render the same on every run.
    pub(crate) fn scene_bots_seed(&mut self) {
        self.automation.bots.prefs.enabled = true;
        self.automation.bots.scene = true;
        let mut cos = Bot {
            id: "bot_scene_cos".to_owned(),
            name: "CoS".to_owned(),
            folder: "cos".to_owned(),
            ..Bot::default()
        };
        cos.connectors
            .push(ConnectorConfig::new(ConnectorKind::Telegram));
        let review = Bot {
            id: "bot_scene_review".to_owned(),
            name: "Pull request review".to_owned(),
            folder: "pull-request-review".to_owned(),
            template: "pr-review".to_owned(),
            ..Bot::default()
        };
        self.automation.bots.bots = vec![cos, review];
    }

    /// `list`, `page` and `templates`: the Bots pane, one bot's page and the templates dialog.
    pub(crate) fn scene_bots(&mut self, kind: &str) {
        self.scene_bots_seed();
        match kind {
            "page" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                self.automation.bots.connector_open = Some(ConnectorKind::Telegram);
                self.show_settings_pane(SettingsPane::Bots);
                self.settings_set_text(SettingsField::BotName, "CoS");
            }
            "who" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                if let Some(config) = self
                    .automation
                    .bots
                    .bots
                    .first_mut()
                    .and_then(|bot| bot.connectors.first_mut())
                {
                    config.allowed_users = vec!["42".to_owned(), "77".to_owned()];
                    config.allowed_chats = vec!["-100200300".to_owned()];
                }
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_go(BotPage::WhoCanAsk(ConnectorKind::Telegram));
            }
            "members" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                self.automation.bots.rooms = vec![GroupRoom {
                    id: "room_scene_ops".to_owned(),
                    name: "Ops".to_owned(),
                    connector: ConnectorKind::Telegram,
                    chat: "-100200300".to_owned(),
                    bots: vec!["bot_scene_cos".to_owned()],
                    mention_only: true,
                    created_at: 1,
                }];
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_go(BotPage::Members("room_scene_ops".to_owned()));
            }
            "item" => {
                self.automation.bots.selected = Some("bot_scene_cos".to_owned());
                if let Some(bot) = self.automation.bots.selected_bot().cloned() {
                    let item = Item {
                        id: "itm_scene".to_owned(),
                        title: "Review PR #412".to_owned(),
                        detail: "Read the diff and list the risks".to_owned(),
                        source: "you".to_owned(),
                        created_at: 1_767_225_600,
                        updated_at: 1_767_312_000,
                        assignee: "CoS".to_owned(),
                        due: 1_769_904_000,
                        links: vec!["https://github.com/owner/repo/pull/412".to_owned()],
                        comments: vec![lumen_bots::items::ItemComment {
                            at: 1_767_312_000,
                            author: "you".to_owned(),
                            text: "Looks good, merge it".to_owned(),
                        }],
                        ..Item::default()
                    };
                    let home = self.automation.bots.store.home_dir(&bot);
                    let _ = ItemsBoard::new(&home).save(&[item]);
                }
                self.show_settings_pane(SettingsPane::Bots);
                self.bots_select_item(Some("itm_scene"));
            }
            "templates" => {
                self.home();
                self.bots_open_templates();
                self.settings_blur();
            }
            "sidebar" => self.scene_sidebar_bots(),
            _ => self.show_settings_pane(SettingsPane::Bots),
        }
    }
}

/// Name, latest message, minutes since, answering now, unread.
pub(super) const SCENE_SIDEBAR: [(&str, &str, u64, bool, bool); 7] = [
    ("Triage Bot", "Fix is ready in #418", 1, false, false),
    ("Review Bot", "Reviewing PR #418", 1, true, false),
    ("On-call Bot", "Errors back to normal", 6, false, false),
    ("Release Bot", "v2.8 notes are ready", 12, false, true),
    ("Deps Bot", "Updating 4 packages", 3, true, false),
    ("Support Bot", "Answered 3 in #help", 25, false, false),
    ("Docs Bot", "Updated checkout guide", 120, false, false),
];

impl State {
    /// Several bots at work, one expanded, above a project, with the usage footer.
    pub(super) fn scene_sidebar_bots(&mut self) {
        const NOW: u64 = 1_797_781_320;
        self.pin_scene_clock(NOW);
        let summary = |title: &str, preview: &str, minutes: u64| lumen_bots::ConversationSummary {
            title: title.to_owned(),
            preview: preview.to_owned(),
            last_at: NOW - minutes * 60,
            from_bot: true,
        };
        self.automation.bots.bots.clear();
        for (index, (name, preview, minutes, working, unread)) in
            SCENE_SIDEBAR.into_iter().enumerate()
        {
            let id = format!("bot_scene_{index}");
            self.automation.bots.bots.push(Bot {
                id: id.clone(),
                name: name.to_owned(),
                folder: id.clone(),
                ..Bot::default()
            });
            let mut logs = vec![("home".to_owned(), summary("", preview, minutes))];
            if index == 0 {
                logs.push((
                    "slack-C1-1".to_owned(),
                    summary("Flaky login test", "Retried twice", 35),
                ));
                self.automation.bots.open_chats = vec![id.clone()];
            }
            if working {
                self.automation
                    .bots
                    .activity
                    .scene_working
                    .insert(id.clone(), vec!["home".to_owned()]);
            }
            let seen = if unread { 0 } else { NOW };
            self.automation.bots.prefs.seen.insert(id.clone(), seen);
            self.automation.bots.activity.set_bot_logs(id, logs);
        }
        self.home();
        // The made-up project has no files to list.
        self.layout.inspector_open = false;
        // The open project's card counts its chat's age too.
        let four_minutes_ago = lumen_core::timeutil::now_secs().saturating_sub(240);
        if let Some(session) = self.active_session_mut() {
            session.updated = four_minutes_ago;
        }
        self.seed_scene_project();
        self.seed_scene_usage(NOW);
    }
}
