//! ChatAgents: this owner's own modules and state in `lumen-state`.
//!
//! Only the ChatAgents owner edits this file and the `chat_agents_parts/` directory. Declare new modules with
//! `mod name;` (the file is `chat_agents_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::chat_agents_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.chat_agents`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
