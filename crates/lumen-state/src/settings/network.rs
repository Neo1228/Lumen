//! What Settings says about outgoing connections beyond the proxy fields.

use crate::State;

impl State {
    /// One line naming `SSL_CERT_FILE` or `SSL_CERT_DIR` when it replaces the system's
    /// certificate store.
    #[must_use]
    pub fn certificate_override_notice(&self) -> Option<String> {
        let replaced = lumen_common::net_trust::cert_override()?;
        let sources = replaced.sources();
        let args = [("sources", lumen_i18n::Arg::Str(&sources))];
        Some(lumen_i18n::text_args(
            lumen_i18n::current(),
            "settings_a.advanced.cert_override",
            &args,
        ))
    }
}
