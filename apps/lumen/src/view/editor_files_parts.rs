//! EditorFiles: this owner's own view modules.
//!
//! Only the EditorFiles owner edits this file and the `editor_files_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `editor_files_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`crates/lumen-i18n/src/parts/editor_files.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.
