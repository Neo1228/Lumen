//! PlatformCli: this owner's own modules and state in `lumen-state`.
//!
//! Only the PlatformCli owner edits this file and the `platform_cli_parts/` directory. Declare new modules with
//! `mod name;` (the file is `platform_cli_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::platform_cli_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.platform_cli`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {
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
