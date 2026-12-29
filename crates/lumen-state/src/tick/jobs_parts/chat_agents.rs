//! ChatAgents: background jobs and pollers. See [`super`] for the format.
//!
//! Only the ChatAgents owner edits this file. Add `slot("name", &["Struct.field"], &["poll_x"],
//! Some(x_pending), poll_x, true)` rows and the wrapper functions they name.

use super::{JobSlot, slot};

pub(super) const SLOTS: &[JobSlot] = &[
    slot(
        "model_catalog",
        &["ModelCatalogState.job"],
        &["poll_model_catalog"],
        Some(model_catalog_pending),
        model_catalog_tick,
        false,
    ),
    slot(
        "mcp_auth",
        &["McpAuthState.probe", "McpSignIn.events"],
        &["poll_mcp_auth"],
        Some(mcp_auth_pending),
        mcp_auth_tick,
        false,
    ),
    slot(
        "shake_detach",
        &["ContextState.detaching", "DetachJob.job"],
        &["poll_shake_detach"],
        Some(shake_detach_pending),
        shake_detach_tick,
        true,
    ),
];

fn shake_detach_pending(state: &crate::State) -> bool {
    state.shake_detach_pending()
}

fn shake_detach_tick(state: &mut crate::State) -> bool {
    state.poll_shake_detach()
}

fn mcp_auth_pending(state: &crate::State) -> bool {
    state.mcp_auth_pending()
}

fn mcp_auth_tick(state: &mut crate::State) -> bool {
    state.poll_mcp_auth()
}

fn model_catalog_pending(state: &crate::State) -> bool {
    state.model_catalog_pending()
}

fn model_catalog_tick(state: &mut crate::State) -> bool {
    state.poll_model_catalog()
}
