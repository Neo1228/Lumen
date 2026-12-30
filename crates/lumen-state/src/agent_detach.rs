//! Agent turns that go on while the app is closed.
//!
//! Where terminals are kept in the terminal daemon, the agent of an ACP turn is started there
//! too. `agent_turns.json` remembers which reply each one is writing, and the next launch joins
//! it: the reply is rebuilt from the lines the daemon kept and the cards the agent waits on come
//! back. Without a daemon (headless runs, Windows without the daemon opt-in, an older daemon)
//! the agent is a child of the app and ends with it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumen_core::jobs::{Job, JobPoll};
use lumen_provider::{AgentSession, ChatRequest, Effort, HarnessMode, HostLink, TokenBudget};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::approvals::Owner;
use crate::model::RoleKind;
use crate::turn_machine::Run;

const STORE_FILE: &str = "agent_turns.json";
/// How long a launch waits for the app that just quit to let go of its agents.
const RELEASE_WAIT: Duration = Duration::from_millis(500);

/// A turn whose agent the daemon may hold.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct HeldTurn {
    session: String,
    provider: String,
    model: String,
    effort: Effort,
    mode: HarnessMode,
    cwd: PathBuf,
    /// Index of the reply in the chat.
    message: usize,
    /// What the agent session had cost before this turn.
    #[serde(default)]
    cost: Option<f64>,
}

/// What a launch found of the turns the last run left.
#[derive(Default)]
pub(crate) struct HeldPlan {
    /// Chats whose agent still works: their replies are not interrupted.
    pub(crate) running: BTreeSet<String>,
    /// Turns to join.
    join: Vec<HeldTurn>,
    /// Turns whose agent is gone.
    lost: Vec<HeldTurn>,
}

fn key(session: &str) -> String {
    format!(
        "turn-{:016x}",
        lumen_core::hash::fnv1a64(session.as_bytes())
    )
}

