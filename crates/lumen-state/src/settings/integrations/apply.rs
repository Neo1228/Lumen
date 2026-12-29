//! Saving, testing and removing accounts.

use super::*;

pub(super) fn status_to_state(status: &Result<AuthStatus, String>) -> (Chip, ProviderState) {
    match status {
        Ok(ok) if ok.connected => (
            Chip::Connected,
            ProviderState {
                checked: Some(Chip::Connected),
                user: ok.user.clone(),
                scopes: ok.scopes.clone(),
                rate: ok
                    .rate_limit
                    .as_ref()
                    .map(|limit| limit.summary(now_secs()))
                    .unwrap_or_default(),
                detail: ok.api_version.clone(),
                ..ProviderState::default()
            },
        ),
        Ok(_) => (
            Chip::Rejected,
            ProviderState {
                checked: Some(Chip::Rejected),
                detail: lumen_i18n::tr("korean.msg.the_host_rejected_the_token"),
                ..ProviderState::default()
            },
        ),
        Err(message) => (
            Chip::Unreachable,
            ProviderState {
                checked: Some(Chip::Unreachable),
                detail: message.clone(),
                ..ProviderState::default()
            },
        ),
    }
}

pub(super) fn open_store(
    existing: Option<Arc<SecretStore>>,
    dir: &std::path::Path,
) -> Arc<SecretStore> {
    existing.unwrap_or_else(|| Arc::new(SecretStore::open(dir)))
}

impl State {
    pub(super) fn integrations_form_account(&self, provider: Provider) -> Account {
        let ui = &self.app.settings_ui;
        let text = |field| ui.text(field).trim().to_owned();
        let url = text(SettingsField::IntegrationUrl);
        let user = text(SettingsField::IntegrationUser);
        let existing = ui
            .integrations
            .editing
            .as_ref()
            .and_then(|id| ui.integrations.book.of(provider).find(|a| &a.id == id));
        let id = existing.map_or_else(
            || {
                let seed = if url.is_empty() {
                    provider.id().to_owned()
                } else {
                    lumen_integrations::accounts::host_of(&url)
                };
                ui.integrations.book.fresh_id(provider, &seed)
            },
            |a| a.id.clone(),
        );
        let auth = if user.is_empty() {
            AuthKind::Token
        } else {
            AuthKind::Basic
        };
        let label = existing.map_or_else(
            || {
                let host = lumen_integrations::accounts::host_of(&url);
                if host.is_empty() {
                    provider.label().to_owned()
                } else {
                    format!("{} {host}", provider.label())
                }
            },
            |a| a.label.clone(),
        );
        Account {
            id,
            provider: provider.id().to_owned(),
            label,
            base_url: url.trim_end_matches('/').to_owned(),
            user,
            workspace: text(SettingsField::IntegrationWorkspace),
            project: text(SettingsField::IntegrationProject),
            client_id: text(SettingsField::IntegrationClientId),
            auth,
            ..Account::default()
        }
    }

