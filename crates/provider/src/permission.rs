//! What an agent may do without asking: the one setting behind the composer, the settings page,
//! the command line and the files on disk. Releases before it stored two, a mode and an approval
//! policy; [`Permission::from_old`] reads such a pair.

use crate::types::HarnessMode;

/// The approval policy of older releases. Still accepted on the command line and read from old
/// files, never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalMode {
    Auto,
    Ask,
    Deny,
}

impl ApprovalMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Ask, Self::Deny];

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "on" | "allow" => Some(Self::Auto),
            "ask" | "prompt" | "manual" => Some(Self::Ask),
            "deny" | "off" | "block" => Some(Self::Deny),
            _ => None,
        }
    }
}

/// What an agent may do without asking, from the strictest to the widest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    /// Whatever would ask is refused. Not among the offered values: it stands for the old
    /// "Block" policy, which nothing else is as strict as.
    Refuse,
    Plan,
    #[default]
    Ask,
    /// Ordinary file edits in the project run; everything else asks.
    Edit,
    /// Edits and commands run; what a rule marks for a person still asks.
    Auto,
    /// [`Self::Auto`], and the agent works outside the project and without its own sandbox.
    Full,
}

impl Permission {
    /// The values a person chooses from.
    pub const OFFERED: [Self; 5] = [Self::Plan, Self::Ask, Self::Edit, Self::Auto, Self::Full];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Refuse => "refuse",
            Self::Plan => "plan",
            Self::Ask => "ask",
            Self::Edit => "edit",
            Self::Auto => "auto",
            Self::Full => "full",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        [Self::Refuse]
            .into_iter()
            .chain(Self::OFFERED)
            .find(|value| value.as_str().eq_ignore_ascii_case(raw))
    }

    /// Text id of the name.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Refuse => "permission.value.refuse",
            Self::Plan => "permission.value.plan",
            Self::Ask => "permission.value.ask",
            Self::Edit => "permission.value.edit",
            Self::Auto => "permission.value.auto",
            Self::Full => "permission.value.full",
        }
    }

    /// Text id of the sentence that says what the value does.
    #[must_use]
    pub const fn desc_id(self) -> &'static str {
        match self {
            Self::Refuse => "permission.value.refuse_desc",
            Self::Plan => "permission.value.plan_desc",
            Self::Ask => "permission.value.ask_desc",
            Self::Edit => "permission.value.edit_desc",
            Self::Auto => "permission.value.auto_desc",
            Self::Full => "permission.value.full_desc",
        }
    }

    /// The value of an older release's mode and approval policy. Two pairs that share a value
    /// take the stricter reading: nothing runs unasked that the pair would not have run.
    #[must_use]
    pub const fn from_old(mode: HarnessMode, approval: ApprovalMode) -> Self {
        match (mode, approval) {
            (HarnessMode::Plan, _) => Self::Plan,
            (_, ApprovalMode::Deny) => Self::Refuse,
            (HarnessMode::Full, _) => Self::Full,
            (_, ApprovalMode::Auto) => Self::Auto,
            (HarnessMode::AcceptEdits, ApprovalMode::Ask) => Self::Edit,
            (HarnessMode::Build, ApprovalMode::Ask) => Self::Ask,
        }
    }

    /// The mode a turn under this value runs in.
    #[must_use]
    pub const fn mode(self) -> HarnessMode {
        match self {
            Self::Plan => HarnessMode::Plan,
            Self::Refuse | Self::Ask | Self::Auto => HarnessMode::Build,
            Self::Edit => HarnessMode::AcceptEdits,
            Self::Full => HarnessMode::Full,
        }
    }

    /// The approval policy this value carries, for flags and files that name only the mode.
    #[must_use]
    pub const fn approval(self) -> ApprovalMode {
        match self {
            Self::Refuse => ApprovalMode::Deny,
            Self::Auto => ApprovalMode::Auto,
            Self::Plan | Self::Ask | Self::Edit | Self::Full => ApprovalMode::Ask,
        }
    }

    /// This value with the mode an old flag or command names.
    #[must_use]
    pub const fn with_mode(self, mode: HarnessMode) -> Self {
        Self::from_old(mode, self.approval())
    }

    /// This value with the approval policy an old flag or command names.
    #[must_use]
    pub const fn with_approval(self, approval: ApprovalMode) -> Self {
        Self::from_old(self.mode(), approval)
    }

    /// The value for an agent that only reads, started by a chat under this one.
    #[must_use]
    pub const fn for_reader(self) -> Self {
        match self {
            Self::Refuse => Self::Refuse,
            _ => Self::Plan,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_survives_its_stored_name() {
        for value in Permission::OFFERED.into_iter().chain([Permission::Refuse]) {
            assert_eq!(Permission::parse(value.as_str()), Some(value));
            assert_eq!(
                Permission::from_old(value.mode(), value.approval()),
                value,
                "an old flag that changes nothing keeps {value:?}"
            );
        }
        // Words of the old settings are not values of this one.
        for old in ["build", "accept-edits", "deny", ""] {
            assert_eq!(Permission::parse(old), None, "{old}");
        }
    }
}
