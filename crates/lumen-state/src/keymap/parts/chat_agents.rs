//! ChatAgents: new keyboard shortcuts. See [`super`] for the format.
//!
//! Only the ChatAgents owner edits this file. Add one row per shortcut, shaped like this:
//!
//! ```ignore
//! PartAction {
//!     def: bindable("chat_agents.toggle", "Toggle the panel", Category::Global, &["Mod+Alt+P"], &["Mod+Alt+P"]),
//!     run: |state| state.toggle_the_panel(),
//! },
//! ```

use super::PartAction;
use crate::keymap::table::{Category, Scope, bindable};

pub(super) const ACTIONS: &[PartAction] = &[
    PartAction {
        def: bindable(
            "approval.approve",
            "Approve pending tool call",
            Category::Global,
            &["Mod+Enter"],
            &["Mod+Enter"],
        )
        .scope(Scope::Approval)
        .palette("approve_pending"),
        run: |state| state.decide_pending_approval(true),
    },
    PartAction {
        def: bindable(
            "approval.deny",
            "Deny pending tool call",
            Category::Global,
            &["Mod+Backspace"],
            &["Mod+Backspace"],
        )
        .scope(Scope::Approval)
        .palette("deny_pending"),
        run: |state| state.decide_pending_approval(false),
    },
    PartAction {
        def: bindable(
            "attention.next",
            "Go to next agent that needs you",
            Category::Global,
            &["Mod+Alt+U"],
            &["Mod+Alt+U"],
        )
        .palette("next_waiting"),
        run: |state| state.next_waiting_agent(),
    },
];
