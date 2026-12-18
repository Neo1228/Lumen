//! Forge pages state: Tasks page, pull/merge request page and the right-sidebar checks panel.
//!
//! Every CLI/network call runs through [`State::spawn_task`] off the UI thread; the
//! continuations only swap results into this state.

mod actions;
mod model;
mod scroll;
mod tasks;
#[cfg(test)]
mod tests;

pub(crate) use self::model::ForgeUi;
pub use self::model::{
    ChecksPanel, PrPage, TaskKindFilter, TaskSourceFilter, TaskStateFilter, TasksPage,
};
