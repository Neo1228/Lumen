//! The one permission control: a view of the two settings behind it, the mode and the approval
//! policy. Five pairs have a name and can be chosen. Any other stored pair is shown as it is and
//! stays until the person picks a named one: nothing here converts a pair.

use lumen_i18n::{Arg, tr, tr_args};
use lumen_provider::{ApprovalMode, HarnessMode};

use crate::State;
use crate::status::StatusMessage;
use crate::types::PickerKind;

/// A row of the permission control: exactly one pair of the two settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionRow {
    mode: HarnessMode,
    approval: ApprovalMode,
}

impl PermissionRow {
    pub const PLAN: Self = Self::of(HarnessMode::Plan, ApprovalMode::Ask);
    pub const ASK: Self = Self::of(HarnessMode::Build, ApprovalMode::Ask);
    pub const EDIT: Self = Self::of(HarnessMode::AcceptEdits, ApprovalMode::Ask);
    pub const AUTO: Self = Self::of(HarnessMode::Build, ApprovalMode::Auto);
    /// With `ask`: what an agent still asks in that mode is shown, not approved unseen.
    pub const FULL: Self = Self::of(HarnessMode::Full, ApprovalMode::Ask);

    /// The rows with a name, from the strictest to the widest.
    pub const NAMED: [Self; 5] = [Self::PLAN, Self::ASK, Self::EDIT, Self::AUTO, Self::FULL];

    #[must_use]
    pub const fn of(mode: HarnessMode, approval: ApprovalMode) -> Self {
        Self { mode, approval }
    }

    /// The pair this row is.
    #[must_use]
    pub const fn pair(self) -> (HarnessMode, ApprovalMode) {
        (self.mode, self.approval)
    }

    /// The word of `/permission`, `None` for a pair without a name.
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        match self.pair() {
            (HarnessMode::Plan, ApprovalMode::Ask) => Some("plan"),
            (HarnessMode::Build, ApprovalMode::Ask) => Some("ask"),
            (HarnessMode::AcceptEdits, ApprovalMode::Ask) => Some("edit"),
            (HarnessMode::Build, ApprovalMode::Auto) => Some("auto"),
            (HarnessMode::Full, ApprovalMode::Ask) => Some("full"),
            _ => None,
        }
    }

    /// The word that tells the row apart in element keys.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self.name() {
            Some(name) => name,
            None => "custom",
        }
    }

    /// The row `/permission <name>` chooses.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::NAMED.into_iter().find(|row| {
            row.name()
                .is_some_and(|known| known.eq_ignore_ascii_case(name.trim()))
        })
    }

    /// Text ids of the name and the sentence of a named row.
    const fn text_ids(self) -> Option<(&'static str, &'static str)> {
        match self.pair() {
            (HarnessMode::Plan, ApprovalMode::Ask) => {
                Some(("permission.value.plan", "permission.value.plan_desc"))
            }
            (HarnessMode::Build, ApprovalMode::Ask) => {
                Some(("permission.value.ask", "permission.value.ask_desc"))
            }
            (HarnessMode::AcceptEdits, ApprovalMode::Ask) => {
                Some(("permission.value.edit", "permission.value.edit_desc"))
            }
            (HarnessMode::Build, ApprovalMode::Auto) => {
                Some(("permission.value.auto", "permission.value.auto_desc"))
            }
            (HarnessMode::Full, ApprovalMode::Ask) => {
                Some(("permission.value.full", "permission.value.full_desc"))
            }
            _ => None,
        }
    }

    /// The name, or both parts of a pair without one.
    #[must_use]
    pub fn label(self) -> String {
        match self.text_ids() {
            Some((name, _)) => tr(name),
            None => tr_args(
                "permission.custom.label",
                &[("parts", Arg::Str(&self.parts()))],
            ),
        }
    }

    /// The mode and the approval policy in plain words.
    fn parts(self) -> String {
        let mode = tr(match self.mode {
            HarnessMode::Plan => "permission.custom.plan",
            HarnessMode::Build => "permission.custom.build",
            HarnessMode::AcceptEdits => "permission.custom.edit",
            HarnessMode::Full => "permission.custom.full",
        });
        let parts = match self.approval {
            ApprovalMode::Auto => "permission.custom.approves",
            ApprovalMode::Ask | ApprovalMode::Deny => "permission.custom.refuses",
        };
        tr_args(parts, &[("mode", Arg::Str(&mode))])
    }

    /// Text id of the name where there is room for a word only.
    #[must_use]
    pub const fn short_label_id(self) -> &'static str {
        match self.text_ids() {
            Some((name, _)) => name,
            None => "permission.custom",
        }
    }

    /// The sentence, and for a pair without a name its two parts before it.
    #[must_use]
    pub fn explained(self) -> String {
        if self.name().is_some() {
            self.sentence()
        } else {
            format!("{}. {}", self.parts(), self.sentence())
        }
    }

    /// What agents do under this pair, in one or two sentences.
    #[must_use]
    pub fn sentence(self) -> String {
        if let Some((_, sentence)) = self.text_ids() {
            return tr(sentence);
        }
        let asked = tr(match self.approval {
            ApprovalMode::Auto => "permission.custom.approves_desc",
            ApprovalMode::Ask | ApprovalMode::Deny => "permission.custom.refuses_desc",
        });
        // Accept-edits approves edits by itself only with `ask`, so it adds nothing here.
        let unasked = match self.mode {
            HarnessMode::Plan => "permission.custom.plan_desc",
            HarnessMode::Full => "permission.custom.full_desc",
            HarnessMode::Build | HarnessMode::AcceptEdits => return asked,
        };
        tr_args(
            "permission.custom.sentences",
            &[
                ("first", Arg::Str(&tr(unasked))),
                ("second", Arg::Str(&asked)),
            ],
        )
    }
}

