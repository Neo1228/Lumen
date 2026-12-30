//! Money a person added to a run's budget, and what all runs used since a time.

use std::fs;

use super::{Store, write_private};
use crate::error::OrchestrationError;
use crate::model::Spend;

const ADDED: &str = "budget-added";
const NESTED: &str = "nested-runs";

fn unreadable(path: &std::path::Path) -> String {
    format!("cannot read {}", path.display())
}

impl Store {
    /// Millionths of a dollar a person added to the run's budget. A record that cannot be
    /// read is an error: taking it for nothing would lose what the person gave.
    pub fn added_budget(&self, run_id: &str) -> Result<u64, OrchestrationError> {
        let path = self.run_dir(run_id)?.join(ADDED);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(OrchestrationError::io(unreadable(&path), err)),
        };
        text.trim()
            .parse()
            .map_err(|err| OrchestrationError::Corrupt(format!("{}: {err}", unreadable(&path))))
    }

    /// Let the run cost `amount` millionths of a dollar more. Only a person may ask for it.
    pub fn add_budget(&self, run_id: &str, amount: u64) -> Result<(), OrchestrationError> {
        self.with_lock(|store| {
            // A run that does not exist gets no folder.
            store.load_run(run_id)?;
            let total = store.added_budget(run_id)?.saturating_add(amount);
            write_private(&store.run_dir(run_id)?.join(ADDED), &total.to_string())
        })
    }

    /// The runs started by agents of `root` or of its own nested runs.
    pub(crate) fn nested_runs(&self, root: &str) -> Result<Vec<String>, OrchestrationError> {
        let path = self.run_dir(root)?.join(NESTED);
        match fs::read_to_string(&path) {
            Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(OrchestrationError::io(unreadable(&path), err)),
        }
    }

    /// Note on its root that the run `id` is nested under it, so that the budget of a tree
    /// is added up without reading every run.
    pub(crate) fn note_nested_run(&self, root: &str, id: &str) -> Result<(), OrchestrationError> {
        self.with_lock(|store| {
            let mut runs = store.nested_runs(root)?;
            runs.push(id.to_owned());
            write_private(&store.run_dir(root)?.join(NESTED), &runs.join("\n"))
        })
    }

    /// The usage of every dispatch started at or after `since`, over all runs, however they
    /// were driven.
    pub fn usage_since(&self, since: u64) -> Result<Spend, OrchestrationError> {
        let mut spend = Spend::default();
        for id in self.list_run_ids()? {
            let Ok(run) = self.load_run(&id) else {
                continue;
            };
            for dispatch in run.tasks.iter().flat_map(|task| &task.dispatches) {
                if dispatch.started_at >= since {
                    spend.add(dispatch);
                }
            }
        }
        Ok(spend)
    }
}
