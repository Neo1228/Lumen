//! Agents that run as provider turns (`kind: provider`) rather than as a command line.
//!
//! The engine does not speak to providers itself: the app and the command line install a
//! [`ProviderHost`] that does, through Lumen's provider registry. Its tool approvals wait in
//! the run's permission queue and are denied when nobody answers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use lumen_common::proc::turn_env::TurnEnv;

use crate::agent::{AgentOutput, Watch};
use crate::model::{AgentConfig, Decider, PermissionStatus, SessionRef};
use crate::quit;
use crate::runtime::Orchestrator;

/// The longest a provider agent's tool call waits for an answer before it is denied. The
/// engine ends the agent to free its slot well before (`ask_wait_secs`), and the request then
/// stays open, so this only bounds a run that waits on.
pub const PERMISSION_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
const POLL: Duration = Duration::from_millis(50);
const PERMISSION_POLL: Duration = Duration::from_millis(100);

/// The outcome of one permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: bool,
    /// `user`, `coordinator`, `timeout` or `cancelled`.
    pub by: &'static str,
}

/// Asks whether a tool call may run; `(action, reason)`. Blocks until answered.
pub type Approve = Arc<dyn Fn(&str, &str) -> Verdict + Send + Sync>;

/// One agent turn a [`ProviderHost`] runs.
pub struct ProviderTask {
    /// The provider id, such as `claude-cli` or `opengateway`.
    pub provider: String,
    /// The model id; empty asks for the provider's first model.
    pub model: String,
    pub prompt: String,
    pub cwd: PathBuf,
    pub data_dir: PathBuf,
    pub run_id: String,
    pub task_id: String,
    /// Set when the task is cancelled or out of time.
    pub cancel: Arc<AtomicBool>,
    pub approve: Approve,
    /// What tells the processes of this turn which dispatch they work for.
    pub env: TurnEnv,
    /// Most the turn may cost, for a backend that takes a cap; 0 is none.
    pub cost_cap_microusd: u64,
    /// The session of an earlier dispatch of the task, to go on in.
    pub session: Option<SessionRef>,
    /// The host stores the time, in Unix seconds, of every sign of life of the turn.
    pub heard: Arc<AtomicU64>,
}

impl std::fmt::Debug for ProviderTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderTask")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("run_id", &self.run_id)
            .field("task_id", &self.task_id)
            .finish_non_exhaustive()
    }
}

/// What the engine needs from the process it runs in.
pub trait ProviderHost: Send + Sync {
    /// Run one turn to its end. `stdout` is the agent's answer; a failure has no zero code.
    fn run(&self, task: &ProviderTask) -> AgentOutput;

    /// Whether the backend of `provider` stops a turn at its cost cap by itself.
    fn takes_cost_cap(&self, _provider: &str) -> bool {
        false
    }

    /// Append already redacted record lines to the ledger at `path`.
    ///
    /// # Errors
    /// The ledger cannot be written.
    fn append_ledger(&self, path: &Path, lines: &str) -> std::io::Result<()>;
}

static HOST: OnceLock<Arc<dyn ProviderHost>> = OnceLock::new();

/// Install the host every engine of this process uses. The first one installed stays.
pub fn set_provider_host(host: Arc<dyn ProviderHost>) {
    let _ = HOST.set(host);
}

pub(crate) fn installed_host() -> Option<Arc<dyn ProviderHost>> {
    HOST.get().cloned()
}

/// The provider and model `agent` names: `program` is the provider (`claude` and `codex` mean
/// their CLIs) and `--model <id>` among the arguments (also `-m <id>` for Codex) picks the
/// model. Every other argument belongs to the command form and is not used.
pub(crate) fn provider_of(agent: &AgentConfig) -> (String, String) {
    let program = agent.program.trim();
    let provider = lumen_agents::spec(program)
        .filter(|spec| spec.has_transcripts)
        .and_then(|spec| spec.chat_provider)
        .unwrap_or(program);
    let model = agent
        .args
        .windows(2)
        .find(|pair| pair[0] == "--model" || (provider == "codex-cli" && pair[0] == "-m"))
        .map(|pair| pair[1].clone())
        .or_else(|| {
            agent
                .args
                .iter()
                .find_map(|arg| arg.strip_prefix("--model=").map(str::to_owned))
        })
        .unwrap_or_default();
    (provider.to_owned(), model)
}

