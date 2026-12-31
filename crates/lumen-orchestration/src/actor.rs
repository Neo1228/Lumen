//! Who is asking, and what that lets them do. Every surface states its caller; this module alone
//! decides.
//!
//! This stops an agent that follows its prompt, or a confused one, from acting as another task or
//! approving its own work. It is not a boundary against a hostile program running as the user.

use std::io::IsTerminal as _;

use lumen_common::proc::{GroupState, ancestry, group_state, login_env, machine_id};

use crate::error::OrchestrationError;
use crate::model::{
    Dispatch, DispatchKind, DispatchStatus, GateSpec, Run, SpecVerifier, Task, TaskState,
};
use crate::store::Store;

/// The variable that hands an agent process the key of its dispatch. Its name holds none of the
/// words that environment filters drop.
pub const PROOF_VAR: &str = "LUMEN_ORCHESTRATION_DISPATCH_PROOF";

/// How the call arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// A command line. `confirmed`: a code was typed back at its terminal.
    Cli { confirmed: bool },
    /// HTTP, MCP or the app's control endpoint.
    Api,
}

/// What a surface knows about who calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub surface: Surface,
    /// The dispatch key the caller presented.
    pub proof: Option<String>,
    /// The environment says this is some agent's process.
    pub marked: bool,
    /// The caller's process and those it descends from; empty when it is another process
    /// that the surface cannot see.
    pub processes: Vec<u32>,
    /// A terminal is attached.
    pub attended: bool,
}

impl Caller {
    /// A request that reached this process from another one.
    #[must_use]
    pub fn api(proof: Option<String>) -> Self {
        Self {
            surface: Surface::Api,
            proof,
            marked: false,
            processes: Vec::new(),
            attended: false,
        }
    }

    /// The caller is this process itself: a command or a stdio server.
    #[must_use]
    pub fn this_process(surface: Surface) -> Self {
        let set = |name| login_env::var(name).ok().filter(|value| !value.is_empty());
        Self {
            surface,
            proof: set(PROOF_VAR),
            marked: [
                "LUMEN_ORCHESTRATION_ROLE",
                "LUMEN_ORCHESTRATION_RUN_ID",
                "LUMEN_ORCHESTRATION_TASK_ID",
                "LUMEN_ORCHESTRATION_DISPATCH_ID",
            ]
            .into_iter()
            .any(|name| set(name).is_some()),
            processes: ancestry(std::process::id()),
            attended: std::io::stdin().is_terminal(),
        }
    }
}

/// The dispatch a caller is the agent of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentId {
    pub run_id: String,
    pub task_id: String,
    pub dispatch_id: String,
    pub worker: bool,
}

/// Who a caller is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    /// The app's own window. No other surface yields it.
    Person,
    /// Someone, not verified, at a terminal.
    Terminal,
    Coordinator,
    /// An agent of a run; `None` when which one cannot be told. It never gains by that.
    Agent(Option<AgentId>),
}

/// What a caller wants to do with a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Send {
        from: &'a str,
    },
    ReadInbox {
        agent: &'a str,
    },
    Report {
        task: &'a str,
    },
    Judge {
        task: &'a str,
    },
    DecidePermission,
    AskPermission {
        task: &'a str,
    },
    /// Settings; `grants`: who may approve changes with them.
    Configure {
        grants: bool,
    },
    /// Start a run.
    Start,
    /// Add, cancel or retry tasks.
    Change,
    /// Drive or recover: what starts processes.
    Drive,
    ReviewFolder,
}

fn refused(why: &str) -> OrchestrationError {
    OrchestrationError::Refused(why.to_owned())
}

/// Whether the dispatch's process, or the driver it lives in, is among `processes`.
fn runs_the_caller(dispatch: &Dispatch, caller: &Caller) -> bool {
    if dispatch.host != machine_id() {
        return false;
    }
    if let Some(driver) = dispatch.driver {
        // A tool shell of an in-process agent has no terminal; the app's own panes do.
        return !caller.attended
            && dispatch.status == DispatchStatus::Running
            && caller.processes.contains(&driver);
    }
    dispatch.pid.is_some_and(|pid| {
        caller.processes.contains(&pid)
            && group_state(pid, dispatch.pid_started.as_ref()) == GroupState::Running
    })
}

fn agent_of(task: &Task, run: &Run, dispatch: &Dispatch) -> AgentId {
    AgentId {
        run_id: run.meta.id.clone(),
        task_id: task.id.clone(),
        dispatch_id: dispatch.id.clone(),
        worker: dispatch.kind == DispatchKind::Worker,
    }
}

