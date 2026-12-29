//! What opened deep links left for their pages.

/// Deep links waiting for their page, and the recent ones for rate limiting.
#[derive(Debug, Default)]
pub(crate) struct DeepLinkState {
    /// Latest unopened skill share id from a deep link.
    pub(crate) pending_skill_share: Option<String>,
    /// Latest unopened bot share id from a deep link.
    pub(crate) pending_bot_share: Option<String>,
    /// Latest connector token per source (`github`/`linear`).
    pub(crate) pending_connector_tokens: Vec<(String, String)>,
    /// Latest bot access-request token.
    pub(crate) pending_access_request: Option<String>,
    /// Recent deep links as `(canonical link, unix seconds)` for dedupe and burst limits.
    pub(crate) recent_links: Vec<(String, u64)>,
}
