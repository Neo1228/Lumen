//! What limits how many agents work: the slots of this computer and the money of a run.

use std::sync::PoisonError;

use super::*;
use crate::model::AgentConfig;
use crate::model::{BUDGET_REACHED, Blocked, SessionRef, Spend};
use crate::provider::provider_of;
use crate::store::{Slot, Waiter};

/// Below this nothing more is started: half a dollar.
const MIN_SHARE: u64 = 500_000;

/// What the budget allows one more dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Share {
    /// Set this much aside, in millionths of a dollar; 0 without a budget.
    Reserve(u64),
    Exhausted,
}

/// The waiters of a driver's runs, and the runs that were refused a slot since their last tick.
#[derive(Debug, Default)]
pub(super) struct Queue {
    waiters: HashMap<String, Option<Waiter>>,
    refused: BTreeSet<String>,
}

/// The budget of a tree of runs: what it was started with, plus what a person added. The
/// saved settings were only its default.
fn budget_of(own: u64, added: u64) -> u64 {
    if own == 0 {
        added
    } else {
        own.saturating_add(added)
    }
}

/// What a dispatch sets aside is reckoned from.
#[derive(Clone, Copy, Debug)]
enum Basis {
    /// Its backend takes a cap, and its real cost replaces what is set aside: one of the
    /// `slots` the run can still fill.
    Capped { slots: u64 },
    /// What such an agent cost on average in the run.
    Mean(u64),
    /// Nothing is known of the agent, and what is set aside may be all that is ever counted:
    /// one of the run's `unfinished` tasks, this one among them.
    Unknown { unfinished: u64 },
}

/// The share of `left` for one more dispatch.
fn share_of(left: u64, basis: Basis) -> Share {
    if left < MIN_SHARE {
        return Share::Exhausted;
    }
    let share = match basis {
        Basis::Capped { slots } => left / slots.max(1),
        Basis::Mean(mean) => mean,
        Basis::Unknown { unfinished } => (left / unfinished.max(1)).max(MIN_SHARE),
    };
    Share::Reserve(share.min(left))
}

impl Orchestrator {
    /// The run at the top of `run`'s nesting, and the budget its settings give it.
    pub(super) fn root_of(&self, meta: &RunMeta) -> (String, u64) {
        let mut root = (meta.id.clone(), meta.config.budget_microusd);
        let mut parent = meta.parent.clone();
        // No deeper than any nesting can be.
        for _ in 0..16 {
            let Some(id) = parent
                .as_deref()
                .and_then(|parent| parent.split('/').next())
            else {
                break;
            };
            let Ok((above, budget, next)) = self.store.inspect_run(id, |above| {
                let meta = &above.meta;
                (
                    meta.id.clone(),
                    meta.config.budget_microusd,
                    meta.parent.clone(),
                )
            }) else {
                break;
            };
            root = (above, budget);
            parent = next;
        }
        root
    }

    /// Ask the budget of `run`'s tree for one more agent of `program`. Call it inside the
    /// store lock that records the dispatch, or two drivers hand out the same money.
    pub(super) fn share(
        &self,
        run: &Run,
        program: &str,
        capped: bool,
    ) -> Result<Share, OrchestrationError> {
        let (root_id, root_budget) = self.root_of(&run.meta);
        let budget = budget_of(root_budget, self.store.added_budget(&root_id)?);
        if budget == 0 {
            return Ok(Share::Reserve(0));
        }
        let mut spend = Spend::default();
        let (mut reserved, mut costs) = (0_u64, Vec::new());
        let mut family = vec![root_id.clone()];
        family.extend(self.store.nested_runs(&root_id)?);
        for id in family {
            // Without it the money it used is unknown, and nothing more may be handed out.
            self.store.inspect_run(&id, |other| {
                for dispatch in other.tasks.iter().flat_map(|task| &task.dispatches) {
                    spend.add(dispatch);
                    if dispatch.status == DispatchStatus::Running {
                        reserved = reserved.saturating_add(dispatch.reserved_microusd);
                    } else if dispatch.agent == program
                        && let Some(cost) = dispatch.usage.and_then(|usage| usage.cost_microusd)
                    {
                        costs.push(cost);
                    }
                }
            })?;
        }
        let basis = if capped {
            let ready = run
                .tasks
                .iter()
                .filter(|task| task.state == TaskState::Ready)
                .count();
            let free = graph::free_slots(run, self.concurrency(run));
            Basis::Capped {
                slots: u64::try_from(free.min(ready)).unwrap_or(u64::MAX),
            }
        } else if costs.is_empty() {
            let unfinished = run
                .tasks
                .iter()
                .filter(|task| !task.state.is_terminal())
                .count();
            Basis::Unknown {
                unfinished: u64::try_from(unfinished).unwrap_or(u64::MAX),
            }
        } else {
            let count = u64::try_from(costs.len()).unwrap_or(u64::MAX);
            Basis::Mean(costs.iter().sum::<u64>() / count.max(1))
        };
        let left = budget
            .saturating_sub(spend.charged_microusd())
            .saturating_sub(reserved);
        Ok(share_of(left, basis))
    }

