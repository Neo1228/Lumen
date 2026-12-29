//! A11yI18n: this owner's own view modules.
//!
//! Only the A11yI18n owner edits this file and the `a11y_i18n_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `a11y_i18n_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`crates/lumen-i18n/src/parts/a11y_i18n.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.
