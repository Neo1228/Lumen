//! Inbox filter chips.

use super::*;

/// Inbox filter chips. `All` is the default and keeps row indices unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InboxFilter {
    #[default]
    All,
    Unread,
    Turn,
    Agent,
    Approval,
    Job,
    Error,
}

impl InboxFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Unread,
        Self::Turn,
        Self::Agent,
        Self::Approval,
        Self::Job,
        Self::Error,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Unread => "unread",
            Self::Turn => "turn",
            Self::Agent => "agent",
            Self::Approval => "approval",
            Self::Job => "job",
            Self::Error => "error",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Unread => "Unread",
            Self::Turn => "Turns",
            Self::Agent => "Agents",
            Self::Approval => "Approvals",
            Self::Job => "Jobs",
            Self::Error => "Errors",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL.into_iter().find(|filter| {
            filter.key().eq_ignore_ascii_case(text) || filter.label().eq_ignore_ascii_case(text)
        })
    }

    pub(crate) fn matches(self, entry: &InboxEntry) -> bool {
        match self {
            Self::All => true,
            Self::Unread => !entry.read,
            Self::Turn => entry.kind == "turn",
            Self::Agent => entry.kind == "agent",
            Self::Approval => entry.kind == "approval",
            Self::Job => entry.kind == "job",
            Self::Error => entry.kind == "error",
        }
    }
}
