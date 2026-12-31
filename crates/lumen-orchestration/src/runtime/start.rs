//! Starting a run: its plan, its limits and the run it may nest under.

use std::sync::atomic::Ordering;

use super::*;
use crate::decompose::{check_agent_names, decompose_until};

/// Lower each limit of `config` to that of the run it nests under. A budget or timeout of 0 is
/// none, so the smallest other value wins.
fn lower_to(config: &mut OrchestrationConfig, above: &OrchestrationConfig) {
    config.max_concurrent = config.max_concurrent.min(above.max_concurrent);
    config.max_retries = config.max_retries.min(above.max_retries);
    config.max_worker_depth = config.max_worker_depth.min(above.max_worker_depth);
    config.coordinator_approvals &= above.coordinator_approvals;
    config.max_agents = config.max_agents.min(above.max_agents);
    if above.budget_microusd != 0
        && (config.budget_microusd == 0 || above.budget_microusd < config.budget_microusd)
    {
        config.budget_microusd = above.budget_microusd;
    }
    config.terminal_approvals &= above.terminal_approvals;
    if above.timeout_secs != 0
        && (config.timeout_secs == 0 || above.timeout_secs < config.timeout_secs)
    {
        config.timeout_secs = above.timeout_secs;
    }
}

impl Orchestrator {
    /// Create a run for `goal`. Uses `plan` when given, otherwise asks the coordinator agent.
    pub fn start(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        plan_file: Option<&Path>,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.start_in(goal, repo, None, base_branch, plan_file, depth)
    }

    /// [`Self::start`] for a caller in another process: without a repository the tasks run in
    /// `folder`, not in this process's own directory.
    pub fn start_in(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        folder: Option<&Path>,
        base_branch: Option<&str>,
        plan_file: Option<&Path>,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.check_depth(depth)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        let workspace = match repo {
            Some(path) => lumen_common::paths::canonicalize(path)
                .map_err(|err| format!("repo {}: {err}", path.display()))?,
            None => match folder {
                Some(folder) => folder.to_path_buf(),
                None => std::env::current_dir().map_err(|err| format!("cwd: {err}"))?,
            },
        };
        // Before the coordinator agent runs there.
        self.check_trust(&workspace, &workspace)?;
        let run_id = fresh_id("r");
        // A coordinator's plan is an agent's whoever asked for it.
        let (specs, origin) = match plan_file {
            Some(path) => (load_plan_file(path, &self.config)?, self.author),
            None => (
                self.coordinate(goal, Some(&workspace), &run_id, &|| false)?,
                CommandOrigin::Agent,
            ),
        };
        let asked = std::mem::replace(&mut self.author, origin);
        let started = self.start_planned(goal, repo, base_branch, specs, workspace, depth);
        self.author = asked;
        started
    }

    /// A run at `depth` dispatches workers one deeper, so it cannot start at the limit.
    fn check_depth(&self, depth: u32) -> Result<(), OrchestrationError> {
        let mut limit = self.config.max_worker_depth;
        let depth = match &self.nested {
            Some(agent) => {
                let above = self.store.load_run(&agent.run_id)?.meta;
                limit = limit.min(above.config.max_worker_depth);
                above.depth.saturating_add(1)
            }
            None => depth,
        };
        if depth >= limit {
            return Err(format!(
                "worker nesting depth {} exceeds the limit {limit}",
                depth.saturating_add(1)
            )
            .into());
        }
        Ok(())
    }

    /// Ask the coordinator for a plan of `goal` in `repo` and start nothing. The person may
    /// change it and hand it to [`Self::start_with_specs`].
    ///
    /// # Errors
    ///
    /// [`OrchestrationError::Untrusted`] while the folder's review is open. Once `stop` is
    /// set, the coordinator and what it started are killed and the error reads
    /// [`crate::PLANNING_CANCELLED`].
    pub fn plan(
        &self,
        goal: &str,
        repo: &Path,
        stop: &AtomicBool,
    ) -> Result<Vec<TaskSpec>, OrchestrationError> {
        self.check_depth(0)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        let workspace = lumen_common::paths::canonicalize(repo)
            .map_err(|err| format!("repo {}: {err}", repo.display()))?;
        self.check_trust(&workspace, &workspace)?;
        let run_id = fresh_id("r");
        Ok(self.coordinate(goal, Some(&workspace), &run_id, &|| {
            stop.load(Ordering::SeqCst)
        })?)
    }

    /// Run the coordinator for a plan of `goal`, listed so that a quit ends it.
    pub(crate) fn coordinate(
        &self,
        goal: &str,
        cwd: Option<&Path>,
        run_id: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<TaskSpec>, String> {
        let Some(ticket) = quit::enter(self.store.data_dir(), run_id) else {
            return Err(crate::PLANNING_CANCELLED.to_owned());
        };
        ticket.waiting();
        decompose_until(&self.config, goal, cwd, run_id, &|| {
            ticket.stops() || stop()
        })
    }

    /// Create a run from an explicit task plan without asking a coordinator agent.
    pub fn start_with_specs(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        specs: Vec<TaskSpec>,
        workspace: PathBuf,
    ) -> Result<Run, OrchestrationError> {
        self.start_planned(goal, repo, base_branch, specs, workspace, 0)
    }

    /// [`Self::start_with_specs`] for a caller nested `depth` agents deep.
    pub fn start_planned(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        specs: Vec<TaskSpec>,
        workspace: PathBuf,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.check_depth(depth)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        graph::validate_specs(&specs)?;
        if self.author == CommandOrigin::Agent {
            check_agent_names(&specs, &self.config)?;
        }
        let run_id = fresh_id("r");
        let workspace = lumen_common::paths::canonicalize(&workspace).unwrap_or(workspace);
        self.check_trust(&workspace, &workspace)?;
        let mut config = self.config.clone();
        let mut depth = depth;
        let mut parent = None;
        if let Some(agent) = &self.nested {
            let above = self.store.load_run(&agent.run_id)?.meta;
            lower_to(&mut config, &above.config);
            depth = above.depth.saturating_add(1);
            parent = Some(format!(
                "{}/{}/{}",
                agent.run_id, agent.task_id, agent.dispatch_id
            ));
        }
        let meta = RunMeta {
            id: run_id.clone(),
            goal: goal.to_owned(),
            repo: repo.map(|_| workspace.to_string_lossy().into_owned()),
            base_commit: repo.and_then(|repo| {
                snapshot::resolve_commit(repo, base_branch.unwrap_or("HEAD")).ok()
            }),
            base_branch: base_branch
                .map(str::to_owned)
                .or_else(|| repo.and_then(snapshot::current_branch)),
            workspace: workspace.to_string_lossy().into_owned(),
            created_at: now_secs(),
            depth,
            config: config.clone(),
            format: RUN_FORMAT,
            parent,
        };
        self.store.create_run(&meta)?;
        if meta.parent.is_some() {
            let (root, _) = self.root_of(&meta);
            self.store.note_nested_run(&root, &run_id)?;
        }
        let tasks: Vec<Event> = specs
            .iter()
            .zip(0u64..)
            .map(|(spec, index)| {
                let mut task =
                    graph::task_from_spec(spec, index, config.max_retries, config.timeout_secs);
                task.command_origin = self.author;
                Event::TaskAdded { task }
            })
            .collect();
        self.store
            .with_lock(|store| store.append_events(&run_id, &tasks))?;
        self.refresh_and_persist(&run_id)?;
        self.store.load_run(&run_id)
    }
}
