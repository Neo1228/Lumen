//! Gate commands on their own threads: tests and spec checks start on the driver thread, are
//! awaited elsewhere, and answer through the channel the agents use.

use std::collections::VecDeque;

use super::*;
use crate::check::{Check, CheckResult, RunningCheck};

/// The attempt and gate a gate command runs for.
pub(super) struct Gated {
    /// The worker dispatch whose work is judged.
    dispatch: Option<String>,
    index: usize,
    cwd: PathBuf,
    timeout_secs: u64,
}

impl Gated {
    fn of(task: &Task, cwd: PathBuf) -> Self {
        Self {
            dispatch: Self::worker_of(task),
            index: task.gate_index as usize,
            cwd,
            timeout_secs: task.timeout_secs,
        }
    }

    fn worker_of(task: &Task) -> Option<String> {
        task.dispatches
            .iter()
            .rev()
            .find(|dispatch| dispatch.kind == DispatchKind::Worker)
            .map(|dispatch| dispatch.id.clone())
    }

    /// A result counts only for the attempt and gate it ran for.
    fn holds(&self, task: &Task) -> bool {
        task.state == TaskState::Verifying
            && task.gate_index as usize == self.index
            && Self::worker_of(task) == self.dispatch
    }
}

/// What the commands of one gate came to.
pub(super) struct GateDone {
    pub(super) run_id: String,
    pub(super) task_id: String,
    gated: Gated,
    judged: Judgement,
    /// Held until the result is applied, so that a quit waits for it.
    ticket: Ticket,
}

enum Judgement {
    Tests {
        passed: bool,
        flaky: bool,
        output: String,
        /// The added tests passed on the code from before the task too.
        proves_nothing: bool,
    },
    Spec {
        spec: AcceptanceSpec,
        results: Vec<CriterionResult>,
    },
    /// A command could not be started, or nothing may start now.
    Unstarted(String),
}

impl Judgement {
    /// Whether every command of the gate ran and passed.
    fn passed(&self) -> bool {
        match self {
            Self::Tests { passed, .. } => *passed,
            Self::Spec { results, .. } => results.iter().all(|result| result.passed),
            Self::Unstarted(_) => false,
        }
    }
}

/// The key a gate is listed under among the live processes.
fn live_key(run_id: &str, task_id: &str) -> String {
    format!("gate:{run_id}:{task_id}")
}

/// The commands of one gate, prepared in the order they run.
enum Plan {
    /// The command, and once more if it fails.
    Tests {
        command: Vec<String>,
        checks: VecDeque<Result<Check, CheckResult>>,
        baseline: Option<Box<Baseline>>,
    },
    Spec {
        spec: AcceptanceSpec,
        checks: VecDeque<(u32, Result<Check, CheckResult>)>,
    },
}

/// The tests the task added, to be run on the code from before it.
struct Baseline {
    command: Vec<String>,
    data_dir: PathBuf,
    repo: PathBuf,
    folder: PathBuf,
    start: String,
    commit: String,
    tests: Vec<String>,
}

/// What the gate thread needs to note the process it starts.
struct Note {
    store: Store,
    run_id: String,
    task_id: String,
    dispatch: Option<String>,
    index: usize,
    ticket: Ticket,
}

