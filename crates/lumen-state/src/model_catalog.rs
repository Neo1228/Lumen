//! Keeps the model and command lists current. Asking the installed CLIs takes seconds, so it runs
//! on a worker thread and the registry is swapped in when the answer differs.

use std::sync::Arc;

use lumen_provider::ProviderRegistry;

use lumen_core::jobs::{Job, JobPoll};

use crate::State;

#[derive(Default)]
pub(crate) struct ModelCatalogState {
    job: Option<Job<Option<ProviderRegistry>>>,
    /// A request that arrived while a job was running.
    again: bool,
}

/// The background refresh: save what turns reported, ask the sources that may be asked without
/// the person, and hand back a registry when that shows something new.
pub(crate) fn refreshed(
    registry: &ProviderRegistry,
    data_dir: &std::path::Path,
) -> Option<ProviderRegistry> {
    let reported = lumen_provider::save_reported(data_dir).unwrap_or(false);
    let asked = registry.refresh_catalog();
    (reported || asked).then(|| ProviderRegistry::discover_in(data_dir))
}

impl State {
    /// Ask the CLIs and endpoints for their models if the cached answers are stale, and save
    /// what recent turns reported.
    pub(crate) fn refresh_model_catalog(&mut self) {
        // Test builds must not start whatever CLIs this machine has.
        if cfg!(any(test, feature = "test-support")) || self.host.scene_fixed {
            return;
        }
        if self.models.model_catalog.job.is_some() {
            self.models.model_catalog.again = true;
            return;
        }
        let registry = Arc::clone(&self.models.providers);
        let data_dir = self.host.data_dir.clone();
        self.models.model_catalog.job = Some(Job::spawn(move || refreshed(&registry, &data_dir)));
    }

    pub(crate) fn model_catalog_pending(&self) -> bool {
        self.models.model_catalog.job.is_some()
    }

    /// Swap in the refreshed registry. `true` when the screen needs a redraw.
    pub(crate) fn poll_model_catalog(&mut self) -> bool {
        let Some(job) = &self.models.model_catalog.job else {
            return false;
        };
        let finished = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(finished) => finished,
            JobPoll::Lost => None,
        };
        self.models.model_catalog.job = None;
        let changed = finished.is_some();
        if let Some(registry) = finished {
            self.models.providers = Arc::new(registry);
            self.ensure_valid_model();
        }
        if std::mem::take(&mut self.models.model_catalog.again) {
            self.refresh_model_catalog();
        }
        changed
    }
}
