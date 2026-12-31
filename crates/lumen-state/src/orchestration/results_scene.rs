//! The painted run behind the results renders and tests: a held result, finished work with
//! warnings, and a task that waits on each.

use lumen_orchestration::Combined;
#[cfg(any(test, feature = "test-support"))]
use lumen_orchestration::model::{AgentConfig, AgentKind, CommandOrigin, Event, GateSpec};
use lumen_orchestration::model::{
    Blocked, Dispatch, Run, RunMeta, RunState, Task, TaskResult, TaskState, Usage,
};
#[cfg(any(test, feature = "test-support"))]
use lumen_orchestration::store::Store;

use crate::State;

impl State {
    /// A run with a held result, a finished one with every warning, a failed task and the
    /// tasks that wait, interrupted. `ended` shows it over instead, ready to apply.
    pub(crate) fn scene_orchestration_results(&mut self, ended: bool) {
        let mut run = Run::new(RunMeta {
            id: "r-41d8".to_owned(),
            goal: "Make uploads survive a dropped connection".to_owned(),
            repo: Some("/work/lumen".to_owned()),
            created_at: 1_700_000_000,
            ..RunMeta::default()
        });
        run.state = RunState::Running;
        let paths = |list: &[&str]| list.iter().map(|path| (*path).to_owned()).collect();
        let task = |id: &str, title: &str, deps: &[&str], state: TaskState| Task {
            id: id.to_owned(),
            title: title.to_owned(),
            deps: paths(deps),
            state,
            ..Task::default()
        };
        let mut retry = task("retry", "Retry failed uploads", &[], TaskState::Passed);
        retry.result = Some(TaskResult {
            start: "a".to_owned(),
            commit: "b".to_owned(),
            files: paths(&["src/upload/retry.rs", "tests/upload_retry.rs"]),
            file_count: 2,
            lines_added: 48,
            lines_removed: 7,
            checks_changed: paths(&["tests/upload_retry.rs", ".github/workflows/upload.yml"]),
            left_out: paths(&["config/.env.local"]),
            incomplete: paths(&["vendor/transport-protocol-with-a-long-folder-name"]),
            ..TaskResult::default()
        });
        let mut merge = task("merge", "Join the two changes", &[], TaskState::Ready);
        merge.conflicts = paths(&["src/upload/progress.rs"]);
        merge.blocked = Some(Blocked {
            reason: "conflict".to_owned(),
            until: None,
            program_wide: false,
        });
        let mut progress = task("progress", "Keep the progress bar", &[], TaskState::Passed);
        progress.flaky = true;
        progress.result = Some(TaskResult {
            start: "a".to_owned(),
            commit: "c".to_owned(),
            files: paths(&["src/upload/progress.rs"]),
            file_count: 1,
            conflicts_with_base: paths(&["src/upload/progress.rs"]),
            conflicts_with: paths(&["retry"]),
            tests_prove_nothing: true,
            conflicts_unknown: paths(&["main: not a commit"]),
            ..TaskResult::default()
        });
        let ended_dispatch = |cost: Option<u64>| Dispatch {
            finished_at: Some(1_700_000_100),
            started_at: 1_700_000_000,
            status: lumen_orchestration::model::DispatchStatus::Done,
            usage: Some(Usage {
                cost_microusd: cost,
                ..Usage::default()
            }),
            ..Dispatch::default()
        };
        retry.dispatches = vec![ended_dispatch(Some(1_204_000))];
        progress.dispatches = vec![ended_dispatch(None)];
        let mut polish = task("polish", "Polish the messages", &[], TaskState::Ready);
        polish.error = Some(lumen_orchestration::model::BUDGET_REACHED.to_owned());
        run.tasks = vec![
            retry,
            progress,
            merge,
            polish,
            task(
                "resume",
                "Resume after restart",
                &["retry"],
                TaskState::Pending,
            ),
            task("notes", "Write the notes", &[], TaskState::Failed),
        ];
        if ended {
            run.state = RunState::Completed;
            run.meta.base_commit = Some("a".to_owned());
            run.tasks.retain(|task| task.state == TaskState::Passed);
        }
        if ended {
            // Keyed like a merged preview, so the card shows without running git.
            let key = format!("{} b c", run.meta.id);
            let combined = Combined {
                tasks: paths(&["retry", "progress"]),
                commit: Some("d".to_owned()),
                conflict: None,
                tested: false,
            };
            self.fleet.orchestration.results.preview = Some((key, Ok(combined)));
            // One row open, to show the card behind a row.
            self.orchestration_toggle_task("progress");
        }
        self.fleet.orchestration.runs = vec![lumen_orchestration::summarize(&run)];
        self.fleet.orchestration.run = Some(run);
        self.fleet.orchestration.results.interrupted = !ended;
        self.route_to_page(crate::PageKind::Orchestration);
    }
}