impl Note {
    /// Record the process of the running command, so that it can be ended and the gate seen as
    /// cut off if this driver dies. `pid` 0: a command is about to start.
    fn record(&self, pid: u32) -> Result<(), OrchestrationError> {
        let gate_run = GateRun {
            pid,
            pid_started: (pid != 0)
                .then(|| lumen_common::proc::process_start(pid))
                .flatten(),
            host: lumen_common::proc::machine_id().to_owned(),
        };
        self.store.with_lock(|store| {
            let mut run = store.load_run(&self.run_id)?;
            let task = run
                .task_mut(&self.task_id)
                .ok_or_else(|| unknown_task(&self.task_id))?;
            task.gate_run = Some(gate_run);
            store.append_event(&self.run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Stop on a quit or a cancellation, or once the task moved past what is being judged.
    fn stop(&self) -> bool {
        self.ticket.stops()
            || self.store.cancel_requested(&self.run_id, &self.task_id)
            || self
                .dispatch
                .as_deref()
                .is_some_and(|id| self.store.dispatch_cancelled(&self.run_id, id))
            || self
                .store
                .inspect_run(&self.run_id, |run| {
                    run.task(&self.task_id).is_none_or(|task| {
                        task.state != TaskState::Verifying || task.gate_index as usize != self.index
                    })
                })
                .unwrap_or(false)
    }

    fn start(&self, check: Result<Check, CheckResult>) -> Result<RunningCheck, CheckResult> {
        self.ticket.launching();
        // Quitting: the next command of the gate does not start.
        let running = if self.ticket.too_late() {
            Err(CheckResult::default())
        } else {
            check.and_then(Check::spawn)
        };
        if let Ok(running) = &running {
            self.ticket.spawned(running.unreaped());
            // Best effort: an unrecorded command still runs under this driver.
            let _ = self.record(running.id());
        }
        self.ticket.waiting();
        running
    }

    fn finish(&self, running: Result<RunningCheck, CheckResult>, timeout_secs: u64) -> CheckResult {
        match running {
            Ok(running) => running.wait(timeout_secs, || self.stop()),
            Err(refused) => refused,
        }
    }
}

impl Orchestrator {
    /// Start the commands of the gate `index` the task waits at: a tests command, or the bound
    /// checks of a spec gate. Nothing happens when the task has moved on, waits, or has a gate
    /// running.
    pub(super) fn start_gate(
        &mut self,
        run_id: &str,
        task_id: &str,
        index: usize,
    ) -> Result<(), OrchestrationError> {
        let Some(lock) = self.locks.get(run_id).cloned() else {
            return Ok(());
        };
        if self.live_task(run_id, task_id) {
            return Ok(());
        }
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id).filter(|task| {
            task.state == TaskState::Verifying
                && task.gate_index as usize == index
                && task.gate_run.is_none()
                && graph::may_start(&run, task, now_secs())
        }) else {
            return Ok(());
        };
        if self.hold_for_commands(run_id, task)? {
            return Ok(());
        }
        let cwd = self.task_cwd(&run, task);
        // Its commands read and write the folder: not while another task works there.
        if !self.claim_folder(&run, task_id, &cwd)? {
            return Ok(());
        }
        let folder = self.folder_hold(run_id, task_id);
        let gated = Gated::of(task, cwd);
        let Some(ticket) = quit::enter(self.store.data_dir()) else {
            return Ok(());
        };
        let note = Note {
            store: Store::new(self.store.data_dir()),
            run_id: run_id.to_owned(),
            task_id: task_id.to_owned(),
            dispatch: gated.dispatch.clone(),
            index,
            ticket,
        };
        // Policy, hooks and the sandbox are asked on this thread, before anything starts.
        let end = note.ticket.end_flag();
        let prepare = |command: &[String]| {
            Check::prepare(self.store.data_dir(), command, &gated.cwd, Arc::clone(&end))
        };
        let mut plan = match task.gates.get(index) {
            Some(GateSpec::Tests { command }) => Plan::Tests {
                command: command.clone(),
                baseline: self.baseline(&run, task, command).map(Box::new),
                checks: std::iter::once(prepare(command))
                    .chain(self.config.gate_rerun.then(|| prepare(command)))
                    .collect(),
            },
            Some(GateSpec::Spec(spec)) => Plan::Spec {
                spec: spec.clone(),
                checks: spec
                    .numbered()
                    .filter(|(_, criterion)| !criterion.check.is_empty())
                    .map(|(number, criterion)| (number, prepare(&criterion.check)))
                    .collect(),
            },
            _ => return Ok(()),
        };
        note.record(0)?;
        // The first command starts here; the thread waits for it and starts the rest.
        let started = match &mut plan {
            Plan::Tests { checks, .. } => checks.pop_front().map(|check| note.start(check)),
            Plan::Spec { checks, .. } => checks.front_mut().map(|(_, check)| {
                note.start(std::mem::replace(check, Err(CheckResult::default())))
            }),
        };
        self.live.insert(
            live_key(run_id, task_id),
            (run_id.to_owned(), task_id.to_owned()),
        );
        let tx = self.tx.clone();
        note.ticket.waiting();
        thread::spawn(move || {
            let judged = run_plan(&note, plan, started, gated.timeout_secs);
            note.ticket.reporting();
            drop((lock, folder));
            let _ = tx.send(Report::Gate(GateDone {
                run_id: note.run_id,
                task_id: note.task_id,
                gated,
                judged,
                ticket: note.ticket,
            }));
        });
        Ok(())
    }

    /// What to try on the code from before the task, when it added tests and changed
    /// something else too.
    fn baseline(&self, run: &Run, task: &Task, command: &[String]) -> Option<Baseline> {
        let result = task.result.as_ref()?;
        let repo = PathBuf::from(run.meta.repo.as_deref()?);
        let added = u64::try_from(result.new_tests.len()).unwrap_or(u64::MAX);
        if added == 0 || result.file_count <= added || result.start.is_empty() {
            return None;
        }
        let name = format!("{}-{}", run.meta.id, task_name(&task.id));
        Some(Baseline {
            command: command.to_vec(),
            data_dir: self.store.data_dir().to_path_buf(),
            repo,
            folder: self
                .store
                .data_dir()
                .join("orchestration/scratch")
                .join(name),
            start: result.start.clone(),
            commit: result.commit.clone(),
            tests: result.new_tests.clone(),
        })
    }

    /// Record what the commands of a gate came to; returns the gate that follows.
    pub(super) fn apply_gate(
        &mut self,
        done: &GateDone,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        self.live.remove(&live_key(&done.run_id, &done.task_id));
        let (run_id, task_id) = (done.run_id.as_str(), done.task_id.as_str());
        // Cut off by a quit: not judged. The recorded command makes a resume run it again. So
        // does a gate that did not pass while Lumen is being stopped, whoever stopped it.
        let stopping = quit::closed(self.store.data_dir());
        if done.ticket.ended() || (stopping && !done.judged.passed()) {
            return Ok(None);
        }
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Ok(Outcome::Idle);
            };
            task.gate_run = None;
            if !done.gated.holds(task) {
                store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                return Ok(Outcome::Idle);
            }
            let now = now_secs();
            let outcome = match &done.judged {
                Judgement::Unstarted(why) => {
                    graph::fail_task(&mut run, task_id, &Failure::Infrastructure, why, now);
                    Outcome::Idle
                }
                Judgement::Tests {
                    passed,
                    flaky,
                    output,
                    proves_nothing,
                } => {
                    if let Some(result) = &mut task.result {
                        result.tests_prove_nothing = *proves_nothing;
                    }
                    task.flaky |= *flaky;
                    graph::complete_gate(&mut run, task_id, *passed, Some(output.clone()), now)
                }
                Judgement::Spec { spec, results } => {
                    if task.current_spec() != Some(spec) {
                        return Ok(Outcome::Idle);
                    }
                    task.criteria.clone_from(results);
                    let report = criteria_report(spec, results);
                    let failed = results.iter().any(|result| !result.passed);
                    if failed || spec.unbound().is_empty() {
                        let failures: String = results
                            .iter()
                            .filter(|result| !result.passed)
                            .map(|result| {
                                format!("criterion {}:\n{}\n", result.number, result.detail)
                            })
                            .collect();
                        let output = format!("{report}{failures}");
                        let outcome =
                            graph::complete_gate(&mut run, task_id, !failed, Some(output), now);
                        name_failed_criteria(&mut run, task_id);
                        outcome
                    } else {
                        task.state = TaskState::Review;
                        task.gate_output = Some(report);
                        task.infra_failures = 0;
                        // A verification session is owed; a person's turn starts nothing.
                        match spec.verify {
                            SpecVerifier::Session => Outcome::Gate {
                                index: done.gated.index,
                                gate: GateSpec::Spec(spec.clone()),
                            },
                            SpecVerifier::Person => Outcome::Idle,
                        }
                    }
                }
            };
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(outcome)
        })?;
        if let Judgement::Spec { spec, results } = &done.judged {
            self.record_criteria(run_id, task_id, spec, results);
        }
        Ok(continuation(run_id, task_id, outcome))
    }
}

