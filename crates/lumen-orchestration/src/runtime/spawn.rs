//! Starting the process of a recorded dispatch, and handing it to the thread that waits.

use lumen_common::proc::turn_env::TurnEnv;

use std::sync::atomic::AtomicU64;

use super::*;
use crate::agent::Watch;
use crate::store::{DriverLock, Slot, secure_token};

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
        env: TurnEnv,
        report: Finished,
        (lock, slot, ticket): (Arc<DriverLock>, Option<Slot>, Ticket),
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
        let limits = self.turn_limits(&request.run_id, &request.task_id, &request.dispatch_id);
        // Without them the turn runs uncapped in a new session.
        let (cost_cap_microusd, session) = limits.unwrap_or_default();
        let heard = Arc::new(AtomicU64::new(0));
        let mut watch = self.watch(&request, Arc::clone(&heard));
        let kind = request.kind;
        let store = Store::new(self.store.data_dir());
        let folder = self.folder_hold(&request.run_id, &request.task_id);
        let data_dir = self.store.data_dir().to_path_buf();
        let permission_wait = self.permission_wait;
        let grace = self.done_grace;
        ticket.runs_turn(env.clone());
        ticket.waiting();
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
                env: env.clone(),
                cost_cap_microusd,
                session,
                heard,
            };
            let stuck = || {
                let (store, run_id, task_id) = stuck_at;
                // Best effort: the task stays held whether or not it can say so.
                let _ = note_stuck(&store, &run_id, &task_id);
            };
            let watch = || {
                if ticket.stops() { Watch::Stop } else { watch() }
            };
            let mut output = run_provider(host.as_ref(), &task, timeout, grace, watch, stuck);
            output.stdout = env.redact(&output.stdout);
            output.stderr = env.redact(&output.stderr);
            ticket.reporting();
            let mut report = Finished { output, ..report };
            // The snapshot of the work, while the folder still is the task's.
            if !ticket.ended() {
                report.taken = results::take_if_done(&store, &report, kind);
            }
            report.ticket = Some(ticket);
            drop((lock, folder, slot));
            let _ = tx.send(Report::Agent(report));
        });
    }

    /// Quitting: the dispatch stays as recorded, for a resume to start it again.
    fn leave_recorded(&self, report: Finished, ticket: Ticket) {
        ticket.reporting();
        let ticket = Some(ticket);
        let _ = self.tx.send(Report::Agent(Finished { ticket, ..report }));
    }

    /// Start the agent of a recorded dispatch on this thread, record its process, and hand it
    /// to a thread that waits for it. What goes wrong is reported as the agent's result.
    /// `ticket` was taken before the dispatch was recorded.
    pub(super) fn spawn_request(
        &mut self,
        mut request: SpawnRequest,
        ticket: Ticket,
    ) -> Result<(), OrchestrationError> {
        let Some(lock) = self.locks.get(&request.run_id).cloned() else {
            return Err("only the driver of a run starts its agents"
                .to_owned()
                .into());
        };
        // A relaunch for mail has none yet. Its agent just left one, so it goes on without
        // rather than leave the task half done when another run was quicker.
        let slot = match request.slot.take() {
            Some(slot) => Some(slot),
            None => {
                let run = self.store.load_run(&request.run_id)?;
                self.claim_slot(&run, request.role == "reviewer")?
            }
        };
        // A new key for every process; the log keeps only its hash.
        let proof = secure_token();
        self.record_key(&request, &proof)?;
        if request.kind == AgentKind::Provider {
            // The engine reads the answer of a provider agent: it reports nothing itself.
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
            taken: results::Taken::Nothing,
            ticket: None,
        };
        let fail = |report: Finished, why: String| {
            let _ = self.tx.send(Report::Agent(Finished {
                output: failed_output(why),
                ..report
            }));
        };
        let max = self.config.max_worker_depth;
        if let Err(why) = may_spawn(request.depth, max, self.store.data_dir()) {
            fail(report, why);
            return Ok(());
        }
        if ticket.too_late() {
            self.leave_recorded(report, ticket);
            return Ok(());
        }
        let timeout =
            (request.timeout_secs != 0).then(|| Duration::from_secs(request.timeout_secs));
        let env = self.agent_env(&request).set(PROOF_VAR, proof.clone());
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
                ticket.spawned(launched.unreaped());
                self.step(DispatchStep::Spawned);
                if let Err(err) = self.record_process(&request, launched.id()) {
                    // Unrecorded, it could not be ended after a crash.
                    ticket.waiting();
                    let _ = launched.wait(None, || Watch::Stop);
                    if ticket.too_late() {
                        self.leave_recorded(report, ticket);
                    } else {
                        fail(report, err.to_string());
                    }
                    return Ok(());
                }
                self.step(DispatchStep::PidRecorded);
                let folder = self.folder_hold(&request.run_id, &request.task_id);
                let kind = request.kind;
                let store = Store::new(self.store.data_dir());
                let mut watch = self.watch(&request, launched.heard());
                ticket.waiting();
                thread::spawn(move || {
                    let mut output =
                        launched.wait(
                            timeout,
                            || {
                                if ticket.stops() { Watch::Stop } else { watch() }
                            },
                        );
                    // What the agent printed is kept and shown: its key is not.
                    output.stdout = output.stdout.replace(&proof, "[dispatch key]");
                    output.stderr = output.stderr.replace(&proof, "[dispatch key]");
                    ticket.reporting();
                    let mut report = Finished { output, ..report };
                    // The snapshot of the work, while the folder still is the task's.
                    if !ticket.ended() {
                        report.taken = results::take_if_done(&store, &report, kind);
                    }
                    report.ticket = Some(ticket);
                    drop((lock, folder, slot));
                    let _ = tx.send(Report::Agent(report));
                });
            }
            AgentKind::Provider => {
                let vars = env
                    .vars
                    .into_iter()
                    .filter(|(name, _)| name != "LUMEN_PROMPT")
                    .collect();
                let env = TurnEnv::new(vars, &[PROOF_VAR]);
                self.spawn_provider(request, env, report, (lock, slot, ticket));
            }
        }
        self.step(DispatchStep::HandedOver);
        Ok(())
    }
}

/// A worker nests only so deep, and with the sandbox on no agent starts without the launcher.
fn may_spawn(depth: u32, max: u32, data_dir: &Path) -> Result<(), String> {
    if depth > max {
        return Err(format!(
            "worker nesting depth {depth} exceeds the limit {max}"
        ));
    }
    if lumen_common::sandbox::load_level(data_dir) == lumen_common::sandbox::Level::Off {
        return Ok(());
    }
    lumen_common::proc::require_launcher()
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
        usage: None,
        session: None,
        blocked: None,
    }
}
