//! Chat connectors, webhooks, access requests and pull request watching.

use super::*;

impl State {
    /// Live status of each enabled connector of `bot_id`.
    pub fn bots_connector_status(&self, bot_id: &str, kind: ConnectorKind) -> ConnectorStatus {
        self.automation
            .bots
            .manager
            .statuses(bot_id)
            .into_iter()
            .find(|(k, _)| *k == kind)
            .map_or(ConnectorStatus::Stopped, |(_, status)| status)
    }

    /// Whether a token is saved for one secret field of a connector.
    pub fn bots_has_secret(&self, bot_id: &str, kind: ConnectorKind, field: &str) -> bool {
        self.automation.bots.secrets.has(
            secrets::SERVICE,
            &secrets::account(bot_id, kind.slug(), field),
        )
    }

    /// People who asked a bot without being allowed.
    pub fn bots_access_requests(&self, bot_id: &str) -> Vec<AccessRequest> {
        self.automation.bots.hub.access_requests(bot_id)
    }

    /// Which connector's setup form is open.
    pub fn bots_connector_open(&self) -> Option<ConnectorKind> {
        self.automation.bots.connector_open
    }

    /// The Telegram pairing code of the selected bot (`pair NNNNNN`).
    pub fn bots_telegram_claim_code(&self) -> Option<String> {
        let bot = self.automation.bots.selected_bot()?;
        if self.automation.bots.scene {
            // Scenes show a fixed code: the real one is random per issue.
            return Some("pair 123456".to_owned());
        }
        Some(self.automation.bots.hub.telegram_claim_code(&bot.id))
    }

    /// Run the one-click setup step a connector's form offers.
    pub fn bots_run_connector_setup(&mut self, step: SetupKind) {
        match step {
            SetupKind::SlackApp => {
                self.bots_create_slack_app();
            }
        }
    }