/// The hook of one provider agent: file the request in the run's permission queue, wait for the
/// user (or the coordinator, when that is allowed) and deny when no answer comes within `wait`.
/// The run log keeps the first answer only: a late or repeated one is refused there.
pub(crate) fn permission_queue(
    data_dir: PathBuf,
    run_id: String,
    task_id: String,
    cancel: Arc<AtomicBool>,
    wait: Duration,
) -> Approve {
    Arc::new(move |action, reason| {
        let refused = |by| Verdict { allowed: false, by };
        let mut orchestrator = Orchestrator::open(&data_dir);
        // Held until this returns: the request of a process that died is not listed.
        let Ok((request, _waiter)) =
            orchestrator.request_permission_and_wait(&run_id, &task_id, action, reason)
        else {
            return refused("cancelled");
        };
        let deadline = Instant::now() + wait;
        loop {
            if cancel.load(Ordering::SeqCst) {
                // Ended to wait for this very answer, or because this process quits: nobody
                // denied it.
                if orchestrator.store().is_parked(&run_id, &request.id) || quit::closed(&data_dir) {
                    return refused("cancelled");
                }
                let _ = orchestrator.decide_permission(
                    &run_id,
                    &request.id,
                    false,
                    Decider::User,
                    "denied: the task was stopped",
                );
                return refused("cancelled");
            }
            let Ok(known) = orchestrator.permission(&run_id, &request.id) else {
                return refused("cancelled");
            };
            let by = known.decided_by.map_or("user", Decider::label);
            match known.status {
                PermissionStatus::Allowed => return Verdict { allowed: true, by },
                PermissionStatus::Denied => return refused(by),
                PermissionStatus::Pending => {}
            }
            if Instant::now() >= deadline {
                let denied = orchestrator.decide_permission(
                    &run_id,
                    &request.id,
                    false,
                    Decider::Timeout,
                    "denied: no answer in time",
                );
                // Refused means an answer got in first: read it on the next round.
                if denied.is_ok() {
                    return refused("timeout");
                }
                let still_open = orchestrator
                    .permission(&run_id, &request.id)
                    .is_ok_and(|known| known.status == PermissionStatus::Pending);
                if still_open {
                    return refused("timeout");
                }
                continue;
            }
            thread::sleep(PERMISSION_POLL);
        }
    })
}

