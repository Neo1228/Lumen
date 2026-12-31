//! The `hooks` contribution point: the events a plugin takes, and what a missing answer means.

use super::fields::{Obj, Res, field, only_keys, opt_enum};
use crate::hook_gate::PRE_TOOL_EVENT;

/// Events a plugin can hook. The first asks it before a tool call; the others tell it about
/// something that already happened.
pub(crate) const HOOK_EVENTS: [&str; 6] = [
    PRE_TOOL_EVENT,
    "on_agent_complete",
    "on_turn_complete",
    "on_git_output",
    "on_worktree_checkpoint",
    "on_worktree_created",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub event: String,
    pub on_error: OnError,
}

/// What happens to a tool call when the plugin that judges it gives no usable answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnError {
    /// The call goes on and the user is told.
    #[default]
    Pass,
    /// The call is refused.
    Deny,
}

impl OnError {
    pub(crate) const NAMES: [&str; 2] = ["pass", "deny"];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Deny => "deny",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "pass" => Some(Self::Pass),
            "deny" => Some(Self::Deny),
            _ => None,
        }
    }
}

pub(super) fn hook(obj: &Obj, at: &str) -> Res<Hook> {
    only_keys(obj, &["event", "onError"], at)?;
    let event = opt_enum(obj, "event", at, &HOOK_EVENTS)?
        .ok_or_else(|| format!("{}: required", field(at, "event")))?;
    let on_error = opt_enum(obj, "onError", at, &OnError::NAMES)?
        .and_then(|name| OnError::parse(&name))
        .unwrap_or_default();
    if on_error == OnError::Deny && event != PRE_TOOL_EVENT {
        return Err(format!(
            "{}: \"deny\" has nothing to refuse, because {event} announces something that already \
             happened; only {PRE_TOOL_EVENT} takes it",
            field(at, "onError")
        ));
    }
    Ok(Hook { event, on_error })
}
