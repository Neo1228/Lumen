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
/// about or refuses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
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

    /// The offered values and, first, the strict one that is not.
    pub const ALL: [Self; 6] = [
        Self::Refuse,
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
            (Some(known), Some(old)) => known.min(old),
            (one, other) => one.or(other).unwrap_or_default(),
        }
    }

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
        Self::ALL
            .into_iter()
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
            (_, ApprovalMode::Deny) => Self::Refuse,
            (HarnessMode::Plan, _) => Self::Plan,
            (HarnessMode::Full, _) => Self::Full,
            (_, ApprovalMode::Auto) => Self::Auto,
            (HarnessMode::AcceptEdits, ApprovalMode::Ask) => Self::Edit,
            (HarnessMode::Build, ApprovalMode::Ask) => Self::Ask,
        }
    }

    /// The mode a turn under this value runs in. [`Self::Refuse`] runs in Plan: an agent in a
    /// wider mode does some things without asking, and there is nothing to refuse then.
    #[must_use]
    pub const fn mode(self) -> HarnessMode {
        match self {
            Self::Refuse | Self::Plan => HarnessMode::Plan,
            Self::Ask | Self::Auto => HarnessMode::Build,
            Self::Edit => HarnessMode::AcceptEdits,
            Self::Full => HarnessMode::Full,
        }
    }

    /// [`Self::mode`] for the agent of `provider`. Codex runs commands in its read-only sandbox
    /// without asking in Plan; only its Build mode brings each of them to the hook that refuses.
    #[must_use]
    pub fn mode_on(self, provider: &str) -> HarnessMode {
        if self == Self::Refuse && provider == crate::codex::PROVIDER_ID {
            HarnessMode::Build
        } else {
            self.mode()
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
        use Permission::{Ask, Auto, Edit, Full, Plan, Refuse};
        for (permission, mode, approval, expected) in [
            ("", "", "", Ask),
            ("", "plan", "auto", Plan),
            ("", "plan", "ask", Plan),
            ("", "plan", "deny", Refuse),
            ("", "build", "auto", Auto),
            ("", "build", "ask", Ask),
            ("", "build", "deny", Refuse),
            ("", "accept-edits", "auto", Auto),
            ("", "accept-edits", "ask", Edit),
            ("", "accept-edits", "deny", Refuse),
            ("", "full", "auto", Full),
            ("", "full", "ask", Full),
            ("", "full", "deny", Refuse),
            ("", "full", "", Full),
            ("", "", "auto", Auto),
            ("", "", "deny", Refuse),
            // An older release wrote after a newer one, or before it.
            ("auto", "plan", "ask", Plan),
            ("auto", "build", "deny", Refuse),
            ("full", "build", "ask", Ask),
            ("ask", "full", "auto", Ask),
            ("refuse", "full", "auto", Refuse),
            ("edit", "build", "auto", Edit),
            // Words of a later release, or a broken file.
            ("everything", "", "", Ask),
            ("everything", "full", "auto", Ask),
            ("everything", "plan", "ask", Plan),
            ("full", "anything", "auto", Ask),
            ("", "anything", "auto", Ask),
            ("", "full", "sometimes", Ask),
            ("", "anything", "deny", Refuse),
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

    #[test]
    fn a_refusing_codex_is_asked_about_every_command() {
        let codex = crate::codex::PROVIDER_ID;
        assert_eq!(Permission::Refuse.mode_on(codex), HarnessMode::Build);
        assert_eq!(Permission::Plan.mode_on(codex), HarnessMode::Plan);
        assert_eq!(Permission::Refuse.mode_on("claude-cli"), HarnessMode::Plan);
    }
}
