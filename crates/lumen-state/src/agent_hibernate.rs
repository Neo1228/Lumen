//! Hibernation of idle agent terminal tabs.
//!
//! A terminal tab that runs a catalog agent remembers how it was launched. When "Hibernate idle
//! agents" is on and a background tab has been quiet for the chosen window, its process stops;
//! the tab stays in the strip as "asleep" and showing it again relaunches the same conversation
//! (`claude --resume <id>`, `codex resume <id>`) with the same arguments, environment, model
//! and permission. The decision is `lumen_agents::sleep`; this module supplies the tab
//! snapshots, finds the conversation id on a worker and performs the stop and the wake.
//!
//! Conversation ids are read from the CLIs' own session files, which exists for Claude and Codex;
//! other agents never sleep until a status feed reports their session (see the catalog's
//! `HIBERNATABLE` list). The active tab never sleeps. "Done" is approximated by the tab's output
//! being quiet, as the workspace card does.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_agents::Platform;
use lumen_agents::launch::Permission;
use lumen_agents::sleep::{
    AgentState, SessionRef, Settings, SleepRecord, TabSnapshot, Verdict, evaluate,
};
use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use crate::agent_launch_sessions::discover_agent_sessions;
use crate::status::StatusMessage;
use crate::util::home_dir;

/// How often the planner looks at the background tabs.
const CHECK_EVERY: Duration = Duration::from_secs(15);
/// Output quiet for this long counts as "the agent finished its turn".
const DONE_QUIET: Duration = Duration::from_secs(4);
/// A scan that finds no conversation waits this long before the next one.
const SCAN_RETRY: Duration = Duration::from_secs(300);
/// Offset that keeps `now - quiet` from underflowing on the planner's millisecond clock.
const CLOCK_BASE_MS: u64 = 48 * 60 * 60 * 1000;

/// What a terminal tab remembers about the agent it runs.
#[derive(Clone, Debug)]
pub(crate) struct TabAgent {
    /// Identity of the tab's agent run (survives tab reordering).
    pub(crate) id: u64,
    /// Key of the tab's status row: hooks, OSC and title fallbacks of this tab write there.
    pub(crate) pane_key: String,
    pub(crate) agent: &'static str,
    pub(crate) user_args: Vec<String>,
    pub(crate) user_env: Vec<(String, String)>,
    pub(crate) model: Option<String>,
    pub(crate) permission: Permission,
    pub(crate) cwd: PathBuf,
    /// Unix seconds the agent started.
    pub(crate) launched: u64,
    pub(crate) session: Option<SessionRef>,
    /// Do not scan for the conversation before this.
    retry_after: Option<Instant>,
    /// Present while the tab's process is stopped.
    pub(crate) sleeping: Option<SleepRecord>,
}

/// Planner bookkeeping.
pub(crate) struct HibernateState {
    base: Instant,
    last_check: Option<Instant>,
    next_id: u64,
    /// A conversation scan: the tab run it is for, and the result.
    pub(crate) scan: Option<(u64, Job<Option<SessionRef>>)>,
    /// Run id the next terminal program belongs to (its status key carries it).
    pub(crate) pending_run: Option<u64>,
    /// Run id the last spawned agent program got, taken by the tab record.
    pub(crate) spawned_run: Option<u64>,
    /// Added to every tab's quiet time (tests).
    #[cfg(test)]
    pub(crate) skew: Duration,
}

impl Default for HibernateState {
    fn default() -> Self {
        Self {
            base: Instant::now(),
            last_check: None,
            next_id: 1,
            scan: None,
            pending_run: None,
            spawned_run: None,
            #[cfg(test)]
            skew: Duration::ZERO,
        }
    }
}

impl HibernateState {
    pub(crate) fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

/// How an agent was launched, remembered so a sleeping tab can be woken the same way.
#[derive(Clone, Debug)]
pub(crate) struct AgentLaunchRecord {
    pub(crate) agent: &'static str,
    pub(crate) user_args: Vec<String>,
    pub(crate) user_env: Vec<(String, String)>,
    pub(crate) model: Option<String>,
    pub(crate) permission: Permission,
    pub(crate) session: Option<SessionRef>,
}

impl TabAgent {
    pub(crate) fn new(id: u64, pane_key: String, launch: AgentLaunchRecord, cwd: PathBuf) -> Self {
        Self {
            id,
            pane_key,
            agent: launch.agent,
            user_args: launch.user_args,
            user_env: launch.user_env,
            model: launch.model,
            permission: launch.permission,
            cwd,
            launched: lumen_core::timeutil::now_secs(),
            session: launch.session,
            retry_after: None,
            sleeping: None,
        }
    }
}

impl State {
    /// Status key of agent run `run` in the shown dock group. One key per run, so two agent
    /// tabs in one group never share a status row.
    pub(crate) fn agent_run_key(&self, run: u64) -> String {
        format!("pane:{}:a{run}", self.term.group)
    }