/// Run a tests command, and once more if it ran and failed.
fn run_tests(
    note: &Note,
    command: &[String],
    mut checks: VecDeque<Result<Check, CheckResult>>,
    running: Result<RunningCheck, CheckResult>,
    timeout_secs: u64,
) -> Judgement {
    let first = note.finish(running, timeout_secs);
    if first.unstarted {
        return Judgement::Unstarted(first.output);
    }
    let rerun = !first.passed && !first.timed_out && first.code.is_some() && !note.stop();
    let Some(again) = checks.pop_front().filter(|_| rerun) else {
        return Judgement::Tests {
            passed: first.passed,
            flaky: false,
            output: first.report(command),
            proves_nothing: false,
        };
    };
    let second = note.finish(note.start(again), timeout_secs);
    let output = if second.passed {
        format!(
            "passed on the second run\n{}\nfirst run:\n{}",
            second.report(command),
            first.report(command)
        )
    } else {
        second.report(command)
    };
    Judgement::Tests {
        passed: second.passed,
        flaky: second.passed,
        output,
        proves_nothing: false,
    }
}

/// Run the added tests on the old code: passing there, they say nothing about the change.
fn prove(note: &Note, mut judged: Judgement, baseline: Baseline, timeout_secs: u64) -> Judgement {
    if let Judgement::Tests {
        passed: true,
        output,
        proves_nothing,
        ..
    } = &mut judged
    {
        // A worktree of the start holding only the new tests; without it there is no warning.
        let ready = snapshot::scratch(
            &baseline.repo,
            &baseline.folder,
            &baseline.start,
            &baseline.commit,
            &baseline.tests,
        );
        if ready.is_ok() {
            let check = Check::prepare(
                &baseline.data_dir,
                &baseline.command,
                &baseline.folder,
                note.ticket.end_flag(),
            );
            let before = note.finish(note.start(check), timeout_secs);
            if before.passed && !before.unstarted {
                *proves_nothing = true;
                output.push_str("\nwarning: the new tests also pass without the change");
            }
        }
    }
    snapshot::remove_scratch(&baseline.repo, &baseline.folder);
    judged
}

/// Wait for the started command and run what follows it.
fn run_plan(
    note: &Note,
    plan: Plan,
    mut started: Option<Result<RunningCheck, CheckResult>>,
    timeout_secs: u64,
) -> Judgement {
    match plan {
        Plan::Tests {
            command,
            checks,
            baseline,
        } => {
            let Some(running) = started else {
                return Judgement::Unstarted("the tests command did not start".to_owned());
            };
            let judged = run_tests(note, &command, checks, running, timeout_secs);
            match baseline {
                Some(baseline) => prove(note, judged, *baseline, timeout_secs),
                None => judged,
            }
        }
        Plan::Spec { spec, checks } => {
            let mut results = Vec::new();
            for (number, check) in checks {
                let running = started.take().unwrap_or_else(|| note.start(check));
                let result = note.finish(running, timeout_secs);
                if result.unstarted {
                    return Judgement::Unstarted(result.output);
                }
                results.push(CriterionResult {
                    number,
                    passed: result.passed,
                    by: CriterionJudge::Check,
                    detail: clip(&result.output, 500, 1_500),
                    at: now_secs(),
                });
            }
            Judgement::Spec { spec, results }
        }
    }
}
