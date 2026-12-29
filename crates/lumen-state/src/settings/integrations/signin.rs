//! CLI, device-code and browser sign-in.

use super::*;

/// How long the loopback listener waits for the browser redirect.
pub(super) const OAUTH_TIMEOUT: Duration = Duration::from_secs(300);

impl State {
    /// Copy the token the provider's CLI holds (`gh auth token`) into the secret store.
    pub fn integrations_use_cli(&mut self, provider: Provider) {
        let Some(cli) = provider.spec().cli else {
            return;
        };
        if provider != Provider::GitHub {
            self.app.settings_ui.integrations.note =
                lumen_i18n::tr("korean.msg.glab_keeps_its_own_token_paste_a_persona").to_owned();
            return;
        }
        let host = lumen_integrations::accounts::host_of(
            self.app
                .settings_ui
                .text(SettingsField::IntegrationUrl)
                .trim(),
        );
        let dir = self.host.data_dir.clone();
        let ui = &mut self.app.settings_ui.integrations;
        if ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        let base = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationUrl)
            .trim()
            .trim_end_matches('/')
            .to_owned();
        self.spawn_task(
            lumen_i18n::tr("korean.msg.reading_the_gh_token"),
            move || {
                let store = open_store(store, &dir);
                let token = match cli_token(cli, &host) {
                    Ok(token) => token,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let id = book.fresh_id(provider, if host.is_empty() { "gh" } else { &host });
                let account = Account {
                    id,
                    provider: provider.id().to_owned(),
                    label: if host.is_empty() {
                        lumen_i18n::tr("korean.msg.github_gh")
                    } else {
                        lumen_i18n::tr_with("korean.msg.github_gh_2", &[("host", &host)])
                    },
                    base_url: base,
                    auth: AuthKind::Cli,
                    ..Account::default()
                };
                let status = connect::test_connection(&account, &token);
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
                    .put(&secret_account(&account), &token)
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

    /// Begin the device sign-in (GitHub, GitLab) with the client id in the form.
    pub fn integrations_device_start(&mut self, provider: Provider) {
        let host = match provider {
            Provider::GitHub => DeviceHost::GitHub,
            Provider::GitLab => DeviceHost::GitLab,
            _ => return,
        };
        let client_id = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationClientId)
            .trim()
            .to_owned();
        let url = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationUrl)
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let ui = &mut self.app.settings_ui.integrations;
        if client_id.is_empty() {
            ui.note = lumen_i18n::tr("korean.msg.enter_the_oauth_app_s_client_id_first_th");
            return;
        }
        if ui.device.is_some() || ui.busy.is_some() {
            return;
        }
        ui.busy = Some(provider);
        let base = if url.is_empty() {
            provider.default_base().to_owned()
        } else {
            url.clone()
        };
        let flow = DeviceFlow {
            host,
            base,
            client_id: client_id.clone(),
            scope: if provider == Provider::GitHub {
                "repo read:org".to_owned()
            } else {
                "api".to_owned()
            },
        };
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.starting_sign_in", &[("a1", &provider.label())]),
            move || {
                flow.start()
                    .map(|code| (flow, code))
                    .map_err(|e| e.to_string())
            },
            move |state, result| match result {
                Ok((flow, code)) => {
                    state.integrations_device_wait(provider, flow, code, url, client_id)
                }
                Err(message) => {
                    let ui = &mut state.app.settings_ui.integrations;
                    ui.busy = None;
                    ui.note = message;
                }
            },
        );
    }