fn load(data_dir: &Path) -> Vec<HeldTurn> {
    std::fs::read_to_string(data_dir.join(STORE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn store(data_dir: &Path, turns: &[HeldTurn]) {
    let path = data_dir.join(STORE_FILE);
    if turns.is_empty() {
        let _ = std::fs::remove_file(path);
    } else if let Ok(text) = serde_json::to_string(turns) {
        let _ = lumen_core::fsutil::write_private(&path, text);
    }
}

/// Turns whose agent a client still held at launch.
pub(crate) struct HeldWait {
    turns: Vec<HeldTurn>,
    job: Job<Vec<(String, bool)>>,
}

/// The daemon's agent sessions once the quitting app let go of `keys`. Runs on a worker.
fn released_agents(data_dir: &Path, keys: &[String]) -> Vec<(String, bool)> {
    #[cfg(any(unix, windows))]
    {
        lumen_terminal::daemon::agent::list_released(data_dir, keys, RELEASE_WAIT)
            .into_iter()
            .map(|one| (one.key, one.attached))
            .collect()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (data_dir, keys);
        Vec::new()
    }
}

#[cfg(any(unix, windows))]
mod daemon_host {
    use std::io::{self, Write};
    use std::path::PathBuf;

    use lumen_provider::{AgentHost, AgentLaunch, HostedAgent, HostedControl, HostedEvent};
    use lumen_terminal::daemon::PersistTarget;
    use lumen_terminal::daemon::agent::{self, AgentControl, AgentEvent, AgentProgram};

    /// The terminal daemon of one data folder, as a home for agents.
    pub(super) struct DaemonHost {
        pub(super) data_dir: PathBuf,
    }

    struct Control(AgentControl);

    impl Write for Control {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    impl HostedControl for Control {
        fn pin(&mut self) {
            self.0.pin();
        }

        fn keep_note(&mut self, note: &str) {
            self.0.keep_note(note);
        }

        fn stop(&mut self) {
            self.0.stop();
        }

        fn close(&mut self) {
            self.0.close();
        }
    }

    fn hosted(joined: agent::AgentSession) -> HostedAgent {
        let mut events = joined.events;
        HostedAgent {
            note: joined.note,
            truncated: joined.truncated,
            events: Box::new(move || {
                events.next_event().map(|event| match event {
                    AgentEvent::Line {
                        client: false,
                        text,
                    } => HostedEvent::Agent(text),
                    AgentEvent::Line { client: true, text } => HostedEvent::Client(text),
                    AgentEvent::Oversized { bytes } => HostedEvent::Oversized { bytes },
                    AgentEvent::Live => HostedEvent::Live,
                    AgentEvent::Exit { code, stderr } => HostedEvent::Exit { code, stderr },
                })
            }),
            control: Box::new(Control(joined.control)),
        }
    }

    impl AgentHost for DaemonHost {
        fn start(&self, key: &str, launch: &AgentLaunch) -> Result<HostedAgent, String> {
            let target = PersistTarget {
                data_dir: self.data_dir.clone(),
                key: key.to_owned(),
                launch: None,
                replace: false,
            };
            let program = launch.program.to_string_lossy();
            agent::start(
                &target,
                &AgentProgram {
                    cwd: &launch.cwd,
                    program: &program,
                    args: &launch.args,
                    env: &launch.env,
                },
            )
            .map(hosted)
        }

        fn attach(&self, key: &str) -> Result<HostedAgent, String> {
            agent::attach(&self.data_dir, key).map(hosted)
        }

        fn stop(&self, key: &str) {
            let _ = agent::end(&self.data_dir, key);
        }
    }
}

/// The daemon's agent sessions as (key, held by a client). `None` without a daemon to ask.
fn daemon_agents(data_dir: &Path) -> Option<Vec<(String, bool)>> {
    #[cfg(any(unix, windows))]
    {
        lumen_terminal::daemon::agent::list(data_dir)
            .ok()
            .map(|all| all.into_iter().map(|one| (one.key, one.attached)).collect())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = data_dir;
        None
    }
}

impl State {
    fn daemon_link(&self, session: &str, reattach: bool) -> Option<HostLink> {
        #[cfg(any(unix, windows))]
        {
            self.daemon_allowed().then(|| HostLink {
                host: Arc::new(daemon_host::DaemonHost {
                    data_dir: self.host.data_dir.clone(),
                }),
                key: key(session),
                reattach,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (session, reattach);
            None
        }
    }

    /// Offer the daemon to the agent of the turn of chat `session` that is about to start with
    /// `request`, and remember that it writes the reply at `message`.
    pub(crate) fn hold_agent_turn(&mut self, session: &str, request: &ChatRequest, message: usize) {
        self.forget_held_turn(session);
        let Some(slot) = &request.agent_session else {
            return;
        };
        if !lumen_provider::provider_traits(&request.provider).acp_agent {
            return;
        }
        let Some(link) = self.daemon_link(session, false) else {
            return;
        };
        slot.set_host(link);
        let mut held = load(&self.host.data_dir);
        held.push(HeldTurn {
            session: session.to_owned(),
            provider: request.provider.clone(),
            model: request.model.clone(),
            effort: request.effort,
            mode: request.mode,
            cwd: request.cwd.clone(),
            message,
            cost: slot.cost(),
        });
        store(&self.host.data_dir, &held);
    }

    /// The turn of `session` ended: no later run has anything to join.
    pub(crate) fn forget_held_turn(&mut self, session: &str) {
        let mut held = load(&self.host.data_dir);
        let before = held.len();
        held.retain(|turn| turn.session != session);
        if held.len() != before {
            store(&self.host.data_dir, &held);
        }
    }

    /// The agent slot of the running turn of `session`, when a daemon was offered to it.
    pub(crate) fn hosted_slot(&self, session: &str) -> Option<Arc<AgentSession>> {
        let run = self.chat.turn.chat(session)?.current()?;
        self.chat
            .approval
            .agent_sessions
            .live_slot(session, &run.provider)
            .filter(|slot| slot.host().is_some())
    }

    /// At launch: which turns of the last run are still running, and which are gone.
    pub(crate) fn plan_held_turns(&mut self) -> HeldPlan {
        let mut plan = HeldPlan::default();
        let held = load(&self.host.data_dir);
        if held.is_empty() {
            return plan;
        }
        // Only the desktop app joins them; anything else leaves them and their replies alone.
        if self.host.headless || crate::platform::launched_headless() {
            plan.running = held.into_iter().map(|turn| turn.session).collect();
            return plan;
        }
        let allowed = self.daemon_link("", false).is_some();
        let agents = allowed
            .then(|| daemon_agents(&self.host.data_dir))
            .flatten()
            .unwrap_or_default();
        let mut waiting = Vec::new();
        for turn in held {
            let name = key(&turn.session);
            match agents.iter().find(|(agent, _)| *agent == name) {
                // Another window runs it, or the app that just quit has not let go yet.
                Some((_, true)) => {
                    plan.running.insert(turn.session.clone());
                    waiting.push(turn);
                }
                Some((_, false)) => {
                    plan.running.insert(turn.session.clone());
                    plan.join.push(turn);
                }
                None => plan.lost.push(turn),
            }
        }
        self.await_release(waiting);
        plan
    }

    /// Look again, on a worker, at the turns whose agent is still held.
    fn await_release(&mut self, turns: Vec<HeldTurn>) {
        if turns.is_empty() {
            return;
        }
        let data_dir = self.host.data_dir.clone();
        let keys: Vec<String> = turns.iter().map(|turn| key(&turn.session)).collect();
        self.chat.held_wait = Some(HeldWait {
            turns,
            job: Job::spawn(move || released_agents(&data_dir, &keys)),
        });
    }

    /// Join the turns the quitting app has let go of; what another window still holds stays
    /// with it.
    pub(crate) fn poll_held_turns(&mut self) -> bool {
        let Some(wait) = &self.chat.held_wait else {
            return false;
        };
        let agents = match wait.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(agents) => Some(agents),
            JobPoll::Lost => None,
        };
        let Some(wait) = self.chat.held_wait.take() else {
            return false;
        };
        let Some(agents) = agents else {
            return false;
        };
        // A chat that started another turn meanwhile has dropped its record.
        let records = load(&self.host.data_dir);
        let mut plan = HeldPlan::default();
        for turn in wait.turns {
            if !records.iter().any(|held| held.session == turn.session) {
                continue;
            }
            let name = key(&turn.session);
            match agents.iter().find(|(agent, _)| *agent == name) {
                Some((_, true)) => {}
                Some((_, false)) => plan.join.push(turn),
                None => plan.lost.push(turn),
            }
        }
        let changed = !plan.join.is_empty() || !plan.lost.is_empty();
        if self.mark_lost_turns(&plan) {
            self.save();
        }
        self.join_held_turns(plan);
        changed
    }

    /// Mark the replies whose agent is gone as interrupted. True when something changed.
    pub(crate) fn mark_lost_turns(&mut self, plan: &HeldPlan) -> bool {
        let mut changed = false;
        for turn in &plan.lost {
            if let Some(reply) = self
                .chats
                .session_position(&turn.session)
                .and_then(|index| self.chats.sessions.get_mut(index))
                .and_then(|session| session.messages.get_mut(turn.message))
                .filter(|msg| msg.role == RoleKind::Assistant && !msg.error)
            {
                crate::chat::mark_interrupted(reply);
                changed = true;
            }
            self.forget_held_turn(&turn.session);
        }
        changed
    }

    /// Join the agents that went on without the app.
    pub(crate) fn join_held_turns(&mut self, plan: HeldPlan) {
        for turn in plan.join {
            self.join_held_turn(&turn);
        }
    }

    fn join_held_turn(&mut self, turn: &HeldTurn) {
        let reply = self
            .chats
            .session_position(&turn.session)
            .and_then(|index| self.chats.sessions.get(index))
            .and_then(|session| session.messages.get(turn.message))
            .is_some_and(|msg| msg.role == RoleKind::Assistant);
        let Some(link) = self.daemon_link(&turn.session, true) else {
            return;
        };
        // The chat or its reply is gone: nobody will read what the agent does.
        if !reply {
            // Ending it asks the daemon, which is not the window thread's to wait for.
            std::thread::spawn(move || link.host.stop(&link.key));
            self.forget_held_turn(&turn.session);
            return;
        }
        if self.turn_admission(&turn.session, Some(&turn.cwd)).is_err() {
            return;
        }
        // The turn runs under the selection it started with, not the one on screen.
        let selected = (
            std::mem::replace(&mut self.models.provider, turn.provider.clone()),
            std::mem::replace(&mut self.models.model, turn.model.clone()),
            std::mem::replace(&mut self.models.mode, turn.mode),
        );
        let turn_id = self.chat.turn.next_id();
        let hook = self.approval_hook_for(Owner::Turn(turn_id), &turn.provider);
        let approval = self.with_saved_rules(hook, &turn.provider, &turn.cwd);
        let slot = self.agent_slot(
            &turn.session,
            &turn.provider,
            turn.message.saturating_sub(1),
            turn.message + 1,
        );
        if let Some(slot) = &slot {
            slot.set_cost(turn.cost);
            slot.set_host(link);
            slot.set_held(true);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let request = ChatRequest {
            provider: turn.provider.clone(),
            model: turn.model.clone(),
            effort: turn.effort,
            mode: turn.mode,
            cwd: turn.cwd.clone(),
            extra_roots: self.turn_extra_roots(false, &turn.cwd),
            system: String::new(),
            messages: Vec::new(),
            cancel: Arc::clone(&cancel),
            approval,
            mcp_servers: Vec::new(),
            budget: TokenBudget::default(),
            agent_session: slot,
            side: false,
            diagnostics: Some(self.diagnostics_hook()),
            env: Default::default(),
        };
        self.checkpoint_begin_turn(&turn.session, turn.message, &turn.cwd);
        let rx = crate::chat::spawn_joined_turn(Arc::clone(&self.models.providers), request);
        let mut run = Run::new(Some(rx), cancel, turn.cwd.clone(), turn.message);
        run.stale_text = true;
        run.stale_thought = true;
        run.joined = true;
        run.ended_calls = self
            .chats
            .session_position(&turn.session)
            .and_then(|index| self.chats.sessions.get(index))
            .and_then(|session| session.messages.get(turn.message))
            .into_iter()
            .flat_map(|msg| &msg.tools)
            .filter(|note| !note.id.is_empty() && note.state() != lumen_common::ToolStatus::Running)
            .map(|note| note.id.clone())
            .collect();
        self.begin_chat_turn(&turn.session, run, turn_id);
        (self.models.provider, self.models.model, self.models.mode) = selected;
        self.save();
    }
}