impl State {
    /// The row of the two settings as they are.
    #[must_use]
    pub const fn permission(&self) -> PermissionRow {
        PermissionRow::of(self.models.mode, self.chat.approval_mode)
    }

    /// The rows of the control: the named ones, and the pair in force when it is none of them.
    #[must_use]
    pub fn permission_rows(&self) -> Vec<PermissionRow> {
        let now = self.permission();
        let custom = now.name().is_none().then_some(now);
        PermissionRow::NAMED.into_iter().chain(custom).collect()
    }

    /// Why `row` cannot be chosen. The administrator policy names modes.
    #[must_use]
    pub fn permission_lock(&self, row: PermissionRow) -> Option<String> {
        self.mode_lock(row.mode)
    }

    /// Store the pair of `row`. The pair in force is left alone, whatever it is.
    pub fn choose_permission(&mut self, row: PermissionRow) {
        self.palette.picker = PickerKind::None;
        if row == self.permission() {
            return;
        }
        if let Some(reason) = self.permission_lock(row) {
            self.status = StatusMessage::error(reason);
            return;
        }
        // One save for both: no half of two pairs is ever stored.
        self.models.mode = row.mode;
        self.set_approval_mode(row.approval);
        self.status = StatusMessage::info(tr_args(
            "state.settings.permission",
            &[("value", Arg::Str(&row.label()))],
        ));
    }

    /// `/permission`: say or choose what agents may do without asking.
    pub(crate) fn slash_permission(&mut self, rest: &str) {
        const USAGE: &str = "/permission <plan|ask|edit|auto|full>";
        if rest.trim().is_empty() {
            let now = self.permission();
            self.push_system(format!("{}: {}\n{USAGE}", now.label(), now.sentence()));
        } else if let Some(row) = PermissionRow::parse(rest) {
            self.choose_permission(row);
        } else {
            self.push_system(format!("Usage: {USAGE}"));
        }
    }
}
