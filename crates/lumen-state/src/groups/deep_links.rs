//! Rate limiting of opened deep links.

/// The recently opened deep links.
#[derive(Debug, Default)]
pub(crate) struct DeepLinkState {
    /// Recent deep links as `(canonical link, unix seconds)` for dedupe and burst limits.
    pub(crate) recent_links: Vec<(String, u64)>,
}