    /// Reserve the status key of the agent run that the next terminal program starts.
    pub(crate) fn begin_agent_run(&mut self) -> u64 {
        let run = self.agent_launch.hibernate.next_id();
        self.agent_launch.hibernate.pending_run = Some(run);
        run
    }

    fn hibernate_settings(&self) -> Settings {
        let prefs = &self.agent_launch.prefs;
        Settings {
            enabled: prefs.hibernate_agents,
            idle_ms: u64::from(prefs.hibernate_idle_minutes.clamp(1, 1_440)) * 60_000,
        }
    }

    /// Tabs (other than the active one) that are asleep.
    #[must_use]
    pub fn sleeping_agent_tabs(&self) -> usize {
        self.term
            .tabs
            .iter()
            .filter(|tab| tab.agent.as_ref().is_some_and(|a| a.sleeping.is_some()))
            .count()
    }

    /// Look at the background agent tabs; stop the ones that have been idle long enough. Called
    /// from `tick`. True when a tab changed.
    pub(crate) fn poll_agent_hibernation(&mut self) -> bool {
        let mut changed = false;
        if let Some((run, job)) = self.agent_launch.hibernate.scan.as_ref() {
            let run = *run;
            match job.poll() {
                JobPoll::Pending => return false,
                JobPoll::Done(found) => {
                    self.agent_launch.hibernate.scan = None;
                    changed = self.finish_scan(run, found);
                }
                JobPoll::Lost => self.agent_launch.hibernate.scan = None,
            }
        }
        let settings = self.hibernate_settings();
        if !settings.enabled || self.headless {
            return changed;
        }
        let now = Instant::now();
        if self
            .agent_launch
            .hibernate
            .last_check
            .is_some_and(|at| now.duration_since(at) < CHECK_EVERY)
        {
            return changed;
        }
        self.agent_launch.hibernate.last_check = Some(now);
        changed | self.plan_hibernation(&settings, now)
    }

    fn plan_hibernation(&mut self, settings: &Settings, now: Instant) -> bool {
        #[cfg(test)]
        let skew = self.agent_launch.hibernate.skew;
        #[cfg(not(test))]
        let skew = Duration::ZERO;
        let now_ms = CLOCK_BASE_MS
            + u64::try_from(self.agent_launch.hibernate.base.elapsed().as_millis())
                .unwrap_or(0)
                .saturating_add(u64::try_from(skew.as_millis()).unwrap_or(0));
        let mut sleep_now: Option<u64> = None;
        let mut scan_for: Option<(u64, &'static str, PathBuf, u64)> = None;
        // Conversations the status feed reported, applied after the pass (the loop borrows tabs).
        let mut learned: Vec<(u64, SessionRef)> = Vec::new();
        for tab in &self.term.tabs {
            let (Some(agent), Some(session)) = (tab.agent.as_ref(), tab.session.as_ref()) else {
                continue;
            };
            if agent.sleeping.is_some() {
                continue;
            }
            let quiet = session.quiet_for().saturating_add(skew);
            let quiet_ms = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX);
            let quiet_since = now_ms.saturating_sub(quiet_ms);
            let facts = self.feed_facts(&agent.pane_key, now_ms, skew);
            if let Some(found) = facts.as_ref().and_then(|f| f.session.as_ref())
                && agent.session.as_ref() != Some(found)
            {
                learned.push((agent.id, found.clone()));
            }
            let known = facts
                .as_ref()
                .and_then(|f| f.session.clone())
                .or_else(|| agent.session.clone());
            // The feed's state is exact; without it, quiet output stands in for "done".
            let (state, state_since, live_subagents) = match &facts {
                Some(f) => (f.state, f.since, f.live),
                None => (
                    if quiet >= DONE_QUIET {
                        AgentState::Done
                    } else {
                        AgentState::Working
                    },
                    quiet_since,
                    0,
                ),
            };
            let scannable = matches!(agent.agent, "claude" | "codex");
            let snapshot = TabSnapshot {
                tab: agent.id,
                agent: agent.agent.to_owned(),
                state,
                state_since_ms: state_since,
                last_input_ms: None,
                last_output_ms: Some(quiet_since),
                visible: false,
                live_subagents,
                dispatch_pending: false,
                remote_driving: false,
                process_alive: session.exit_info().is_none(),
                // Claude and Codex conversations can be looked up in their session files, so
                // they are judged as if known; an unknown one is scanned for next. Other agents
                // sleep only once the feed reported their conversation.
                session: known.clone().or_else(|| {
                    scannable.then(|| SessionRef {
                        id: "?".to_owned(),
                        transcript_path: None,
                    })
                }),
            };
            if let Verdict::Sleep { tab } = evaluate(&snapshot, settings, now_ms) {
                if known.is_some() {
                    sleep_now = Some(tab);
                    break;
                }
                let retry_ok = agent.retry_after.is_none_or(|at| now >= at);
                if retry_ok && scan_for.is_none() {
                    scan_for = Some((tab, agent.agent, agent.cwd.clone(), agent.launched));
                }
            }
        }
        for (run, found) in learned {
            if let Some(agent) = self
                .term
                .tabs
                .iter_mut()
                .filter_map(|tab| tab.agent.as_mut())
                .find(|agent| agent.id == run)
            {
                agent.session = Some(found);
            }
        }
        if let Some(tab) = sleep_now {
            return self.sleep_agent_tab(tab);
        }
        if let Some((run, agent, cwd, launched)) = scan_for {
            let home = self.agent_launch.sessions_home().or_else(home_dir);
            let Some(home) = home else {
                self.mark_scan_retry(run);
                return false;
            };
            self.agent_launch.hibernate.scan = Some((
                run,
                Job::spawn(move || find_session(&home, &cwd, agent, launched)),
            ));
        }
        false
    }

