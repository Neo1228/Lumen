//! The flags that say what the agent of `ask` and `serve` may do, and the ones they replace.

use super::*;

pub(super) const ASK_PERMISSION: Flag = valued(
    "--permission",
    None,
    "refuse|plan|edit|auto|full",
    "What the agent may do; nobody is asked, so what would ask is refused (default: ask, or the stored permission when that is stricter)",
);
pub(super) const ASK_APPROVALS: Flag = valued(
    "--approvals",
    None,
    "auto|deny",
    "Replaced by --permission; works for one more release",
);
pub(super) const SERVE_PERMISSION: Flag = valued(
    "--permission",
    None,
    "ask|plan|edit|auto|full|refuse",
    "What the agent may do without asking (default: ask, or the stored permission when that is stricter; a paired device answers)",
);
pub(super) const SERVE_APPROVALS: Flag = valued(
    "--approvals",
    None,
    "ask|auto|deny",
    "Replaced by --permission; works for one more release",
);