/// Run `task` on `host`, cancelling it once `watch` says to stop or `timeout` passes, not
/// counting the time it waits for a person. A host that has not returned `grace` after the
/// cancel is reported once through `stuck`: the call, and so the task, is held until it does.
pub(crate) fn run_provider(
    host: &dyn ProviderHost,
    task: &ProviderTask,
    timeout: Option<Duration>,
    grace: Duration,
    mut watch: impl FnMut() -> Watch,
    stuck: impl FnOnce(),
) -> AgentOutput {
    let started = Instant::now();
    let mut asked = started;
    let mut waited = Duration::ZERO;
    let mut timed_out = false;
    let mut stuck = Some(stuck);
    let mut cancelled_at: Option<Instant> = None;
    let output = thread::scope(|scope| {
        let turn = scope.spawn(|| host.run(task));
        while !turn.is_finished() {
            let expired =
                timeout.is_some_and(|limit| started.elapsed().saturating_sub(waited) >= limit);
            if let Some(at) = cancelled_at {
                if at.elapsed() >= grace
                    && let Some(report) = stuck.take()
                {
                    report();
                }
            } else if expired {
                timed_out = true;
                task.cancel.store(true, Ordering::SeqCst);
                cancelled_at = Some(Instant::now());
            } else if asked.elapsed() >= crate::agent::STOP_POLL {
                match watch() {
                    Watch::Go => {}
                    Watch::Waiting => waited += asked.elapsed(),
                    Watch::Stop => {
                        task.cancel.store(true, Ordering::SeqCst);
                        cancelled_at = Some(Instant::now());
                    }
                }
                asked = Instant::now();
            }
            thread::sleep(POLL);
        }
        turn.join().ok()
    });
    let mut output = output.unwrap_or_else(|| AgentOutput {
        code: None,
        stdout: String::new(),
        stderr: "the agent turn stopped unexpectedly".to_owned(),
        timed_out: false,
        usage: None,
        session: None,
        blocked: None,
    });
    if timed_out {
        output.timed_out = true;
        output.code = None;
    }
    output
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use lumen_common::testutil::TestDir;

    use super::*;
    use crate::ledger::Judged;
    use crate::model::{
        AgentKind, Criterion, CriterionJudge, CriterionResult, OrchestrationConfig, TaskSpec,
    };

    #[test]
    fn a_command_line_program_names_its_provider_and_model() {
        let claude = AgentConfig::new("claude", &["-p"]);
        assert_eq!(provider_of(&claude), ("claude-cli".into(), String::new()));
        let codex = AgentConfig::new("codex", &["exec", "--model", "m1"]);
        assert_eq!(provider_of(&codex), ("codex-cli".into(), "m1".into()));
        let short = AgentConfig::new("codex", &["exec", "-m", "m3"]);
        assert_eq!(provider_of(&short), ("codex-cli".into(), "m3".into()));
        let api = AgentConfig::new("opengateway", &["--model=vendor/m2"]);
        assert_eq!(
            provider_of(&api),
            ("opengateway".into(), "vendor/m2".into())
        );
    }

    /// A host whose agent asks to run two commands.
    #[derive(Default)]
    struct Fake {
        answers: Mutex<Vec<(String, String, bool)>>,
        ledger: Mutex<Vec<String>>,
    }

    impl ProviderHost for Fake {
        fn run(&self, task: &ProviderTask) -> AgentOutput {
            for action in ["cargo build", "curl host.test"] {
                let allowed = (task.approve)(action, "because").allowed;
                self.answers.lock().unwrap().push((
                    task.provider.clone(),
                    action.to_owned(),
                    allowed,
                ));
            }
            AgentOutput {
                code: Some(0),
                stdout: "built".to_owned(),
                stderr: String::new(),
                timed_out: false,
                usage: None,
                session: None,
                blocked: None,
            }
        }

        fn append_ledger(&self, _path: &Path, lines: &str) -> std::io::Result<()> {
            self.ledger.lock().unwrap().push(lines.to_owned());
            Ok(())
        }
    }

    #[test]
    fn criteria_judgements_are_written_through_the_host_recorder() {
        let dir = TestDir::new("orchestration-ledger");
        let fake = Fake::default();
        let criterion = Criterion {
            text: "Builds".to_owned(),
            check: Vec::new(),
        };
        let result = CriterionResult {
            number: 1,
            passed: true,
            by: CriterionJudge::Person,
            detail: String::new(),
            at: 1,
        };
        let judged = [Judged {
            criterion: &criterion,
            result: &result,
        }];
        crate::ledger::record(&dir, "r1", "t1", &judged, Some(&fake));
        let written = fake.ledger.lock().unwrap().concat();
        assert!(written.contains("\"kind\":\"criterion\""), "{written}");
    }

    #[test]
    fn a_provider_worker_asks_through_the_permission_queue_and_silence_denies() {
        let dir = TestDir::new("orchestration-provider");
        let fake = Arc::new(Fake::default());
        let host: Arc<dyn ProviderHost> = Arc::<Fake>::clone(&fake);
        let mut engine = Orchestrator::open(&dir).with_provider_host(host, Duration::from_secs(3));
        engine
            .save_config(OrchestrationConfig {
                worker_kind: AgentKind::Provider,
                ..OrchestrationConfig::default()
            })
            .unwrap();
        let workspace = dir.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let spec = TaskSpec {
            id: "t1".to_owned(),
            title: "Task".to_owned(),
            prompt: "Build it".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: Some(0),
            timeout_secs: None,
        };
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], workspace)
            .unwrap()
            .meta
            .id;
        // The person allows the build and never answers the download.
        let data: PathBuf = dir.to_path_buf();
        let id = run.clone();
        let person = thread::spawn(move || {
            let mut engine = Orchestrator::open(&data);
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                let waiting = engine.run(&id).ok().and_then(|run| {
                    run.permissions
                        .into_iter()
                        .find(|request| request.action == "cargo build")
                });
                if let Some(request) = waiting {
                    engine
                        .decide_permission(&id, &request.id, true, Decider::User, "")
                        .unwrap();
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        engine.tick(&run).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while fake.answers.lock().unwrap().len() < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        person.join().unwrap();
        let answers = fake.answers.lock().unwrap().clone();
        assert_eq!(
            answers,
            [
                ("claude-cli".to_owned(), "cargo build".to_owned(), true),
                ("claude-cli".to_owned(), "curl host.test".to_owned(), false),
            ]
        );
        let run = engine.run(&run).unwrap();
        assert!(
            run.permissions
                .iter()
                .all(|request| request.status != PermissionStatus::Pending)
        );
    }

    /// A run with one task and one pending request in `dir`.
    fn waiting_request(dir: &TestDir) -> (Orchestrator, String, String) {
        let mut engine = Orchestrator::open(dir);
        let workspace = dir.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let spec = TaskSpec {
            id: "t1".to_owned(),
            title: "Task".to_owned(),
            prompt: "Do it".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let run = engine
            .start_with_specs("goal", None, None, vec![spec], workspace)
            .unwrap()
            .meta
            .id;
        let request = engine
            .request_permission(&run, "t1", "rm -rf build", "")
            .unwrap()
            .id;
        (engine, run, request)
    }

    #[test]
    fn of_two_racing_answers_the_run_keeps_one_and_refuses_the_rest() {
        let dir = TestDir::new("orchestration-race");
        let (engine, run, request) = waiting_request(&dir);
        let gate = std::sync::Barrier::new(2);
        let answers: Vec<(bool, bool)> = thread::scope(|scope| {
            [true, false]
                .map(|allow| {
                    let (dir, run, request, gate) = (&dir, &run, &request, &gate);
                    scope.spawn(move || {
                        let mut engine = Orchestrator::open(dir);
                        gate.wait();
                        let applied = engine
                            .decide_permission(run, request, allow, Decider::User, "")
                            .is_ok();
                        (allow, applied)
                    })
                })
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect()
        });
        let winners: Vec<bool> = answers
            .iter()
            .filter(|(_, applied)| *applied)
            .map(|(allow, _)| *allow)
            .collect();
        assert_eq!(winners.len(), 1, "{answers:?}");
        let status = engine.permission(&run, &request).unwrap().status;
        assert_eq!(status == PermissionStatus::Allowed, winners[0]);
        // A replay changes nothing.
        let mut engine = Orchestrator::open(&dir);
        assert!(
            engine
                .decide_permission(&run, &request, !winners[0], Decider::User, "")
                .is_err()
        );
        assert_eq!(engine.permission(&run, &request).unwrap().status, status);
    }

    #[test]
    fn cancelling_denies_what_waits_and_refuses_a_later_yes() {
        let dir = TestDir::new("orchestration-cancel");
        let (mut engine, run, request) = waiting_request(&dir);
        engine.cancel(&run, Some("t1")).unwrap();
        let known = engine.permission(&run, &request).unwrap();
        assert_eq!(known.status, PermissionStatus::Denied);
        assert!(
            engine
                .decide_permission(&run, &request, true, Decider::User, "")
                .is_err()
        );
        assert!(
            engine
                .request_permission(&run, "t1", "again", "")
                .and_then(|late| {
                    engine.decide_permission(&run, &late.id, true, Decider::User, "")
                })
                .is_err(),
            "a stopped task is not allowed anything"
        );
        assert!(engine.store().pending_permissions().is_empty());
    }
}
