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
use std::time::{Duration, Instant};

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
            let _ = lumen_terminal::daemon::kill_session(&self.data_dir, key);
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
                    data_dir: self.data_dir.clone(),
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
        if !request.provider.starts_with("acp-") {
            return;
        }
        let Some(link) = self.daemon_link(session, false) else {
            return;
        };
        slot.set_host(link);
        let mut held = load(&self.data_dir);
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
        store(&self.data_dir, &held);
    }

    /// The turn of `session` ended: no later run has anything to join.
    pub(crate) fn forget_held_turn(&mut self, session: &str) {
        let mut held = load(&self.data_dir);
        let before = held.len();
        held.retain(|turn| turn.session != session);
        if held.len() != before {
            store(&self.data_dir, &held);
        }
    }

    /// The agent slot of the running turn of `session`, when a daemon was offered to it.
    pub(crate) fn hosted_slot(&self, session: &str) -> Option<Arc<AgentSession>> {
        let run = self.turn.chat(session)?.current()?;
        self.approval
            .agent_sessions
            .live_slot(session, &run.provider)
            .filter(|slot| slot.host().is_some())
    }

    /// At launch: which turns of the last run are still running, and which are gone.
    pub(crate) fn plan_held_turns(&mut self) -> HeldPlan {
        let mut plan = HeldPlan::default();
        let held = load(&self.data_dir);
        if held.is_empty() {
            return plan;
        }
        // Only the desktop app joins them; anything else leaves them and their replies alone.
        if self.headless || crate::platform::launched_headless() {
            plan.running = held.into_iter().map(|turn| turn.session).collect();
            return plan;
        }
        let allowed = self.daemon_link("", false).is_some();
        let deadline = Instant::now() + RELEASE_WAIT;
        let agents = loop {
            let agents = allowed
                .then(|| daemon_agents(&self.data_dir))
                .flatten()
                .unwrap_or_default();
            let busy = agents
                .iter()
                .any(|(name, attached)| *attached && held.iter().any(|t| key(&t.session) == *name));
            if !busy || Instant::now() >= deadline {
                break agents;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        for turn in held {
            let name = key(&turn.session);
            match agents.iter().find(|(agent, _)| *agent == name) {
                // Another window runs it.
                Some((_, true)) => {
                    plan.running.insert(turn.session);
                }
                Some((_, false)) => {
                    plan.running.insert(turn.session.clone());
                    plan.join.push(turn);
                }
                None => plan.lost.push(turn),
            }
        }
        plan
    }

    /// Mark the replies whose agent is gone as interrupted. True when something changed.
    pub(crate) fn mark_lost_turns(&mut self, plan: &HeldPlan) -> bool {
        let mut changed = false;
        for turn in &plan.lost {
            if let Some(reply) = self
                .session_position(&turn.session)
                .and_then(|index| self.sessions.get_mut(index))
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
            .session_position(&turn.session)
            .and_then(|index| self.sessions.get(index))
            .and_then(|session| session.messages.get(turn.message))
            .is_some_and(|msg| msg.role == RoleKind::Assistant);
        let Some(link) = self.daemon_link(&turn.session, true) else {
            return;
        };
        // The chat or its reply is gone: nobody will read what the agent does.
        if !reply {
            link.host.stop(&link.key);
            self.forget_held_turn(&turn.session);
            return;
        }
        if self.turn_admission(&turn.session, Some(&turn.cwd)).is_err() {
            return;
        }
        // The turn runs under the selection it started with, not the one on screen.
        let selected = (
            std::mem::replace(&mut self.provider, turn.provider.clone()),
            std::mem::replace(&mut self.model, turn.model.clone()),
            std::mem::replace(&mut self.mode, turn.mode),
        );
        let turn_id = self.turn.next_id();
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
        };
        self.checkpoint_begin_turn(&turn.session, turn.message, &turn.cwd);
        let rx = crate::chat::spawn_joined_turn(Arc::clone(&self.providers), request);
        let mut run = Run::new(Some(rx), cancel, turn.cwd.clone(), turn.message);
        run.stale_text = true;
        run.stale_thought = true;
        run.joined = true;
        self.begin_chat_turn(&turn.session, run, turn_id);
        (self.provider, self.model, self.mode) = selected;
        self.save();
    }
}