    /// Save the open form: test the token first, store it only when the host does not refuse it.
    pub fn integrations_save(&mut self, provider: Provider) {
        let account = self.integrations_form_account(provider);
        let typed = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationToken)
            .trim()
            .to_owned();
        let ui = &mut self.app.settings_ui.integrations;
        let editing = ui.editing.is_some();
        if typed.is_empty() && !editing {
            ui.note = lumen_i18n::tr_with("korean.msg.needs_a_token", &[("a1", &provider.label())]);
            return;
        }
        if !typed.is_empty()
            && let Some(problem) = connect::validation_problem(&account, &typed)
        {
            ui.note = problem;
            return;
        }
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        ui.note.clear();
        let dir = self.host.data_dir.clone();
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.spawn_task(
            format!("Connecting {}", provider.label()),
            move || {
                let store = open_store(store, &dir);
                let key = secret_account(&account);
                let secret = if typed.is_empty() {
                    match store.get(&key) {
                        Ok(Some(secret)) => secret,
                        _ => {
                            return Outcome {
                                provider,
                                book: None,
                                store,
                                status: Err(lumen_i18n::tr(
                                    "korean.msg.the_saved_token_is_missing_enter_it_agai",
                                )),
                                discarded: true,
                            };
                        }
                    }
                } else {
                    typed
                };
                let status = connect::test_connection(&account, &secret);
                if matches!(&status, Ok(ok) if !ok.connected) {
                    return Outcome {
                        provider,
                        book: None,
                        store,
                        status,
                        discarded: true,
                    };
                }
                let saved = store
                    .put(&key, &secret)
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        book.upsert(account.clone());
                        book.select(provider, &account.id);
                        book.save(&dir)
                    });
                match saved {
                    Ok(()) => Outcome {
                        provider,
                        book: Some(book),
                        store,
                        status,
                        discarded: false,
                    },
                    Err(message) => Outcome {
                        provider,
                        book: None,
                        store,
                        status: Err(message),
                        discarded: true,
                    },
                }
            },
            Self::integrations_apply,
        );
    }

    pub(super) fn integrations_apply(&mut self, outcome: Outcome) {
        let provider = outcome.provider;
        let (chip, mut next) = status_to_state(&outcome.status);
        let ui = &mut self.app.settings_ui.integrations;
        ui.busy = None;
        ui.store = Some(outcome.store);
        if let Some(old) = ui.providers.get(&provider) {
            next.cli_present = old.cli_present;
            next.cli_authed = old.cli_authed;
        }
        if outcome.discarded {
            ui.note = match &outcome.status {
                Ok(_) => lumen_i18n::tr_with(
                    "korean.msg.rejected_the_token_nothing_was_saved",
                    &[("a1", &provider.label())],
                ),
                Err(message) => message.clone(),
            };
            if ui.book.of(provider).next().is_none() {
                ui.providers.remove(&provider);
            }
            return;
        }
        if let Some(book) = outcome.book {
            let editing = book.selected(provider).map(|a| a.id.clone());
            ui.book = book;
            ui.editing = editing;
        }
        ui.note = match chip {
            Chip::Connected => lumen_i18n::tr_with(
                "korean.msg.connected_as",
                &[("a1", &provider.label()), ("a2", &next.user)],
            ),
            _ => lumen_i18n::tr_with(
                "korean.msg.saved_but_could_not_be_verified",
                &[("a1", &provider.label()), ("a2", &next.detail)],
            ),
        };
        ui.providers.insert(provider, next);
        self.settings_set_text(SettingsField::IntegrationToken, "");
    }

    /// Re-test the selected account of `provider`.
    pub fn integrations_test(&mut self, provider: Provider) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        let Some(account) = ui.book.selected(provider).cloned() else {
            ui.note = lumen_i18n::tr_with(
                "korean.msg.has_no_saved_account",
                &[("a1", &provider.label())],
            );
            return;
        };
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let store = ui.store.clone();
        self.spawn_task(
            format!("Testing {}", provider.label()),
            move || {
                let store = open_store(store, &dir);
                let credentials = StoredCredentials::new(&dir, Arc::clone(&store));
                let status = match credentials.credential(provider, "") {
                    Some(cred) if cred.account.id == account.id => {
                        connect::test_connection(&cred.account, &cred.secret)
                    }
                    Some(_) => Err(lumen_i18n::tr(
                        "korean.msg.the_saved_token_is_missing_enter_it_agai",
                    )),
                    None => Err(lumen_i18n::tr(
                        "korean.msg.the_saved_token_is_missing_enter_it_agai",
                    )),
                };
                Outcome {
                    provider,
                    book: None,
                    store,
                    status,
                    discarded: false,
                }
            },
            Self::integrations_apply,
        );
    }

    /// Remove the selected account of `provider` and its stored token.
    pub fn integrations_disconnect(&mut self, provider: Provider) {
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        let Some(account) = ui.book.selected(provider).cloned() else {
            return;
        };
        let key = secret_account(&account);
        let store = open_store(ui.store.clone(), &dir);
        let result = store.delete(&key);
        ui.store = Some(store);
        ui.book.remove(provider, &account.id);
        let saved = ui.book.save(&dir);
        ui.providers.entry(provider).and_modify(|p| {
            p.checked = None;
            p.user.clear();
            p.scopes.clear();
            p.rate.clear();
            p.detail.clear();
        });
        ui.editing = ui.book.selected(provider).map(|a| a.id.clone());
        ui.note = match result {
            Ok(()) => format!("{} disconnected.", provider.label()),
            Err(err) => lumen_i18n::tr_with(
                "korean.msg.disconnected_but_the_token_could_not_be",
                &[("a1", &provider.label()), ("err", &err)],
            ),
        };
        let selected = ui.book.selected(provider).cloned();
        self.integrations_fill_form(provider, selected.as_ref());
        self.report_save(saved);
    }

    /// Enter in one of the setup fields saves the open form.
    pub(crate) fn integrations_submit_field(&mut self) {
        if let Some(provider) = self.app.settings_ui.integrations.expanded {
            self.integrations_save(provider);
        }
    }
}
