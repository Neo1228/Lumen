//! Forge pages state: Tasks page, pull/merge request page and the right-sidebar checks panel.
//!
//! Every CLI/network call runs through [`State::spawn_task`] off the UI thread; the
//! continuations only swap results into this state.

mod actions;
mod check_log;
pub(crate) mod edit;
mod lifecycle;
mod projects;
mod projects_ui;
mod review;
mod scroll;
mod task_page;
mod tasks;
#[cfg(test)]
mod tests;

use lumen_integrations::forge::pages::model;

pub use self::lifecycle::PrLifecycle;
pub use lumen_integrations::forge::pages::editor::{PrEditField, PrEditScope, PrEditor, ReactSpot};
pub use lumen_integrations::forge::pages::model::{
    CheckLog, ChecksPanel, PrDiff, PrDraft, PrDraftTarget, PrFileView, PrFilesState, PrLoad,
    PrPage, PrTab, ProjectCellEdit, ProjectInputFocus, ProjectsPage, TaskKindFilter, TaskRepo,
    TaskSourceFilter, TaskStateFilter, TasksPage,
};

/// All forge page state owned by [`State`].
#[derive(Clone, Debug, Default)]
pub(crate) struct ForgeUi {
    pub tasks: TasksPage,
    pub pr: PrPage,
    pub checks: ChecksPanel,
}