/// Who `caller` is. A key that is unknown, closed or another dispatch's than the one the
/// caller descends from is an error, never a lesser caller.
pub fn identify(store: &Store, caller: &Caller) -> Result<Actor, OrchestrationError> {
    let hash = caller
        .proof
        .as_deref()
        .map(|proof| lumen_common::hash::sha256_hex(proof.as_bytes()));
    let (mut keyed, mut descends) = (None, Vec::new());
    if hash.is_some() || !caller.processes.is_empty() {
        for run_id in store.list_run_ids()? {
            let found = store.inspect_run(&run_id, |run| {
                for task in &run.tasks {
                    for dispatch in &task.dispatches {
                        if dispatch.status == DispatchStatus::Running
                            && hash.is_some()
                            && dispatch.key_hash == hash
                        {
                            keyed = Some(agent_of(task, run, dispatch));
                        }
                        if runs_the_caller(dispatch, caller) {
                            descends.push(agent_of(task, run, dispatch));
                        }
                    }
                }
            });
            // A run that cannot be read has no agent to speak for.
            drop(found);
        }
    }
    if hash.is_some() && keyed.is_none() {
        return Err(refused("the dispatch key is unknown or closed"));
    }
    if let Some(keyed) = &keyed
        && !descends.is_empty()
        && !descends
            .iter()
            .any(|agent| agent.dispatch_id == keyed.dispatch_id)
    {
        return Err(refused("the dispatch key belongs to another agent"));
    }
    // Several dispatches in one driver look alike from outside: without a key the caller is
    // an agent, and which one is not guessed.
    let ambiguous = keyed.is_none() && descends.len() > 1;
    let found = keyed.or_else(|| descends.pop().filter(|_| !ambiguous));
    Ok(match found {
        Some(agent) => Actor::Agent(Some(agent)),
        None if caller.marked || ambiguous => Actor::Agent(None),
        None if caller.surface == (Surface::Cli { confirmed: true }) => Actor::Terminal,
        None => Actor::Coordinator,
    })
}

/// Whether a process works on the task now.
fn has_live_dispatch(task: &Task) -> bool {
    task.dispatches.iter().any(|dispatch| {
        dispatch.status == DispatchStatus::Running
            && (dispatch.in_process
                || dispatch.pid.is_some_and(|pid| {
                    group_state(pid, dispatch.pid_started.as_ref()) != GroupState::Gone
                }))
    })
}

/// Whether the gate the task waits at is a person's to judge.
fn for_a_person(task: &Task) -> bool {
    // Accepting a held result is a person's too.
    let held = task.state == TaskState::Passed
        && task
            .result
            .as_ref()
            .is_some_and(|result| result.holds().is_some());
    held || matches!(
        task.gates.get(task.gate_index as usize),
        Some(GateSpec::Spec(spec)) if spec.verify == SpecVerifier::Person
    )
}

/// Whether `actor` may do `action` to the run; `run_id` is `None` for what concerns no run.
pub fn authorize(
    store: &Store,
    actor: &Actor,
    run_id: Option<&str>,
    action: Action<'_>,
) -> Result<(), OrchestrationError> {
    let run = run_id.map(|id| store.load_run(id)).transpose()?;
    let task = |id: &str| run.as_ref().and_then(|run| run.task(id));
    match actor {
        Actor::Person => Ok(()),
        Actor::Terminal => {
            let approval = matches!(
                action,
                Action::Judge { .. } | Action::DecidePermission | Action::ReviewFolder
            );
            if approval && !store.load_config().terminal_approvals {
                return Err(refused("answer this in the Lumen window"));
            }
            Ok(())
        }
        Actor::Coordinator => match action {
            Action::Send { from } if task(from).is_some() => {
                Err(refused("only a task's own agent sends as that task"))
            }
            Action::Report { task: id } | Action::Judge { task: id }
                if task(id).is_some_and(has_live_dispatch) =>
            {
                Err(refused(
                    "an agent works on this task: it reports for itself",
                ))
            }
            Action::Judge { task: id } if task(id).is_some_and(for_a_person) => Err(refused(
                "this gate is a person's: answer it in the Lumen window or at a terminal",
            )),
            Action::Configure { grants: true } | Action::ReviewFolder => Err(refused(
                "a person decides this: in the Lumen window or at a terminal",
            )),
            _ => Ok(()),
        },
        Actor::Agent(None) => Err(refused(
            "an agent without the key of a running dispatch may not do this",
        )),
        Actor::Agent(Some(agent)) => {
            let own_run = run_id == Some(agent.run_id.as_str());
            // A run this agent's own dispatch started.
            let own_child = run.as_ref().is_some_and(|run| {
                run.meta.parent.as_deref()
                    == Some(&format!(
                        "{}/{}/{}",
                        agent.run_id, agent.task_id, agent.dispatch_id
                    ))
            });
            let allowed = match action {
                Action::Send { from: who } | Action::ReadInbox { agent: who } => {
                    own_run && who == agent.task_id
                }
                Action::Report { task } => own_run && agent.worker && task == agent.task_id,
                Action::AskPermission { task } => own_run && task == agent.task_id,
                Action::Start => true,
                Action::Change | Action::Drive => own_child,
                Action::Judge { .. }
                | Action::DecidePermission
                | Action::Configure { .. }
                | Action::ReviewFolder => false,
            };
            if allowed {
                Ok(())
            } else {
                Err(refused(
                    "an agent acts only for its own task, and never decides or judges",
                ))
            }
        }
    }
}
