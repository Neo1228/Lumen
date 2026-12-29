//! The bots section of the sidebar.

use super::*;

impl State {
    /// Rows for the sidebar Bots section (empty when bots are off or none exist).
    pub fn bots_sidebar_rows(&self) -> Vec<BotRow> {
        if !self.automation.bots.prefs.enabled {
            return Vec::new();
        }
        self.automation
            .bots
            .bots
            .iter()
            .map(|bot| {
                let activity = self.bot_activity(bot);
                let running = self.automation.bots.manager.is_running(&bot.id)
                    || (self.automation.bots.lease.elsewhere()
                        && self.automation.bots.prefs.enabled
                        && !bot.paused
                        && bot.connectors.iter().any(|c| c.enabled));
                BotRow {
                    preview: activity.preview,
                    last_at: activity.last_at,
                    working: activity.working,
                    unread: activity.unread,
                    sleeping: !activity.working && (bot.paused || !running),
                    chats: activity.chats,
                    id: bot.id.clone(),
                    name: bot.name.clone(),
                    running,
                    paused: bot.paused,
                    created_at: bot.created_at,
                    home_session: bot.home_session.clone(),
                    home_title: if bot.home_session.is_empty() {
                        String::new()
                    } else {
                        self.chats
                            .sessions
                            .iter()
                            .find(|s| s.id == bot.home_session)
                            .map_or_else(|| format!("{} chat", bot.name), |s| s.title.clone())
                    },
                }
            })
            .collect()
    }

    /// Whether the sidebar Bots section is collapsed.
    #[must_use]
    pub const fn bots_collapsed(&self) -> bool {
        self.automation.bots.collapsed
    }

    /// Collapse or expand the sidebar Bots section.
    pub fn bots_toggle_collapsed(&mut self) {
        self.automation.bots.sidebar_scroll = 0.0;
        self.automation.bots.collapsed = !self.automation.bots.collapsed;
    }

    /// Whether the sidebar Bots empty-state card was dismissed.
    #[must_use]
    pub const fn bots_empty_dismissed(&self) -> bool {
        self.automation.bots.empty_dismissed
    }

    /// Hide the sidebar Bots empty-state card.
    pub fn bots_dismiss_empty(&mut self) {
        self.automation.bots.empty_dismissed = true;
    }

    /// Whether the sidebar Bots search field is open.
    #[must_use]
    pub const fn bots_sidebar_search_open(&self) -> bool {
        self.automation.bots.search_open
    }

    /// Open or close the sidebar Bots search field.
    pub fn bots_toggle_sidebar_search(&mut self) {
        self.automation.bots.search_open = !self.automation.bots.search_open;
        if self.automation.bots.search_open {
            self.settings_set_text(SettingsField::BotSidebarSearch, "");
            self.settings_focus_field(SettingsField::BotSidebarSearch);
        } else {
            self.settings_set_text(SettingsField::BotSidebarSearch, "");
        }
    }

    /// Whether the bot's nested chats are expanded.
    #[must_use]
    pub fn bots_chats_open(&self, id: &str) -> bool {
        self.automation
            .bots
            .open_chats
            .iter()
            .any(|open| open == id)
    }

    /// Expand or collapse a bot's nested chats.
    pub fn bots_toggle_chats(&mut self, id: &str) {
        if let Some(pos) = self
            .automation
            .bots
            .open_chats
            .iter()
            .position(|open| open == id)
        {
            self.automation.bots.open_chats.remove(pos);
        } else {
            self.automation.bots.open_chats.push(id.to_owned());
        }
    }

    /// Pixel offset of the sidebar bot list.
    #[must_use]
    pub const fn bots_sidebar_scroll(&self) -> f32 {
        self.automation.bots.sidebar_scroll
    }

    /// Wheel over the sidebar bot list.
    pub(crate) fn bots_scroll_sidebar(&mut self, delta: f32) {
        let (content, view) = self.bots_list_geometry(self.sidebar_height());
        self.automation.bots.sidebar_scroll =
            (self.automation.bots.sidebar_scroll - delta).clamp(0.0, (content - view).max(0.0));
    }

    /// The rows the sidebar lists: all of them, or those matching its search field.
    #[must_use]
    pub fn bots_sidebar_visible_rows(&self) -> Vec<BotRow> {
        let mut rows = self.bots_sidebar_rows();
        if self.bots_sidebar_search_open() && !self.bots_collapsed() {
            let query = self
                .app
                .settings_ui
                .text(SettingsField::BotSidebarSearch)
                .trim()
                .to_lowercase();
            rows.retain(|bot| {
                query.is_empty()
                    || bot.name.to_lowercase().contains(&query)
                    || bot.home_title.to_lowercase().contains(&query)
            });
        }
        rows
    }

    /// Select a chat session by id (used by the sidebar chats tree).
    pub fn bots_select_chat(&mut self, session_id: &str) {
        if let Some(index) = self.chats.sessions.iter().position(|s| s.id == session_id) {
            self.select_session(index);
            self.home();
        }
    }
}
