//! Routed `lumen://` links: what each one does in this app. The link text is parsed and
//! validated by `lumen_companion::deep_link`; here a link only ever opens a page or selects an
//! item, never installs, connects or imports without the person confirming on that page.

use lumen_companion::deep_link::{ConnectorSource, DeepLink, PluginCatalog, parse};

use crate::State;
use crate::status::StatusMessage;
use crate::{SettingsField, SettingsPane};

impl State {
    /// Open a routed link; a link that does not parse leaves a status message.
    pub(crate) fn open_deep_link(&mut self, url: &str) {
        let Some(link) = parse(url) else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.that_link_cannot_be_opened"));
            return;
        };
        match link {
            DeepLink::SkillShare { .. } => {
                self.open_skills_page();
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.share_links_carry_no_files_open_the_bundle",
                ));
            }
            DeepLink::BotShare { .. } => {
                self.bots_open(None);
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.share_links_carry_no_files_open_the_bundle",
                ));
            }
            DeepLink::Bot { id, item, .. } => self.open_bot_link(&id, item),
            DeepLink::BotAccessRequest { .. } => {
                self.bots_open(None);
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.review_the_access_request_in_bots",
                ));
            }
            DeepLink::ConnectorLink { source, .. } => {
                self.show_settings_pane(SettingsPane::Integrations);
                let name = match source {
                    ConnectorSource::Github => "GitHub",
                    ConnectorSource::Linear => "Linear",
                };
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.finish_connecting_source_in_integrations",
                    &[("source", crate::i18n::Arg::Str(name))],
                ));
            }
            DeepLink::PluginInstall { key, catalog } => {
                self.show_settings_pane(SettingsPane::Plugins);
                // The link only names the plugin: the install itself stays an explicit action.
                self.settings_set_text(SettingsField::PluginSearch, &key);
                if let PluginCatalog::Url(url) = catalog {
                    self.settings_set_text(SettingsField::PluginSource, &url);
                }
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.find_key_in_plugins_to_install_it",
                    &[("key", crate::i18n::Arg::Str(&key))],
                ));
            }
            DeepLink::Settings { pane } => match pane {
                None => self.show_settings(),
                Some(slug) => match SettingsPane::ALL.iter().find(|pane| pane.slug() == slug) {
                    Some(pane) => self.show_settings_pane(*pane),
                    None => {
                        self.show_settings();
                        self.status = StatusMessage::info(crate::i18n::tr_args(
                            "state.msg.no_settings_page_named_pane",
                            &[("pane", crate::i18n::Arg::Str(&slug))],
                        ));
                    }
                },
            },
        }
    }

    /// `lumen://bot/<id>[?botItem=<n>]`: the bot's page, with item `n` of its board selected.
    fn open_bot_link(&mut self, id: &str, item: Option<u32>) {
        if !self.bots_list().iter().any(|bot| bot.id == id) {
            self.bots_open(None);
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.no_bot_for_that_link_on_this_computer",
            ));
            return;
        }
        self.bots_open(Some(id));
        if let Some(number) = item {
            let items = self.bots_items();
            let at = usize::try_from(number).ok().and_then(|n| n.checked_sub(1));
            if let Some(card) = at.and_then(|at| items.get(at)) {
                self.bots.selected_item = Some(card.id.clone());
            }
        }
    }
}