    /// Create a Slack app from the generated manifest using the configuration token in the
    /// connector form (or the saved one). The app id and install URL are reported in the note.
    pub fn bots_create_slack_app(&mut self) -> bool {
        let Some(bot) = self.automation.bots.selected_bot().cloned() else {
            return false;
        };
        let bot_id = bot.id.clone();
        let mut token = self
            .app
            .settings_ui
            .text(SettingsField::BotTokenC)
            .trim()
            .to_owned();
        if token.is_empty() {
            token = self
                .automation
                .bots
                .secrets
                .get(
                    secrets::SERVICE,
                    &secrets::account(&bot_id, ConnectorKind::Slack.slug(), "config_token"),
                )
                .ok()
                .flatten()
                .unwrap_or_default();
        }
        if token.is_empty() {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.paste_the_slack_configuration_token_xoxe",
            ));
            return false;
        }
        let endpoint = bot
            .connector(ConnectorKind::Slack)
            .map(|config| config.endpoint.clone())
            .unwrap_or_default();
        let manifest = lumen_bots::slack_setup::manifest_for(
            &bot.name,
            &format!("{} - an AI teammate", bot.name),
        );
        self.spawn_task(
            "Slack app",
            move || lumen_bots::slack_setup::create_app(&endpoint, &token, &manifest, true),
            move |state, result| match result {
                Ok(app) => {
                    if let Some(app_token) = &app.app_token {
                        let _ = state.automation.bots.secrets.put(
                            secrets::SERVICE,
                            &secrets::account(&bot_id, ConnectorKind::Slack.slug(), "app_token"),
                            app_token,
                        );
                    }
                    state.settings_note(lumen_i18n::tr_with(
                        "korean.msg.created_slack_app_open_to_install_it_the",
                        &[("a1", &app.app_id), ("a2", &app.authorize_url)],
                    ));
                }
                Err(err) => state.settings_note(lumen_i18n::tr_with(
                    "korean.msg.slack_app_not_created",
                    &[("err", &err)],
                )),
            },
        );
        true
    }

    pub fn bots_set_pr_watch(&mut self, on: bool) {
        self.bots_edit(|bot| bot.pr_watch.enabled = on);
    }

    pub fn bots_commit_pr_repos(&mut self) {
        let repos = split_list(self.app.settings_ui.text(SettingsField::BotPrRepos));
        if repos
            .iter()
            .any(|repo| repo.matches('/').count() != 1 || repo.contains(".."))
        {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.repositories_must_look_like_owner_name",
            ));
            return;
        }
        self.bots_edit(|bot| bot.pr_watch.repos = repos);
    }

    /// Store a pull-request polling token (empty clears it).
    pub fn bots_set_pr_token(&mut self, token: &str) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let account = secrets::account(&bot_id, "pr_watch", "token");
        let token = token.trim();
        if token.is_empty() {
            let _ = self
                .automation
                .bots
                .secrets
                .delete(secrets::SERVICE, &account);
            self.settings_note(lumen_i18n::tr("korean.msg.pull_request_token_cleared"));
        } else if self
            .automation
            .bots
            .secrets
            .put(secrets::SERVICE, &account, token)
            .is_ok()
        {
            self.settings_note(lumen_i18n::tr("korean.msg.pull_request_token_saved"));
        }
    }

    // ---- webhooks --------------------------------------------------------------------------

    /// The companion path a provider posts to.
    #[must_use]
    pub fn bots_webhook_path(&self, bot: &Bot, hook: &WebhookConfig) -> String {
        format!("/api/bots/webhooks/{}/{}", bot.id, hook.id)
    }

    /// The full address of a hook: the companion's reachable one when there is one, else this
    /// computer's. Neither is on the public internet by itself.
    #[must_use]
    pub fn bots_webhook_url(&self, bot: &Bot, hook: &WebhookConfig) -> String {
        let mobile = &self.app.settings_ui.mobile;
        let base = mobile
            .share_base_url()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", mobile.port()));
        format!("{base}{}", self.bots_webhook_path(bot, hook))
    }

    pub fn bots_copy_webhook_url(&mut self, url: &str) {
        self.copy_text(url, &lumen_i18n::tr("phone.webhook_address"));
    }

    /// Add a webhook for the open bot using the signing secret in the field.
    pub fn bots_add_webhook(&mut self, provider: WebhookProvider) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        let secret = self
            .app
            .settings_ui
            .text(SettingsField::BotWebhookSecret)
            .trim()
            .to_owned();
        if secret.len() < 8 {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.enter_a_signing_secret_of_at_least_8_cha",
            ));
            return;
        }
        let hook_id = lumen_bots::webhooks::new_hook_id();
        if self
            .automation
            .bots
            .secrets
            .put(
                secrets::SERVICE,
                &secrets::account(&bot_id, "webhook", &hook_id),
                &secret,
            )
            .is_err()
        {
            self.settings_note(lumen_i18n::tr("korean.msg.cannot_save_the_secret"));
            return;
        }
        self.settings_set_text(SettingsField::BotWebhookSecret, "");
        self.bots_edit(|bot| {
            bot.webhooks.push(WebhookConfig {
                id: hook_id.clone(),
                provider,
                enabled: true,
                events: Vec::new(),
            });
        });
        self.settings_note(lumen_i18n::tr_with(
            "korean.msg.webhook_added_posts_to_api_bots_webhooks",
            &[
                ("provider", &provider.title()),
                ("bot_id", &bot_id),
                ("hook_id", &hook_id),
            ],
        ));
    }

    pub fn bots_remove_webhook(&mut self, hook_id: &str) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotWebhookRemove(hook_id.to_owned())) {
            return;
        }
        let _ = self.automation.bots.secrets.delete(
            secrets::SERVICE,
            &secrets::account(&bot_id, "webhook", hook_id),
        );
        self.bots_edit(|bot| bot.webhooks.retain(|hook| hook.id != hook_id));
    }

    // ---- connectors ------------------------------------------------------------------------

    /// Open or close the setup form of a connector; opening fills the allow-list fields.
    pub fn bots_toggle_connector_form(&mut self, kind: ConnectorKind) {
        if self.automation.bots.connector_open == Some(kind) {
            self.automation.bots.connector_open = None;
            return;
        }
        self.automation.bots.connector_open = Some(kind);
        let config = self
            .automation
            .bots
            .selected_bot()
            .and_then(|bot| bot.connector(kind).cloned())
            .unwrap_or_else(|| ConnectorConfig::new(kind));
        self.settings_set_text(SettingsField::BotChats, &config.allowed_chats.join(", "));
        self.settings_set_text(SettingsField::BotUsers, &config.allowed_users.join(", "));
        self.settings_set_text(SettingsField::BotTokenA, "");
        self.settings_set_text(SettingsField::BotTokenB, "");
        self.settings_set_text(SettingsField::BotTokenC, "");
    }

    /// Save the connector form: new tokens go to the secret store, the allow-lists to the bot.
    pub fn bots_save_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        for (field_id, (name, _)) in [
            SettingsField::BotTokenA,
            SettingsField::BotTokenB,
            SettingsField::BotTokenC,
        ]
        .into_iter()
        .zip(kind.secret_fields())
        {
            let value = self.app.settings_ui.text(field_id).trim().to_owned();
            if !value.is_empty() {
                let _ = self.automation.bots.secrets.put(
                    secrets::SERVICE,
                    &secrets::account(&bot_id, kind.slug(), name),
                    &value,
                );
                self.settings_set_text(field_id, "");
            }
        }
        let has_token = kind
            .secret_fields()
            .iter()
            .any(|(name, _)| self.bots_has_secret(&bot_id, kind, name));
        if !has_token && !kind.secret_fields().is_empty() {
            self.settings_note(lumen_i18n::tr("korean.msg.paste_the_token_first_then_save"));
            return;
        }
        let chats = split_list(self.app.settings_ui.text(SettingsField::BotChats));
        let users = split_list(self.app.settings_ui.text(SettingsField::BotUsers));
        self.bots_edit(|bot| {
            let config = bot.ensure_connector(kind);
            config.enabled = true;
            config.allowed_chats = chats;
            config.allowed_users = users;
        });
        self.automation.bots.restart_host(&bot_id);
        self.automation.bots.sync();
    }

    /// Point a connector at another API base (a self-hosted gateway). Only `https`, or `http` on
    /// this computer, is accepted. An empty text restores the real service.
    #[cfg(test)]
    pub fn bots_set_connector_endpoint(&mut self, kind: ConnectorKind, url: &str) -> bool {
        let url = url.trim().trim_end_matches('/').to_owned();
        if !url.is_empty() && lumen_bots::connector::validate_endpoint(&url).is_err() {
            self.settings_note(lumen_i18n::tr(
                "korean.msg.an_endpoint_must_be_https_or_http_on_thi",
            ));
            return false;
        }
        self.bots_edit(|bot| bot.ensure_connector(kind).endpoint = url);
        true
    }

    /// Remove a connector and its saved tokens.
    pub fn bots_remove_connector(&mut self, kind: ConnectorKind) {
        let Some(bot_id) = self.automation.bots.selected.clone() else {
            return;
        };
        if !self.settings_confirm(Confirm::BotConnectorRemove(format!(
            "{bot_id}/{}",
            kind.slug()
        ))) {
            return;
        }
        for (name, _) in kind.secret_fields() {
            let _ = self.automation.bots.secrets.delete(
                secrets::SERVICE,
                &secrets::account(&bot_id, kind.slug(), name),
            );
        }
        self.bots_edit(|bot| bot.connectors.retain(|c| c.kind != kind));
        self.automation.bots.connector_open = None;
    }

    /// Allow the person behind an access request.
    pub fn bots_allow_request(&mut self, request: &AccessRequest) {
        let (kind, user, bot_id) = (
            request.connector,
            request.user.clone(),
            request.bot_id.clone(),
        );
        if let Some(bot) = self
            .automation
            .bots
            .bots
            .iter_mut()
            .find(|bot| bot.id == bot_id)
        {
            let config = bot.ensure_connector(kind);
            if !config.allowed_users.contains(&user) {
                config.allowed_users.push(user.clone());
            }
        }
        self.automation
            .bots
            .hub
            .resolve_access(&bot_id, kind, &user);
        self.automation.bots.save_bots();
        self.automation.bots.restart_host(&bot_id);
        self.automation.bots.sync();
    }

    /// Decline the person behind an access request without allowing them.
    pub fn bots_deny_request(&mut self, request: &AccessRequest) {
        let (kind, user, bot_id) = (
            request.connector,
            request.user.clone(),
            request.bot_id.clone(),
        );
        self.automation
            .bots
            .hub
            .resolve_access(&bot_id, kind, &user);
        self.automation.bots.save_bots();
        self.automation.bots.sync();
    }
}