    pub(super) fn integrations_device_wait(
        &mut self,
        provider: Provider,
        flow: DeviceFlow,
        code: DeviceCode,
        url: String,
        client_id: String,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let target = code
            .verification_uri_complete
            .clone()
            .unwrap_or_else(|| code.verification_uri.clone());
        let ui = &mut self.app.settings_ui.integrations;
        ui.device = Some(DeviceUi {
            provider,
            user_code: code.user_code.clone(),
            uri: target.clone(),
            cancel: Arc::clone(&cancel),
        });
        ui.note = lumen_i18n::tr_with(
            "korean.msg.open_and_enter",
            &[("a1", &code.verification_uri), ("a2", &code.user_code)],
        );
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.integrations_open_url(&target);
        let dir = self.host.data_dir.clone();
        self.spawn_task(
            lumen_i18n::tr_with(
                "korean.msg.waiting_for_sign_in",
                &[("a1", &provider.label())],
            ),
            move || {
                let token = flow
                    .wait(
                        &code,
                        &mut |wait| {
                            let end = std::time::Instant::now() + wait;
                            while std::time::Instant::now() < end && !cancel.load(Ordering::SeqCst)
                            {
                                std::thread::sleep(Duration::from_millis(200));
                            }
                        },
                        &|| cancel.load(Ordering::SeqCst),
                    )
                    .map_err(|e| e.to_string());
                let store = open_store(store, &dir);
                let token: TokenSet = match token {
                    Ok(token) => token,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let host = lumen_integrations::accounts::host_of(&url);
                let account = Account {
                    id: book.fresh_id(
                        provider,
                        if host.is_empty() {
                            provider.id()
                        } else {
                            &host
                        },
                    ),
                    provider: provider.id().to_owned(),
                    label: lumen_i18n::tr_with(
                        "korean.msg.device_sign_in",
                        &[("a1", &provider.label())],
                    ),
                    base_url: url,
                    client_id,
                    auth: AuthKind::OAuth,
                    ..Account::default()
                };
                let status = connect::test_connection(&account, &token.access_token);
                let saved = store
                    .put(&secret_account(&account), &token.access_token)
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
            |state, outcome| {
                state.app.settings_ui.integrations.device = None;
                state.integrations_apply(outcome);
            },
        );
    }

    /// Stop a device or browser sign-in in progress.
    pub fn integrations_cancel_signin(&mut self) {
        if let Some(device) = &self.app.settings_ui.integrations.device {
            device.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Open the device verification page again.
    pub fn integrations_open_verification(&mut self) {
        if let Some(uri) = self
            .app
            .settings_ui
            .integrations
            .device
            .as_ref()
            .map(|d| d.uri.clone())
        {
            self.integrations_open_url(&uri);
        }
    }

    pub(super) fn integrations_open_url(&mut self, url: &str) {
        self.app
            .settings_ui
            .integrations
            .opened
            .push(url.to_owned());
        #[cfg(not(test))]
        {
            let _ = crate::os::open_in_browser(url);
        }
    }

    /// Linear OAuth (authorization code with PKCE) using the client id in the form.
    pub fn integrations_linear_oauth(&mut self) {
        let client_id = self
            .app
            .settings_ui
            .text(SettingsField::IntegrationClientId)
            .trim()
            .to_owned();
        if client_id.is_empty() {
            self.app.settings_ui.integrations.note =
                lumen_i18n::tr("korean.msg.enter_the_linear_oauth_app_s_client_id_f");
            return;
        }
        self.integrations_oauth_with(CodeFlow::linear(&client_id), String::new());
    }

    /// Browser sign-in against explicit endpoints (production uses Linear's; tests use a stub).
    pub(crate) fn integrations_oauth_with(&mut self, flow: CodeFlow, api_base: String) {
        let client_id = flow.client_id.clone();
        let ui = &mut self.app.settings_ui.integrations;
        if ui.busy.is_some() {
            return;
        }
        let listener = match Loopback::bind() {
            Ok(listener) => listener,
            Err(err) => {
                ui.note = lumen_i18n::error_text::localize(&err.to_string());
                return;
            }
        };
        let redirect = listener.redirect_uri();
        let pkce = Pkce::generate();
        let state_token =
            lumen_common::hash::sha256_hex(format!("{}{}", now_secs(), pkce.challenge).as_bytes())
                [..32]
                .to_owned();
        let url = flow.authorize(&redirect, &state_token, &pkce);
        self.integrations_open_url(&url);
        let ui = &mut self.app.settings_ui.integrations;
        ui.busy = Some(Provider::Linear);
        ui.note = lumen_i18n::tr("korean.msg.finish_signing_in_to_linear_in_your_brow");
        let cancel = Arc::new(AtomicBool::new(false));
        ui.device = Some(DeviceUi {
            provider: Provider::Linear,
            user_code: String::new(),
            uri: url,
            cancel: Arc::clone(&cancel),
        });
        let dir = self.host.data_dir.clone();
        let store = ui.store.clone();
        let mut book = ui.book.clone();
        self.spawn_task(
            lumen_i18n::tr("korean.msg.waiting_for_linear_sign_in"),
            move || {
                let store = open_store(store, &dir);
                let provider = Provider::Linear;
                let tokens = listener
                    .wait(&state_token, OAUTH_TIMEOUT, &|| {
                        cancel.load(Ordering::SeqCst)
                    })
                    .and_then(|callback| flow.exchange(&callback.code, &redirect, &pkce))
                    .map_err(|e| e.to_string());
                let tokens = match tokens {
                    Ok(tokens) => tokens,
                    Err(message) => {
                        return Outcome {
                            provider,
                            book: None,
                            store,
                            status: Err(message),
                            discarded: true,
                        };
                    }
                };
                let account = Account {
                    id: book.fresh_id(provider, "oauth"),
                    provider: provider.id().to_owned(),
                    label: lumen_i18n::tr("korean.msg.linear_oauth"),
                    base_url: api_base,
                    client_id,
                    auth: AuthKind::OAuth,
                    token_url: flow.token_url.clone(),
                    expires_at: tokens
                        .expires_in
                        .map_or(0, |seconds| now_secs().saturating_add(seconds)),
                    ..Account::default()
                };
                let key = secret_account(&account);
                let mut saved = store
                    .put(&key, &tokens.access_token)
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                if let (Ok(_), Some(refresh)) = (&saved, &tokens.refresh_token) {
                    saved = store
                        .put(&format!("{key}:refresh"), refresh)
                        .map(|_| ())
                        .map_err(|e| e.to_string());
                }
                let status = connect::test_connection(&account, &tokens.access_token);
                let saved = saved.and_then(|()| {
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
            |state, outcome| {
                state.app.settings_ui.integrations.device = None;
                state.integrations_apply(outcome);
            },
        );
    }
}
