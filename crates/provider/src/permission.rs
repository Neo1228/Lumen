//! What an agent may do without asking: the one setting behind the composer, the settings page,
//! the command line and the files on disk. Releases before it stored two, a mode and an approval
//! policy. [`Permission::from_store`] is the one reader of whatever a file holds of the three.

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
///
/// The order is the order of the variants: a value runs nothing unasked that a later one asks
/// about or refuses. The two refusing values are the exception, see [`Permission::within`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    /// Plan, and whatever would ask is refused. Not among the offered values, like
    /// [`Self::Block`]: the two stand for the old "Block" policy.
    Refuse,
    /// Whatever would ask is refused, outside the plan mode of the agent.
    Block,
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

    /// The offered values and, first, the two refusing ones that are not.
    pub const ALL: [Self; 7] = [
        Self::Refuse,
        Self::Block,
        Self::Plan,
        Self::Ask,
        Self::Edit,
        Self::Auto,
        Self::Full,
    ];

    /// The value of a store or file that holds `permission`, the older `mode` and `approval`,
    /// some of them or none (empty). Where they disagree the strictest wins: an older release
    /// may have written its pair after a newer one wrote the value, or the other way round. A
    /// word nobody knows is a choice that cannot be read, so it allows no more than asking.
    #[must_use]
    pub fn from_store(permission: &str, mode: &str, approval: &str) -> Self {
        let blank = |raw: &str| raw.trim().is_empty();
        let known = (!blank(permission)).then(|| Self::parse(permission).unwrap_or_default());
        let old = (!blank(mode) || !blank(approval)).then(|| {
            let (read_mode, read_approval) =
                (HarnessMode::parse(mode), ApprovalMode::parse(approval));
            let pair = Self::from_old(
                read_mode.unwrap_or(HarnessMode::Build),
                read_approval.unwrap_or(ApprovalMode::Ask),
            );
            let unread = (read_mode.is_none() && !blank(mode))
                || (read_approval.is_none() && !blank(approval));
            if unread { pair.min(Self::Ask) } else { pair }
        });
        match (known, old) {
            (Some(known), Some(old)) => known.within(old),
            (one, other) => one.or(other).unwrap_or_default(),
        }
    }

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Refuse => "refuse",
            Self::Block => "block",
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
        Self::ALL
            .into_iter()
            .find(|value| value.as_str().eq_ignore_ascii_case(raw))
    }

    /// Text id of the name.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Refuse | Self::Block => "permission.value.refuse",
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
            Self::Refuse | Self::Block => "permission.value.refuse_desc",
            Self::Plan => "permission.value.plan_desc",
            Self::Ask => "permission.value.ask_desc",
            Self::Edit => "permission.value.edit_desc",
            Self::Auto => "permission.value.auto_desc",
            Self::Full => "permission.value.full_desc",
        }
    }

    /// The value of an older release's mode and approval policy. A pair without a value of its
    /// own takes the one whose [`Self::pair`] does nothing unasked that the pair would not have.
    #[must_use]
    pub const fn from_old(mode: HarnessMode, approval: ApprovalMode) -> Self {
        match (mode, approval) {
            (HarnessMode::Plan, ApprovalMode::Deny) => Self::Refuse,
            (_, ApprovalMode::Deny) => Self::Block,
            (HarnessMode::Plan, _) => Self::Plan,
            (HarnessMode::Full, _) => Self::Full,
            (_, ApprovalMode::Auto) => Self::Auto,
            (HarnessMode::AcceptEdits, ApprovalMode::Ask) => Self::Edit,
            (HarnessMode::Build, ApprovalMode::Ask) => Self::Ask,
        }
    }

    /// The mode and the approval policy a turn under this value runs with. The one way from the
    /// choice to what runs: command line flags, the mode a host is sent, the MCP servers handed
    /// over and the hook all follow from the pair, as they did when the pair was the setting.
    ///
    /// [`Self::Full`] carries `Ask`. Older releases stored it with `ask` or `auto`, and only
    /// with `ask` does an agent that still asks in that mode get its question shown.
    #[must_use]
    pub const fn pair(self) -> (HarnessMode, ApprovalMode) {
        match self {
            Self::Refuse => (HarnessMode::Plan, ApprovalMode::Deny),
            Self::Block => (HarnessMode::Build, ApprovalMode::Deny),
            Self::Plan => (HarnessMode::Plan, ApprovalMode::Ask),
            Self::Ask => (HarnessMode::Build, ApprovalMode::Ask),
            Self::Edit => (HarnessMode::AcceptEdits, ApprovalMode::Ask),
            Self::Auto => (HarnessMode::Build, ApprovalMode::Auto),
            Self::Full => (HarnessMode::Full, ApprovalMode::Ask),
        }
    }

    /// The mode of [`Self::pair`].
    #[must_use]
    pub const fn mode(self) -> HarnessMode {
        self.pair().0
    }

    /// The approval policy of [`Self::pair`].
    #[must_use]
    pub const fn approval(self) -> ApprovalMode {
        self.pair().1
    }

    /// This value, held to what `limit` allows. Neither of the two refusing values is the
    /// stricter one for every agent: Codex runs commands in its read-only sandbox unasked in
    /// Plan, and starts MCP servers in Build. There the limit decides.
    #[must_use]
    pub fn within(self, limit: Self) -> Self {
        match (self, limit) {
            (Self::Refuse, Self::Block) => Self::Block,
            (Self::Block, Self::Plan) => Self::Refuse,
            _ => self.min(limit),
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_survives_its_stored_name() {
        for value in Permission::ALL {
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

    /// Whatever a store holds: the old pair, the value, both, neither, words nobody knows.
    #[test]
    fn a_store_is_read_as_the_strictest_of_what_it_says() {
        use Permission::{Ask, Auto, Block, Edit, Full, Plan, Refuse};
        for (permission, mode, approval, expected) in [
            ("", "", "", Ask),
            ("", "plan", "auto", Plan),
            ("", "plan", "ask", Plan),
            ("", "plan", "deny", Refuse),
            ("", "build", "auto", Auto),
            ("", "build", "ask", Ask),
            ("", "build", "deny", Block),
            ("", "accept-edits", "auto", Auto),
            ("", "accept-edits", "ask", Edit),
            ("", "accept-edits", "deny", Block),
            ("", "full", "auto", Full),
            ("", "full", "ask", Full),
            ("", "full", "deny", Block),
            ("", "full", "", Full),
            ("", "", "auto", Auto),
            ("", "", "deny", Block),
            // An older release wrote after a newer one, or before it.
            ("auto", "plan", "ask", Plan),
            ("auto", "build", "deny", Block),
            ("full", "build", "ask", Ask),
            ("ask", "full", "auto", Ask),
            ("refuse", "full", "auto", Refuse),
            ("edit", "build", "auto", Edit),
            ("plan", "build", "deny", Block),
            ("refuse", "build", "deny", Block),
            ("block", "plan", "deny", Refuse),
            ("block", "plan", "ask", Refuse),
            ("block", "full", "auto", Block),
            // Words of a later release, or a broken file.
            ("everything", "", "", Ask),
            ("everything", "full", "auto", Ask),
            ("everything", "plan", "ask", Plan),
            ("full", "anything", "auto", Ask),
            ("", "anything", "auto", Ask),
            ("", "full", "sometimes", Ask),
            ("", "anything", "deny", Block),
            ("auto", "", "", Auto),
            (" Auto ", "", "", Auto),
        ] {
            assert_eq!(
                Permission::from_store(permission, mode, approval),
                expected,
                "{permission:?} {mode:?} {approval:?}"
            );
        }
    }
}
