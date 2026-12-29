//! Privacy pane: where secrets are stored, and the consented move of plaintext provider keys into the
//! secret store.

use std::sync::Arc;

use lumen_common::secrets::{
    MigrationCandidate, SecretStore, StoreStatus, apply_migration, scan_provider_config,
};

use super::Confirm;
use crate::State;

impl State {
    /// Load the secret store status and count plaintext provider keys, off the UI thread.
    pub(crate) fn refresh_secret_status(&mut self) {
        if self.app.settings_ui.privacy.secrets_loading {
            return;
        }
        self.app.settings_ui.privacy.secrets_loading = true;
        let dir = self.host.data_dir.clone();
        let config = self.accounts_path();
        let known = self.app.settings_ui.integrations.store.clone();
        self.spawn_task(
            crate::i18n::tr("korean.msg.checking_secret_storage"),
            move || {
                let store = known.unwrap_or_else(|| Arc::new(SecretStore::open(&dir)));
                let status = store.status();
                let candidates = scan_provider_config(&config).len();
                (store, status, candidates)
            },
            |state, (store, status, candidates): (Arc<SecretStore>, StoreStatus, usize)| {
                state.app.settings_ui.integrations.store = Some(store);
                let privacy = &mut state.app.settings_ui.privacy;
                privacy.secrets = Some(status);
                privacy.plaintext_keys = candidates;
                privacy.secrets_loading = false;
            },
        );
    }

    /// Move plaintext provider keys into the secret store. The first press arms the button; the
    /// second one (within the confirm window) performs the move.
    pub fn privacy_migrate_keys(&mut self) {
        if self.app.settings_ui.privacy.plaintext_keys == 0 {
            self.settings_note(crate::i18n::tr("state.settings.no_plaintext_keys"));
            return;
        }
        if !self.settings_confirm(Confirm::MigrateSecrets) {
            return;
        }
        let dir = self.host.data_dir.clone();
        let config = self.accounts_path();
        let known = self.app.settings_ui.integrations.store.clone();
        self.spawn_task(
            crate::i18n::tr("korean.msg.moving_provider_keys"),
            move || {
                let store = known.unwrap_or_else(|| Arc::new(SecretStore::open(&dir)));
                let candidates: Vec<MigrationCandidate> = scan_provider_config(&config);
                let result = apply_migration(&store, &config, &candidates);
                (
                    store,
                    result
                        .map(|report| report.moved)
                        .map_err(|err| err.to_string()),
                )
            },
            |state, (store, result): (Arc<SecretStore>, Result<usize, String>)| {
                state.app.settings_ui.integrations.store = Some(store);
                state.app.settings_ui.privacy.secrets_loading = false;
                match result {
                    Ok(moved) => {
                        state.accounts_reload();
                        state.settings_note(crate::i18n::tr_args(
                            "a11y_i18n.plural.state.settings.keys_moved",
                            &[("count", crate::i18n::Arg::Usize(moved))],
                        ));
                    }
                    Err(message) => state.settings_note(message),
                }
                state.refresh_secret_status();
            },
        );
    }
}