/// Stored runs for the view's tests, which reach the engine only through this crate.
#[cfg(any(test, feature = "test-support"))]
impl State {
    /// Store a run whose finished task `first` holds `next`, and open the page on it.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the run cannot be written.
    pub fn orchestration_seed_held_run(&mut self) -> Result<(), String> {
        let store = Store::new(self.data_dir());
        // Agents that cannot start: a press that drives the run reaches no real program.
        let mut config = store.load_config();
        for agent in [
            &mut config.coordinator_agent,
            &mut config.worker_agent,
            &mut config.reviewer_agent,
        ] {
            *agent = AgentConfig::new("lumen-test-no-agent", &[]);
        }
        config.worker_kind = AgentKind::Command;
        config.reviewer_kind = AgentKind::Command;
        store.save_config(&config).map_err(|err| err.to_string())?;
        store
            .create_run(&RunMeta {
                id: "r-held".to_owned(),
                goal: "uploads".to_owned(),
                config,
                ..RunMeta::default()
            })
            .map_err(|err| err.to_string())?;
        let first = Task {
            id: "first".to_owned(),
            state: TaskState::Passed,
            result: Some(TaskResult {
                checks_changed: vec!["tests/upload.rs".to_owned()],
                left_out: vec![".env".to_owned()],
                ..TaskResult::default()
            }),
            ..Task::default()
        };
        let next = Task {
            id: "next".to_owned(),
            deps: vec!["first".to_owned()],
            ..Task::default()
        };
        self.orchestration_seed_task(first)?;
        self.orchestration_seed_task(next)?;
        let held = |reason: &str| {
            Some(Blocked {
                reason: reason.to_owned(),
                until: None,
                program_wide: false,
            })
        };
        self.orchestration_seed_task(Task {
            id: "paid".to_owned(),
            state: TaskState::Ready,
            blocked: held(lumen_orchestration::model::BUDGET_REACHED),
            ..Task::default()
        })?;
        self.orchestration_seed_task(Task {
            id: "joined".to_owned(),
            state: TaskState::Ready,
            conflicts: vec!["src/upload.rs".to_owned()],
            blocked: held("conflict"),
            ..Task::default()
        })?;
        self.open_orchestration_page();
        Ok(())
    }

    /// Add a failed task to the seeded run and reload.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the task cannot be written.
    pub fn orchestration_seed_failure(&mut self) -> Result<(), String> {
        self.orchestration_seed_task(Task {
            id: "docs".to_owned(),
            state: TaskState::Failed,
            ..Task::default()
        })?;
        self.orchestration_refresh();
        Ok(())
    }

    /// Add a task whose check command an agent wrote to the seeded run and reload.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the task cannot be written.
    pub fn orchestration_seed_agent_commands(&mut self) -> Result<(), String> {
        self.orchestration_seed_task(Task {
            id: "added".to_owned(),
            command_origin: CommandOrigin::Agent,
            gates: vec![GateSpec::Tests {
                command: ["rm", "-rf", "target/\u{202e}gol"]
                    .map(str::to_owned)
                    .to_vec(),
            }],
            ..Task::default()
        })?;
        self.orchestration_refresh();
        Ok(())
    }

    fn orchestration_seed_task(&self, task: Task) -> Result<(), String> {
        Store::new(self.data_dir())
            .append_event("r-held", &Event::TaskAdded { task })
            .map_err(|err| err.to_string())
    }

    /// What a person added to the seeded run's budget.
    #[must_use]
    pub fn orchestration_added_budget(&self) -> u64 {
        Store::new(self.data_dir())
            .added_budget("r-held")
            .unwrap_or_default()
    }

    /// Store an ended run whose one task turned `base` of `repo` into `commit`, and open the
    /// page on it.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the run cannot be written.
    pub fn orchestration_seed_ended_run(
        &mut self,
        repo: &std::path::Path,
        base: &str,
        commit: &str,
    ) -> Result<(), String> {
        let store = Store::new(self.data_dir());
        store
            .create_run(&RunMeta {
                id: "r-held".to_owned(),
                repo: Some(repo.display().to_string()),
                base_commit: Some(base.to_owned()),
                ..RunMeta::default()
            })
            .map_err(|err| err.to_string())?;
        self.orchestration_seed_task(Task {
            id: "done".to_owned(),
            state: TaskState::Passed,
            result: Some(TaskResult {
                start: base.to_owned(),
                commit: commit.to_owned(),
                ..TaskResult::default()
            }),
            ..Task::default()
        })?;
        store
            .append_event(
                "r-held",
                &Event::RunUpdated {
                    state: RunState::Completed,
                    cancelled: false,
                    at: 1,
                },
            )
            .map_err(|err| err.to_string())?;
        self.open_orchestration_page();
        Ok(())
    }

    /// Cancel a seeded task, as a person who gives up on it would.
    #[cfg(test)]
    pub(super) fn orchestration_cancel_waiting_for_test(&mut self, task: &str) {
        let _ = self.orchestration_engine().cancel("r-held", Some(task));
    }

    /// Set the settings' agents to a coordinator that prints `plan` and workers that cannot
    /// start, and open the start form on `folder`.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the settings cannot be written.
    pub fn orchestration_seed_planner(
        &mut self,
        folder: &std::path::Path,
        plan: &str,
    ) -> Result<(), String> {
        let store = Store::new(self.data_dir());
        let mut config = store.load_config();
        config.coordinator_agent = AgentConfig::new("/bin/sh", &["-c", plan]);
        config.worker_agent = AgentConfig::new("lumen-test-no-agent", &[]);
        config.reviewer_agent = AgentConfig::new("lumen-test-no-agent", &[]);
        config.worker_kind = AgentKind::Command;
        config.reviewer_kind = AgentKind::Command;
        store.save_config(&config).map_err(|err| err.to_string())?;
        self.set_workspace(folder);
        self.orchestration_open_start();
        Ok(())
    }

    /// Save a budget of `microusd` in the settings.
    ///
    /// # Errors
    ///
    /// Returns the store's reason when the settings cannot be written.
    pub fn orchestration_seed_budget(&mut self, microusd: u64) -> Result<(), String> {
        let store = Store::new(self.data_dir());
        let mut config = store.load_config();
        config.budget_microusd = microusd;
        store.save_config(&config).map_err(|err| err.to_string())
    }
}
