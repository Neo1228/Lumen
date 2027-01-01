//! `--permission` of `ask` and `serve`, and the `--approvals` of earlier releases.

use lumen_state::{ApprovalMode, Permission};

use super::{invalid_argument, spec};
use crate::error::CliError;

/// Printed on standard error when the older flag is used.
const OLD_FLAG_NOTE: &str = "note: --approvals is replaced by --permission <plan|ask|edit|auto|full|refuse> and goes away after the next release";

/// What the flags ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunPermission {
    Named(Permission),
    /// The older flag says only how to treat what would ask; the rest comes from the stored
    /// value, and never makes the run do more than the two together did.
    Old(ApprovalMode),
}

impl RunPermission {
    pub(super) const fn apply(self, stored: Permission) -> Permission {
        match self {
            Self::Named(permission) => permission,
            Self::Old(approval) => stored.with_approval(approval),
        }
    }
}

/// Nobody is there to answer a card of `lumen ask`, so what would ask is refused, and that is
/// the default. Nothing the desktop stored lets such a run do more.
pub(super) fn for_ask(parsed: &spec::Parsed) -> Result<RunPermission, CliError> {
    let run = parse(parsed, "refuse, plan, edit, auto or full", "auto or deny")?;
    let asks = match run {
        Some(RunPermission::Named(Permission::Ask)) => "--permission ask",
        Some(RunPermission::Old(ApprovalMode::Ask)) => "--approvals ask",
        other => return Ok(other.unwrap_or(RunPermission::Old(ApprovalMode::Deny))),
    };
    Err(invalid_argument(format!(
        "{asks} cannot work headlessly (nobody can answer); use --permission refuse or auto"
    )))
}

/// A paired device answers the cards of `lumen serve`, so asking is the default.
pub(super) fn for_serve(parsed: &spec::Parsed) -> Result<RunPermission, CliError> {
    let run = parse(
        parsed,
        "ask, plan, edit, auto, full or refuse",
        "ask, auto or deny",
    )?;
    Ok(run.unwrap_or(RunPermission::Old(ApprovalMode::Ask)))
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
