//! `--permission` of `ask` and `serve`, and the `--approvals` of earlier releases.

use lumen_state::{ApprovalMode, Permission, RunRights};

use super::{invalid_argument, spec};
use crate::error::CliError;

/// Printed on standard error when the older flag is used.
const OLD_FLAG_NOTE: &str = "note: --approvals is replaced by --permission <plan|ask|edit|auto|full|refuse> and goes away after the next release";

/// What the flags ask for, which the stored value then bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunPermission {
    /// No flag: as stored, but nothing runs unasked that a person would be asked about.
    Stored,
    Named(Permission),
    /// The older flag says only how to treat what would ask; the rest comes from the stored
    /// value, and never makes the run do more than the two together did.
    Old(ApprovalMode),
}

impl RunPermission {
    pub(super) fn apply(self, stored: Permission) -> Permission {
        match self {
            Self::Stored => stored.min(Permission::Ask),
            Self::Named(permission) => permission,
            Self::Old(ApprovalMode::Ask) => {
                stored.with_approval(ApprovalMode::Ask).min(Permission::Ask)
            }
            Self::Old(approval) => stored.with_approval(approval),
        }
    }

    /// Nobody is there to answer a card of `lumen ask`, so what would ask is refused at once.
    /// Only under Auto may a paired phone still answer what a rule reserves for a person.
    pub(super) fn unattended(self, stored: Permission) -> RunRights {
        let permission = self.apply(stored);
        RunRights {
            permission,
            unattended: permission != Permission::Auto,
        }
    }

    /// Whether the person named a permission, and not only started a run.
    pub(super) const fn is_named(self) -> bool {
        !matches!(self, Self::Stored)
    }
}

pub(super) fn for_ask(parsed: &spec::Parsed) -> Result<RunPermission, CliError> {
    let run = parse(parsed, "refuse, plan, edit, auto or full", "auto or deny")?;
    let asks = match run {
        Some(RunPermission::Named(Permission::Ask)) => "--permission ask",
        Some(RunPermission::Old(ApprovalMode::Ask)) => "--approvals ask",
        other => return Ok(other.unwrap_or(RunPermission::Stored)),
    };
    Err(invalid_argument(format!(
        "{asks} cannot work headlessly (nobody can answer); leave it out to refuse what would ask, or use --permission auto"
    )))
}

/// A paired device answers the cards of `lumen serve`.
pub(super) fn for_serve(parsed: &spec::Parsed) -> Result<RunPermission, CliError> {
    let run = parse(
        parsed,
        "ask, plan, edit, auto, full or refuse",
        "ask, auto or deny",
    )?;
    Ok(run.unwrap_or(RunPermission::Stored))
}

fn parse(
    parsed: &spec::Parsed,
    values: &str,
    old_values: &str,
) -> Result<Option<RunPermission>, CliError> {
    let old = parsed.value("--approvals");
    if let Some(name) = parsed.value("--permission") {
        if old.is_some() {
            return Err(invalid_argument("use --permission without --approvals"));
        }
        let permission = Permission::parse(name).ok_or_else(|| {
            invalid_argument(format!("--permission expects {values}, got '{name}'"))
        })?;
        return Ok(Some(RunPermission::Named(permission)));
    }
    let Some(name) = old else { return Ok(None) };
    let approval = match name {
        "auto" => ApprovalMode::Auto,
        "ask" => ApprovalMode::Ask,
        "deny" => ApprovalMode::Deny,
        other => {
            return Err(invalid_argument(format!(
                "--approvals expects {old_values}, got '{other}'"
            )));
        }
    };
    eprintln!("{OLD_FLAG_NOTE}");
    Ok(Some(RunPermission::Old(approval)))
}
