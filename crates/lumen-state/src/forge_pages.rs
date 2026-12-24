//! Forge pages state: Tasks page, pull/merge request page and the right-sidebar checks panel.
//!
//! Every CLI/network call runs through [`State::spawn_task`] off the UI thread; the
//! continuations only swap results into this state.

mod actions;
mod check_log;
pub(crate) mod edit;
mod lifecycle;
mod merge_state;
mod model;
mod projects;
mod query;
mod review;
mod scroll;
mod task_page;
mod tasks;
#[cfg(test)]
mod tests;

pub use self::edit::{PrEditField, PrEditScope, PrEditor, ReactSpot};
pub use self::lifecycle::PrLifecycle;
pub use self::merge_state::{
    AutoMerge, MergeButton, MergeDecision, MergeTone, ReviewKind, merge_decision, review_kind,
};
pub(crate) use self::model::ForgeUi;
pub use self::model::{
    CheckLog, ChecksPanel, PrDiff, PrDraft, PrDraftTarget, PrFileView, PrFilesState, PrLoad,
    PrPage, PrTab, ProjectCellEdit, ProjectInputFocus, ProjectsPage, TaskKindFilter, TaskRepo,
    TaskSourceFilter, TaskStateFilter, TasksPage,
};
pub(crate) use self::query::preset_query;
pub use self::query::{QueryState, TaskQuery, parse_task_query};