    /// What the status feed knows about the tab whose status key is `pane_key`: its state, when
    /// that state began on the planner's clock, live children and the conversation id.
    fn feed_facts(&self, pane_key: &str, now_ms: u64, skew: Duration) -> Option<FeedFacts> {
        use crate::agent_status::StatusOrigin;
        let row = self.agent_status.store.row(pane_key).filter(|row| {
            matches!(row.origin, StatusOrigin::Hook | StatusOrigin::Osc) && !row.stale
        })?;
        let age = crate::agent_status::real_now_ms()
            .saturating_sub(row.state_started_at)
            .saturating_add(u64::try_from(skew.as_millis()).unwrap_or(0));
        let live = row
            .payload
            .subagents
            .iter()
            .filter(|child| child.state != crate::agent_status::AgentStatusState::Done)
            .count()
            + row.payload.background_tasks;
        Some(FeedFacts {
            state: feed_state(row.payload.state),
            since: now_ms.saturating_sub(age),
            live: u32::try_from(live).unwrap_or(u32::MAX),
            session: row
                .payload
                .provider_session
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(|id| SessionRef {
                    id: id.to_owned(),
                    transcript_path: row.payload.transcript_path.clone(),
                }),
        })
    }

    fn mark_scan_retry(&mut self, run: u64) {
        if let Some(agent) = self
            .term
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.agent.as_mut())
            .find(|agent| agent.id == run)
        {
            agent.retry_after = Some(Instant::now() + SCAN_RETRY);
        }
    }

    fn finish_scan(&mut self, run: u64, found: Option<SessionRef>) -> bool {
        let Some(session) = found else {
            self.mark_scan_retry(run);
            return false;
        };
        if let Some(agent) = self
            .term
            .tabs
            .iter_mut()
            .filter_map(|tab| tab.agent.as_mut())
            .find(|agent| agent.id == run)
        {
            agent.session = Some(session);
        }
        // The next planner pass sleeps the tab if it is still idle.
        self.agent_launch.hibernate.last_check = None;
        true
    }

    /// Stop the process of the background tab running agent run `run` and keep what wakes it.
    fn sleep_agent_tab(&mut self, run: u64) -> bool {
        let Some(tab) = self
            .term
            .tabs
            .iter_mut()
            .find(|tab| tab.agent.as_ref().is_some_and(|a| a.id == run))
        else {
            return false;
        };
        let (Some(agent), Some(session)) = (tab.agent.as_mut(), tab.session.as_mut()) else {
            return false;
        };
        let Some(conversation) = agent.session.clone() else {
            return false;
        };
        session.kill();
        let key = agent.pane_key.clone();
        self.agent_status.store.clear_pane(&key);
        let name = lumen_agents::spec(agent.agent).map_or(agent.agent, |spec| spec.label);
        agent.sleeping = Some(SleepRecord {
            agent: agent.agent.to_owned(),
            session: conversation,
            cwd: agent.cwd.to_string_lossy().into_owned(),
            user_args: agent.user_args.clone(),
            user_env: agent.user_env.clone(),
            model: agent.model.clone(),
            permission: agent.permission,
            slept_at: lumen_core::timeutil::now_secs(),
        });
        tab.session = None;
        tab.title = Some(crate::i18n::tr_args(
            "state.msg.name_asleep",
            &[("name", crate::i18n::Arg::Str(name))],
        ));
        true
    }

