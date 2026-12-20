//! SidebarHome: this owner's own view modules.
//!
//! Only the SidebarHome owner edits this file and the `sidebar_home_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `sidebar_home_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`i18n/parts/sidebar_home.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.

#[allow(
    dead_code,
    reason = "called from the chat intro once the hook of fixup.d/sidebar_home-landing-hook.md lands"
)]
pub(in crate::view) mod landing;
pub(in crate::view) mod onboarding_steps;
