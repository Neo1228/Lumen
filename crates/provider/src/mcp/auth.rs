//! Where signed-in MCP tokens come from. The host owns the sign-in; this crate only asks for the
//! token of a server's URL when it is about to connect or to hand the server to an agent CLI.

use std::sync::{Arc, PoisonError, RwLock};

use super::McpServerConfig;

/// The current access token for the server at a URL, if the user signed in to it. May block (a
/// refresh), so it is only called off the UI thread.
pub type BearerSource = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Held by a test that sets the source, which is one for the process.
#[cfg(test)]
pub(crate) static TEST_SOURCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

static SOURCE: RwLock<Option<BearerSource>> = RwLock::new(None);

/// Use `source` for every later connection.
pub fn set_mcp_bearer_source(source: BearerSource) {
    *SOURCE.write().unwrap_or_else(PoisonError::into_inner) = Some(source);
}

/// The token for `config`: none for a command server or when a key header is already set.
pub(crate) fn bearer_for(config: &McpServerConfig) -> Option<String> {
    let url = config.url.as_deref()?;
    if config
        .headers
        .keys()
        .any(|name| name.eq_ignore_ascii_case("authorization"))
    {
        return None;
    }
    let source = SOURCE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()?;
    source(url)
}
