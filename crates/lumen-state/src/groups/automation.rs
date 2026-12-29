//! Work that starts without a prompt: automations and bots.

use lumen_core::jobs::Job;
use lumen_workspace::automations::Automation;

use crate::automation;
use crate::bots_ui;

/// Work that starts without a prompt: automations and bots.
pub(crate) struct AutomationState {
    /// Bots: the list, the Bots pane state, the templates dialog and the running connectors.
    pub(crate) bots: bots_ui::BotsUi,
    /// Automation precheck running off the UI thread, with the automation it belongs to.
    pub(crate) automation_job: Option<(Job<Result<(), String>>, Automation)>,
    /// Automation runs launched and not yet seen finishing (watched until completed or failed).
    pub(crate) automation_inflight: Vec<automation::InflightRun>,
    pub(crate) automations: lumen_workspace::automations::AutomationStore,
}

impl AutomationState {
    pub(crate) fn new(bots: bots_ui::BotsUi) -> Self {
        Self {
            bots,
            automation_job: None,
            automation_inflight: Vec::new(),
            automations: lumen_workspace::automations::AutomationStore::default(),
        }
    }
}