    /// The active tab holds a sleeping agent: relaunch its conversation. Called after a tab is
    /// shown.
    pub(crate) fn wake_sleeping_agent(&mut self) {
        let Some(record) = self
            .term
            .agent
            .as_ref()
            .and_then(|agent| agent.sleeping.clone())
        else {
            return;
        };
        let Some(spec) = lumen_agents::spec(&record.agent) else {
            return;
        };
        let program = self
            .agent_cli(spec.id)
            .and_then(|row| row.status.path())
            .map(str::to_owned);
        let planned = record.wake_plan(spec, program.as_deref(), Platform::current());
        let title = spec.label.to_owned();
        // The shell starts in the folder the agent ran in, not in the current workspace.
        let run = self.term.agent.as_ref().map(|agent| agent.id);
        self.agent_launch.hibernate.pending_run = run;
        let started = self.open_terminal_program_in(
            std::path::Path::new(&record.cwd),
            &planned.program,
            &planned.args,
            &planned.env,
            &title,
        );
        self.agent_launch.hibernate.spawned_run = None;
        match started {
            Ok(()) => {
                let key = run.map(|run| self.agent_run_key(run));
                if let Some(agent) = self.term.agent.as_mut() {
                    agent.sleeping = None;
                    agent.launched = lumen_core::timeutil::now_secs();
                    if let Some(key) = key {
                        agent.pane_key = key;
                    }
                }
                self.agent_launch.running = Some(spec.id);
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.name_resumed_after_sleeping",
                    &[("name", crate::i18n::Arg::Str(spec.label))],
                ));
            }
            Err(_) => {
                // Keep the record: showing the tab again retries.
            }
        }
    }

    /// Remember how the agent in the active tab was launched, for hibernation.
    pub(crate) fn register_tab_agent(&mut self, launch: AgentLaunchRecord) {
        let id = match self.agent_launch.hibernate.spawned_run.take() {
            Some(id) => id,
            None => self.agent_launch.hibernate.next_id(),
        };
        let key = self.agent_run_key(id);
        self.term.agent = Some(TabAgent::new(id, key, launch, self.cwd.clone()));
    }

    #[cfg(all(test, unix))]
    pub(crate) fn skew_hibernation_clock_for_test(&mut self, by: Duration) {
        self.agent_launch.hibernate.skew = by;
        self.agent_launch.hibernate.last_check = None;
    }
}

/// What a hook or OSC status row says about a tab.
struct FeedFacts {
    state: AgentState,
    since: u64,
    live: u32,
    session: Option<SessionRef>,
}

fn feed_state(state: Option<crate::agent_status::AgentStatusState>) -> AgentState {
    use crate::agent_status::AgentStatusState as S;
    match state {
        Some(S::Done) => AgentState::Done,
        Some(S::Blocked) => AgentState::Blocked,
        Some(S::Waiting) => AgentState::Waiting,
        Some(S::Working) | None => AgentState::Working,
    }
}

/// The newest conversation of `agent` in `cwd` that was written since the agent started.
pub(crate) fn find_session(
    home: &std::path::Path,
    cwd: &std::path::Path,
    agent: &str,
    launched: u64,
) -> Option<SessionRef> {
    discover_agent_sessions(home, cwd)
        .into_iter()
        .filter(|entry| entry.agent == agent && entry.updated + 10 >= launched)
        .max_by_key(|entry| entry.updated)
        .map(|entry| SessionRef {
            id: entry.id,
            transcript_path: None,
        })
}

impl State {
    /// Turn hibernation of idle agent tabs on or off.
    pub fn set_hibernate_agents(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.hibernate_agents = on);
    }

    /// Set the idle window in minutes (1 to 1440).
    pub fn set_hibernate_idle_minutes(&mut self, minutes: u32) {
        self.edit_pane_prefs(|p| p.hibernate_idle_minutes = minutes.clamp(1, 1_440));
    }

    /// Step the idle window through the offered values (5 minutes to 4 hours).
    pub fn step_hibernate_idle(&mut self, up: bool) {
        const STEPS: [u32; 9] = [1, 5, 10, 15, 30, 60, 120, 240, 1_440];
        self.edit_pane_prefs(|p| {
            let at = STEPS
                .iter()
                .position(|&m| m >= p.hibernate_idle_minutes)
                .unwrap_or(STEPS.len() - 1);
            let next = if up {
                (at + 1).min(STEPS.len() - 1)
            } else {
                at.saturating_sub(1)
            };
            p.hibernate_idle_minutes = STEPS[next];
        });
    }
}
