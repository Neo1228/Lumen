//! Starting the process of a recorded dispatch, and handing it to the thread that waits.

use super::*;
use crate::agent::Watch;
use crate::store::{DriverLock, secure_token};

impl Orchestrator {
    /// The environment an agent of this dispatch gets.
    fn agent_env(&self, request: &SpawnRequest) -> AgentEnv {
        AgentEnv::default()
            .set("LUMEN_PROMPT", request.prompt.clone())
            .set("LUMEN_ORCHESTRATION_ROLE", request.role)
            .set("LUMEN_ORCHESTRATION_RUN_ID", &request.run_id)
            .set(
                "LUMEN_ORCHESTRATION_DATA_DIR",
                self.store.data_dir().to_string_lossy(),
            )
            .set(
                "LUMEN_ORCHESTRATION_WORKTREE",
                request.worktree.to_string_lossy(),
            )
            .set("LUMEN_ORCHESTRATION_DISPATCH_ID", &request.dispatch_id)
            .set("LUMEN_ORCHESTRATION_TASK_ID", &request.task_id)
            .set("LUMEN_ORCHESTRATION_DEPTH", request.depth.to_string())
    }

    /// Store the hash of the key the dispatch's process is about to be handed.
    fn record_key(&self, request: &SpawnRequest, proof: &str) -> Result<(), OrchestrationError> {
        let hash = lumen_common::hash::sha256_hex(proof.as_bytes());
        self.store.with_lock(|store| {
            let mut run = store.load_run(&request.run_id)?;
            let task = run
                .task_mut(&request.task_id)
                .ok_or_else(|| unknown_task(&request.task_id))?;
            let dispatch = task
                .dispatches
                .iter_mut()
                .find(|dispatch| dispatch.id == request.dispatch_id)
                .ok_or_else(|| OrchestrationError::Corrupt("dispatch missing".to_owned()))?;
            dispatch.key_hash = Some(hash);
            store.append_event(&request.run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Note which process runs the dispatch, before anything waits for it.
    fn record_process(&self, request: &SpawnRequest, pid: u32) -> Result<(), OrchestrationError> {
        let started = lumen_common::proc::process_start(pid);
        self.store.with_lock(|store| {
            let mut run = store.load_run(&request.run_id)?;
            let task = run
                .task_mut(&request.task_id)
                .ok_or_else(|| unknown_task(&request.task_id))?;
            let dispatch = task
                .dispatches
                .iter_mut()
                .find(|dispatch| dispatch.id == request.dispatch_id)
                .ok_or_else(|| OrchestrationError::Corrupt("dispatch missing".to_owned()))?;
            dispatch.pid = Some(pid);
            dispatch.pid_started = started;
            store.append_event(&request.run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Run the dispatch as a provider turn on a thread of its own.
    fn spawn_provider(
        &self,
        request: SpawnRequest,
        report: Finished,
        lock: Arc<DriverLock>,
        watch: impl FnMut() -> Watch + Send + 'static,
    ) {
        let Some(host) = self.host.clone() else {
            let why = "this process cannot run provider agents; set the agent kind to command";
            let _ = self.tx.send(Report::Agent(Finished {
                output: failed_output(why.to_owned()),
                ..report
            }));
            return;
        };
        let timeout =
            (request.timeout_secs != 0).then(|| Duration::from_secs(request.timeout_secs));
        let tx = self.tx.clone();
        let data_dir = self.store.data_dir().to_path_buf();
        let permission_wait = self.permission_wait;
        let grace = self.done_grace;
        thread::spawn(move || {
            let stuck_at = (
                Store::new(&data_dir),
                request.run_id.clone(),
                request.task_id.clone(),
            );
            let (provider, model) = provider_of(&request.config);
            let cancel = Arc::new(AtomicBool::new(false));
            let task = ProviderTask {
                provider,
                model,
                prompt: request.prompt,
                cwd: request.worktree,
                data_dir: data_dir.clone(),
                run_id: request.run_id.clone(),
                task_id: request.task_id.clone(),
                approve: permission_queue(
                    data_dir,
                    request.run_id,
                    request.task_id,
                    Arc::clone(&cancel),
                    permission_wait,
                ),
                cancel,
            };
            let stuck = || {
                let (store, run_id, task_id) = stuck_at;
                // Best effort: the task stays held whether or not it can say so.
                let _ = note_stuck(&store, &run_id, &task_id);
            };
            let output = run_provider(host.as_ref(), &task, timeout, grace, watch, stuck);
            drop(lock);
            let _ = tx.send(Report::Agent(Finished { output, ..report }));
        });
    }

    /// Start the agent of a recorded dispatch on this thread, record its process, and hand it
    /// to a thread that waits for it. What goes wrong is reported as the agent's result.
    pub(super) fn spawn_request(
        &mut self,
        mut request: SpawnRequest,
    ) -> Result<(), OrchestrationError> {
        let Some(lock) = self.locks.get(&request.run_id).cloned() else {
            return Err("only the driver of a run starts its agents"
                .to_owned()
                .into());
        };
        // A new key for every process; the log keeps only its hash.
        let proof = (request.kind == AgentKind::Command).then(secure_token);
        if let Some(proof) = &proof {
            self.record_key(&request, proof)?;
        }
        if request.kind == AgentKind::Provider {
            // Its shell does not get the run's environment: the engine reads the answer.
            request.prompt.push_str(
                "\nDo not run `lumen orchestrate done`: end your answer with a short summary, the engine reads it.\n",
            );
        }
        self.live.insert(
            request.dispatch_id.clone(),
            (request.run_id.clone(), request.task_id.clone()),
        );
        let tx = self.tx.clone();
        let report = Finished {
            run_id: request.run_id.clone(),
            dispatch_id: request.dispatch_id.clone(),
            task_id: request.task_id.clone(),
            output: failed_output(String::new()),
        };
        let fail = |report: Finished, why: String| {
            let _ = self.tx.send(Report::Agent(Finished {
                output: failed_output(why),
                ..report
            }));
        };
        if request.depth > self.config.max_worker_depth {
            let why = format!(
                "worker nesting depth {} exceeds the limit {}",
                request.depth, self.config.max_worker_depth
            );
            fail(report, why);
            return Ok(());
        }
        let timeout =
            (request.timeout_secs != 0).then(|| Duration::from_secs(request.timeout_secs));
        let watch = self.watch(&request);
        let mut env = self.agent_env(&request);
        if let Some(proof) = &proof {
            env = env.set(PROOF_VAR, proof.clone());
        }
        match request.kind {
            AgentKind::Command => {
                let launched = match launch_agent(
                    &request.config,
                    &request.prompt,
                    Some(&request.worktree),
                    &env,
                ) {
                    Ok(launched) => launched,
                    Err(why) => {
                        fail(report, why);
                        return Ok(());
                    }
                };
                self.step(DispatchStep::Spawned);
                if let Err(err) = self.record_process(&request, launched.id()) {
                    // Unrecorded, it could not be ended after a crash.
                    let _ = launched.wait(None, || Watch::Stop);
                    fail(report, err.to_string());
                    return Ok(());
                }
                self.step(DispatchStep::PidRecorded);
                thread::spawn(move || {
                    let mut output = launched.wait(timeout, watch);
                    // What the agent printed is kept and shown: its key is not.
                    if let Some(proof) = proof {
                        output.stdout = output.stdout.replace(&proof, "[dispatch key]");
                        output.stderr = output.stderr.replace(&proof, "[dispatch key]");
                    }
                    drop(lock);
                    let _ = tx.send(Report::Agent(Finished { output, ..report }));
                });
            }
            AgentKind::Provider => self.spawn_provider(request, report, lock, watch),
        }
        self.step(DispatchStep::HandedOver);
        Ok(())
    }
}

/// Say on the task that its cancelled agent has not returned.
fn note_stuck(store: &Store, run_id: &str, task_id: &str) -> Result<(), OrchestrationError> {
    store.with_lock(|store| {
        let mut run = store.load_run(run_id)?;
        let task = run.task_mut(task_id).ok_or_else(|| unknown_task(task_id))?;
        task.error =
            Some("the agent has not stopped yet: the task is held until it does".to_owned());
        store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
    })
}

/// The result of an agent that did not run.
fn failed_output(why: String) -> AgentOutput {
    AgentOutput {
        code: None,
        stdout: String::new(),
        stderr: why,
        timed_out: false,
    }
}
