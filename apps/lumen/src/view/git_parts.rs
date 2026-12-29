//! Git: this owner's own view modules.
//!
//! Only the Git owner edits this file and the `git_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `git_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`crates/lumen-i18n/src/parts/git.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.
