//! ChatAgents: this owner's own view modules.
//!
//! Only the ChatAgents owner edits this file and the `chat_agents_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `chat_agents_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`crates/lumen-i18n/src/parts/chat_agents.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.
