//! Schedules and look-around scans.

use super::*;

/// The look prompt used when the owner leaves it empty.
pub(super) fn default_look_prompt() -> String {
    "Look around the workspace and home folder. Note what changed since yesterday, what is stale or blocked, and what needs attention.".to_owned()
}

impl State {
    // ---- look around -----------------------------------------------------------------------

    pub fn bots_set_look_around(&mut self, on: bool) {
        self.bots_edit(|bot| bot.look_around.enabled = on);
    }

    /// Save the look-around schedule and prompt fields.
    pub fn bots_commit_look_around(&mut self) {
        let schedule = self
            .app
            .settings_ui
            .text(SettingsField::BotLookSchedule)
            .trim()
            .to_owned();
        let prompt = self
            .app
            .settings_ui
            .text(SettingsField::BotLookPrompt)
            .trim()
            .to_owned();
        let schedule = if schedule.is_empty() {
            "0 9 * * 1-5".to_owned()
        } else {
            schedule
        };
        if lumen_workspace::automations::next_run_after(&schedule, 0).is_none() {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.enter_a_valid_schedule_such_as_0_9_1_5",
            ));
            return;
        }
        self.bots_edit(|bot| {
            bot.look_around.schedule = schedule;
            bot.look_around.prompt = prompt;
        });
    }

    /// Run a look-around now.
    pub fn bots_run_look_now(&mut self) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        let prompt = if bot.look_around.prompt.trim().is_empty() {
            default_look_prompt()
        } else {
            bot.look_around.prompt.clone()
        };
        self.automation.bots.manager.run_look_around(
            &bot,
            "Look around",
            &prompt,
            lumen_core::timeutil::now_secs(),
        );
    }

    /// Report files of `bot`, newest first (file names under `reports/`).
    pub fn bots_look_reports(&self, bot: &Bot) -> Vec<String> {
        let dir = self.automation.bots.store.home_dir(bot).join("reports");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|name| name.ends_with(".md"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort_unstable_by(|a, b| b.cmp(a));
        names.truncate(5);
        names
    }

    pub fn bots_open_report(&mut self, bot: &Bot, name: &str) {
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            return;
        }
        let path = self
            .automation
            .bots
            .store
            .home_dir(bot)
            .join("reports")
            .join(name);
        self.open_file(&path.to_string_lossy());
    }

    // ---- schedules -------------------------------------------------------------------------

    /// Add a schedule from the cron and prompt fields (created turned off).
    pub fn bots_add_schedule(&mut self) {
        let cron = self
            .app
            .settings_ui
            .text(SettingsField::BotCron)
            .trim()
            .to_owned();
        let prompt = self
            .app
            .settings_ui
            .text(SettingsField::BotPrompt)
            .trim()
            .to_owned();
        if prompt.is_empty() || lumen_workspace::automations::next_run_after(&cron, 0).is_none() {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.enter_a_prompt_and_a_valid_schedule_such",
            ));
            return;
        }
        let label: String = prompt.chars().take(40).collect();
        self.bots_edit(|bot| {
            bot.schedules.push(BotSchedule {
                id: format!("sch_{}", bot.schedules.len() + 1),
                label,
                schedule: cron,
                prompt,
                enabled: false,
                last_run: 0,
            });
        });
        self.settings_set_text(SettingsField::BotPrompt, "");
    }

    pub fn bots_set_schedule_enabled(&mut self, id: &str, on: bool) {
        self.bots_edit(|bot| {
            if let Some(item) = bot.schedules.iter_mut().find(|s| s.id == id) {
                item.enabled = on;
                item.last_run = lumen_core::timeutil::now_secs();
            }
        });
    }

    pub fn bots_remove_schedule(&mut self, id: &str) {
        if !self.settings_confirm(Confirm::BotScheduleRemove(id.to_owned())) {
            return;
        }
        self.bots_edit(|bot| bot.schedules.retain(|s| s.id != id));
    }

    /// Run a schedule's prompt now ("Look now").
    pub fn bots_run_schedule_now(&mut self, id: &str) {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return;
        };
        if let Some(item) = bot.schedules.iter().find(|s| s.id == id) {
            self.automation
                .bots
                .manager
                .run_now(&bot, &item.id, &item.label, &item.prompt);
        }
    }
}