    /// Say on a ready task that the budget holds it.
    pub(super) fn wait_for_budget(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.note_waiting(run_id, task_id, BUDGET_REACHED)
    }

    /// A slot for one agent of `run`, or `None` while others are ahead. A nested run borrows
    /// its parent dispatch's before it queues.
    pub(super) fn claim_slot(
        &self,
        run: &Run,
        reviewer: bool,
    ) -> Result<Option<Slot>, OrchestrationError> {
        if let Some(dispatch) = run
            .meta
            .parent
            .as_deref()
            .and_then(|p| p.rsplit('/').next())
            && let Some(loan) = self.store.borrow_slot(dispatch)
        {
            return Ok(Some(loan));
        }
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let waiter = queue.waiters.entry(run.meta.id.clone()).or_default();
        let class = u8::from(!reviewer);
        let slot = self
            .store
            .take_slot(run.meta.config.max_agents, class, waiter)?;
        if slot.is_none() {
            queue.refused.insert(run.meta.id.clone());
        }
        Ok(slot)
    }

    /// Say on a ready task that no slot is free.
    pub(super) fn wait_for_slot(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        let max = self.store.load_run(run_id)?.meta.config.max_agents;
        let why = format!("no free agent slot (at most {max})");
        self.note_waiting(run_id, task_id, &why)
    }

    /// A run that was refused nothing since the last look keeps no place in the queue.
    pub(super) fn leave_queue(&self, run_id: &str) {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if !queue.refused.remove(run_id) {
            queue.waiters.remove(run_id);
        }
    }

