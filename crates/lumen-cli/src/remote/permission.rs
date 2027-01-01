//! What a remote session may choose for the agent.

use lumen_state::{ApprovalMode, Permission};

/// Whether `command value` would let the agent run something without asking. Only the desktop may
/// choose that.
pub(super) fn widens(command: &str, value: Option<&str>) -> bool {
    match (command, value) {
        ("/approvals", Some(value)) => ApprovalMode::parse(value) == Some(ApprovalMode::Auto),
        ("/permission", Some(value)) => matches!(
            Permission::parse(value),
            Some(Permission::Edit | Permission::Auto | Permission::Full)
        ),
        _ => false,
    }
}
