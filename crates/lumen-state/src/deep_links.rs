//! Routed `lumen://` links: what each one does in this app. The link text is parsed and
//! validated by `lumen_companion::deep_link`; here a link only ever opens a page or selects an
//! item, never installs, connects or imports without the person confirming on that page.

use lumen_companion::deep_link::{ConnectorSource, DeepLink, PluginCatalog, parse};

use crate::State;
use crate::status::StatusMessage;
use crate::{SettingsField, SettingsPane};

impl State {
    /// Open a routed link; a link that does not parse leaves a status message. Duplicate links
    /// within 3 seconds and bursts over 5 links in 30 seconds are ignored.
    /// Files and links the system handed the running app, parsed the way launch arguments are.
    pub fn open_from_system(&mut self, requests: Vec<lumen_companion::cli_queue::CliRequest>) {
        for request in requests {
            self.apply_cli_request(request);
        }
    }

    /// A file or link from the system that could not be opened, with the reason.
    pub fn report_open_failure(&mut self, reason: &str) {
        self.status = StatusMessage::error(reason.to_owned());
    }

    pub(crate) fn open_deep_link(&mut self, url: &str) {
        let Some(link) = parse(url) else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.that_link_cannot_be_opened"));
            return;
        };
        let now = lumen_core::timeutil::now_secs();
        let canonical = url.trim().to_ascii_lowercase();
        let ext = &mut self.parts.platform_cli;
        ext.recent_links
            .retain(|(_, at)| now.saturating_sub(*at) < 30);
        if ext
            .recent_links
            .iter()
            .any(|(seen, at)| *seen == canonical && now.saturating_sub(*at) < 3)
            || ext.recent_links.len() >= 5
        {
            return;
        }
        ext.recent_links.push((canonical, now));
        match link {
            DeepLink::SkillShare { id } => {
                self.parts.platform_cli.pending_skill_share = Some(id);
                self.open_skills_page();
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.share_links_carry_no_files_open_the_bundle",
                ));
            }
            DeepLink::BotShare { id } => {
                self.parts.platform_cli.pending_bot_share = Some(id);
                self.bots_open(None);
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.share_links_carry_no_files_open_the_bundle",
                ));
            }
            DeepLink::Bot { id, item, .. } => self.open_bot_link(&id, item),
            DeepLink::BotAccessRequest { token } => {
                self.parts.platform_cli.pending_access_request = Some(token);
                self.bots_open(None);
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.review_the_access_request_in_bots",
                ));
            }
            DeepLink::ConnectorLink { source, token } => {
                let name = source.name().to_owned();
                let pending = &mut self.parts.platform_cli.pending_connector_tokens;
                pending.retain(|(service, _)| *service != name);
                pending.push((name, token));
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
                Some(slug) => match SettingsPane::parse_link(&slug) {
                    Some((pane, None)) => self.show_settings_pane(pane),
                    Some((pane, Some(anchor))) => self.show_settings_anchor(pane, anchor),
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

    /// Take the latest pending skill share id (from a deep link).
    pub fn consume_skill_share(&mut self) -> Option<String> {
        self.parts.platform_cli.pending_skill_share.take()
    }

    /// Take the latest pending bot share id (from a deep link).
    pub fn consume_bot_share(&mut self) -> Option<String> {
        self.parts.platform_cli.pending_bot_share.take()
    }

    /// The pending connector token for `source`, if a connector link asked to connect.
    #[must_use]
    pub fn pending_connector_token(&self, source: &str) -> Option<&str> {
        self.parts
            .platform_cli
            .pending_connector_tokens
            .iter()
            .find(|(service, _)| service == source)
            .map(|(_, token)| token.as_str())
    }

    /// Take the pending access-request token.
    pub fn consume_access_request(&mut self) -> Option<String> {
        self.parts.platform_cli.pending_access_request.take()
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
                let id = card.id.clone();
                self.bots_select_item(Some(&id));
            }
        }
    }
}