    /// Say why a ready task does not start. It costs no attempt and no slot.
    pub(super) fn note_waiting(
        &self,
        run_id: &str,
        task_id: &str,
        why: &str,
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Ok(());
            };
            if task.state != TaskState::Ready || task.error.as_deref() == Some(why) {
                return Ok(());
            }
            task.error = Some(why.to_owned());
            store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// The backend stopped the agent at its share: neither a failure of the work nor of the
    /// machinery. Once it is started again; the second time the task waits for a person.
    pub(super) fn stopped_at_cap(&self, finished: &Finished) -> Result<(), OrchestrationError> {
        let (run_id, task_id) = (finished.run_id.as_str(), finished.task_id.as_str());
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            graph::park_task(&mut run, task_id, false, now_secs());
            if let Some(task) = run.task_mut(task_id) {
                task.cap_stops = task.cap_stops.saturating_add(1);
                if task.cap_stops > 1 {
                    task.blocked = Some(Blocked {
                        reason: BUDGET_REACHED.to_owned(),
                        until: None,
                        program_wide: false,
                    });
                }
            }
            Self::persist_outcome(store, run_id, &mut run, task_id)
        })
    }

    /// The cap the backend is handed for a dispatch, and the session an earlier one of the
    /// same task and agent left.
    pub(super) fn turn_limits(
        &self,
        run_id: &str,
        task_id: &str,
        dispatch_id: &str,
    ) -> Result<(u64, Option<SessionRef>), OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let task = run.task(task_id).ok_or_else(|| unknown_task(task_id))?;
        let Some(current) = task.dispatches.iter().find(|d| d.id == dispatch_id) else {
            return Ok((0, None));
        };
        let cap = if current.uncapped {
            0
        } else {
            current.reserved_microusd
        };
        // A reviewer judges with fresh eyes.
        let session = (current.kind == DispatchKind::Worker)
            .then(|| {
                task.dispatches
                    .iter()
                    .rev()
                    .filter(|earlier| {
                        earlier.id != current.id
                            && earlier.kind == current.kind
                            && earlier.agent == current.agent
                    })
                    .find_map(|earlier| earlier.session.clone())
            })
            .flatten();
        Ok((cap, session))
    }

    /// Keep what the agent of a dispatch reported, whether or not its result still counts.
    pub(super) fn keep_report(&self, finished: &Finished) -> Result<(), OrchestrationError> {
        let session = finished.output.session.clone();
        let mut usage = finished.output.usage;
        if usage.is_none() && session.is_none() {
            return Ok(());
        }
        if let Some(usage) = &mut usage {
            usage.incomplete |= finished.output.timed_out;
        }
        self.store.with_lock(|store| {
            let mut run = store.load_run(&finished.run_id)?;
            let Some(task) = run.task_mut(&finished.task_id) else {
                return Ok(());
            };
            let Some(dispatch) = task
                .dispatches
                .iter_mut()
                .find(|dispatch| dispatch.id == finished.dispatch_id)
            else {
                return Ok(());
            };
            dispatch.usage = usage;
            // What was set aside stays noted: it is what counts if the cost is unknown.
            dispatch.session = session;
            store.append_event(&finished.run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }
}

impl Orchestrator {
    /// Whether the agent's backend stops it at a cost cap; a command agent's never does.
    pub(crate) fn takes_cost_cap(&self, kind: AgentKind, program: &str) -> bool {
        let agent = AgentConfig {
            program: program.to_owned(),
            args: Vec::new(),
        };
        kind == AgentKind::Provider
            && self
                .host
                .as_deref()
                .is_some_and(|host| host.takes_cost_cap(&provider_of(&agent).0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_never_add_up_to_more_than_what_is_left() {
        let (mut left, mut slots) = (3_000_000_u64, 6_u64);
        let mut shared = 0;
        while let Share::Reserve(share) = share_of(left, Basis::Capped { slots }) {
            shared += share;
            left -= share;
            slots = slots.saturating_sub(1).max(1);
        }
        assert!(shared <= 3_000_000, "{shared}");
        assert_eq!(
            share_of(2_000_000, Basis::Mean(9_000_000)),
            Share::Reserve(2_000_000)
        );
        assert_eq!(
            share_of(499_999, Basis::Capped { slots: 1 }),
            Share::Exhausted
        );
        // Silent agents: ten dollars over five tasks, never less than the smallest share.
        let unknown = |left, unfinished| share_of(left, Basis::Unknown { unfinished });
        assert_eq!(unknown(10_000_000, 5), Share::Reserve(2_000_000));
        assert_eq!(unknown(1_000_000, 5), Share::Reserve(MIN_SHARE));
        assert_eq!(unknown(600_000, 0), Share::Reserve(600_000));
        assert_eq!(budget_of(3, 0), 3);
        assert_eq!(budget_of(3, 2), 5);
        // Started without one: only what a person adds since.
        assert_eq!(budget_of(0, 9), 9);
    }

    #[test]
    fn asking_the_budget_reads_only_the_runs_of_its_tree() {
        let dir = lumen_common::testutil::TestDir::new("budget-looks");
        let mut orch = Orchestrator::open(&dir.join("data"));
        let spec = TaskSpec {
            id: "a".to_owned(),
            title: "a".to_owned(),
            prompt: "a".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let mut settings = orch.config().clone();
        settings.budget_microusd = 5_000_000;
        orch.save_config(settings).expect("config");
        let mut start = || {
            orch.start_with_specs("goal", None, None, vec![spec.clone()], dir.to_path_buf())
                .expect("run")
        };
        let first = start();
        for _ in 0..30 {
            start();
        }
        crate::store::LOOKS.with(|looks| looks.set(0));
        orch.share(&first, "claude", false).expect("share");
        let looks = crate::store::LOOKS.with(std::cell::Cell::get);
        assert!(looks <= 2, "{looks} runs read");
    }
}
