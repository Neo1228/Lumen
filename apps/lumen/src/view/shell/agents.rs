//! Agent status label and colours shared with the sidebar tooltip and worker sheet.

use crate::state::RunState;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{cyan, dim, green, red, yellow};

pub(in crate::view) fn agent_card_label(state: &State) -> (String, Color) {
    if !state.pending_approvals().is_empty() {
        (tr("shell.agents.waiting"), yellow())
    } else if state.busy() {
        (tr("shell.agents.thinking"), yellow())
    } else if state.active_agents() > 0 {
        (tr("shell.agents.running"), cyan())
    } else if state.is_active() {
        (tr("shell.agents.working"), yellow())
    } else {
        (tr("shell.agents.ready"), green())
    }
}

pub(in crate::view) fn run_state_color(state: RunState) -> Color {
    match state {
        RunState::Running => cyan(),
        RunState::Done => green(),
        RunState::Failed => red(),
        RunState::Cancelled => dim(),
    }
}
