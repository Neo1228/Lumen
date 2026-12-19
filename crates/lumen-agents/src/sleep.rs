//! Hibernation of idle agent tabs: stop the process of a finished background agent after a quiet
//! window and bring the same conversation back when the tab is shown again.
//!
//! The planner is pure: the caller passes a snapshot of each tab and the clock. A tab sleeps only
//! when every condition holds; each refusal has a [`Keep`] reason for tooltips and tests.

use serde::{Deserialize, Serialize};

use crate::launch::{LaunchPlan, LaunchRequest, Permission, ResumeTarget, plan};
use crate::spec::{AgentSpec, Platform};

/// Default idle window before a finished agent sleeps.
pub const DEFAULT_IDLE_MS: u64 = 30 * 60 * 1000;
/// Shortest accepted window.
pub const MIN_IDLE_MS: u64 = 60 * 1000;
/// Longest accepted window.
pub const MAX_IDLE_MS: u64 = 24 * 60 * 60 * 1000;

/// Agents whose session identity is reliable enough to resume after the process was stopped.
pub const HIBERNATABLE: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "antigravity",
    "opencode",
    "pi",
    "mimo-code",
    "droid",
    "grok",
    "devin",
    "omp",
];

/// The user's settings for hibernation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub idle_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_ms: DEFAULT_IDLE_MS,
        }
    }
}

/// An idle window inside the accepted range, or the default.
#[must_use]
pub fn effective_idle_ms(value: Option<u64>) -> u64 {
    value
        .filter(|ms| (MIN_IDLE_MS..=MAX_IDLE_MS).contains(ms))
        .unwrap_or(DEFAULT_IDLE_MS)
}

/// Turn state of an agent tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Working,
    /// Blocked on something other than the user (auth, a permission hook).
    Blocked,
    /// Waiting for the user (question, approval).
    Waiting,
    /// The last turn finished.
    Done,
}

/// The provider's identity of the conversation, needed to resume it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
}

/// What the planner knows about one agent tab. Times are milliseconds on one monotonic clock.
#[derive(Clone, Debug)]
pub struct TabSnapshot {
    /// Caller's tab id.
    pub tab: u64,
    /// Catalog id of the agent running in the tab.
    pub agent: String,
    pub state: AgentState,
    /// When the tab entered `state`.
    pub state_since_ms: u64,
    /// Last keystroke sent to the tab.
    pub last_input_ms: Option<u64>,
    /// Last output byte.
    pub last_output_ms: Option<u64>,
    /// The tab is visible in any pane.
    pub visible: bool,
    /// Subagents or teammates still attached to the pane.
    pub live_subagents: u32,
    /// An orchestration dispatch is unsettled.
    pub dispatch_pending: bool,
    /// A remote device drives the terminal.
    pub remote_driving: bool,
    /// The process is alive (a tab already stopped is not planned again).
    pub process_alive: bool,
    pub session: Option<SessionRef>,
}

/// Why a tab stays running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Disabled,
    NotAHibernatableAgent,
    NoSession,
    NotRunning,
    NotDone,
    Visible,
    SubagentsAttached,
    DispatchPending,
    RemoteDriving,
    /// Input or output arrived after the agent finished, or it is not idle long enough yet.
    NotIdleLongEnough,
}

/// What the planner decided for one tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Sleep { tab: u64 },
    Keep { tab: u64, reason: Keep },
}

/// Decide for one tab at `now_ms`.
#[must_use]
pub fn evaluate(tab: &TabSnapshot, settings: &Settings, now_ms: u64) -> Verdict {
    let keep = |reason| Verdict::Keep {
        tab: tab.tab,
        reason,
    };
    if !settings.enabled {
        return keep(Keep::Disabled);
    }
    if !HIBERNATABLE.contains(&crate::catalog::canonical_id(&tab.agent)) {
        return keep(Keep::NotAHibernatableAgent);
    }
    if !tab.process_alive {
        return keep(Keep::NotRunning);
    }
    if tab.state != AgentState::Done {
        return keep(Keep::NotDone);
    }
    if tab.visible {
        return keep(Keep::Visible);
    }
    if tab.live_subagents > 0 {
        return keep(Keep::SubagentsAttached);
    }
    if tab.dispatch_pending {
        return keep(Keep::DispatchPending);
    }
    if tab.remote_driving {
        return keep(Keep::RemoteDriving);
    }
    if tab.session.as_ref().is_none_or(|s| s.id.is_empty()) {
        return keep(Keep::NoSession);
    }
    // The clock starts at the last `done`; any later keystroke or output restarts it.
    let idle_since = [
        Some(tab.state_since_ms),
        tab.last_input_ms,
        tab.last_output_ms,
    ]
    .into_iter()
    .flatten()
    .max()
    .unwrap_or(tab.state_since_ms);
    if now_ms.saturating_sub(idle_since) < effective_idle_ms(Some(settings.idle_ms)) {
        return keep(Keep::NotIdleLongEnough);
    }
    Verdict::Sleep { tab: tab.tab }
}

/// Tabs to put to sleep now, in tab order.
#[must_use]
pub fn plan_sleep(tabs: &[TabSnapshot], settings: &Settings, now_ms: u64) -> Vec<u64> {
    let mut out: Vec<u64> = tabs
        .iter()
        .filter_map(|tab| match evaluate(tab, settings, now_ms) {
            Verdict::Sleep { tab } => Some(tab),
            Verdict::Keep { .. } => None,
        })
        .collect();
    out.sort_unstable();
    out
}

/// What is kept of a sleeping tab: enough to relaunch the same conversation with the same
/// launch choices. Persisted as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepRecord {
    pub agent: String,
    pub session: SessionRef,
    pub cwd: String,
    #[serde(default)]
    pub user_args: Vec<String>,
    #[serde(default)]
    pub user_env: Vec<(String, String)>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub permission: Permission,
    /// Seconds since the Unix epoch.
    pub slept_at: u64,
}

impl SleepRecord {
    /// The launch that resumes the conversation. `program` is the resolved executable.
    #[must_use]
    pub fn wake_plan(
        &self,
        spec: &AgentSpec,
        program: Option<&str>,
        platform: Platform,
    ) -> LaunchPlan {
        let mut req = LaunchRequest::new(spec, platform);
        req.program = program;
        req.user_args = &self.user_args;
        req.user_env = &self.user_env;
        req.model = self.model.as_deref();
        req.permission = self.permission;
        req.resume = Some(ResumeTarget {
            id: &self.session.id,
            transcript_path: self.session.transcript_path.as_deref(),
        });
        plan(&req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::spec;
    use crate::launch::PlanNote;

    const MIN: u64 = 60_000;

    fn tab() -> TabSnapshot {
        TabSnapshot {
            tab: 1,
            agent: "claude".into(),
            state: AgentState::Done,
            state_since_ms: 0,
            last_input_ms: None,
            last_output_ms: None,
            visible: false,
            live_subagents: 0,
            dispatch_pending: false,
            remote_driving: false,
            process_alive: true,
            session: Some(SessionRef {
                id: "abc".into(),
                transcript_path: None,
            }),
        }
    }

    fn on() -> Settings {
        Settings {
            enabled: true,
            idle_ms: 30 * MIN,
        }
    }

    fn verdict(t: &TabSnapshot, now: u64) -> Verdict {
        evaluate(t, &on(), now)
    }

    #[test]
    fn a_finished_hidden_idle_agent_sleeps() {
        assert_eq!(verdict(&tab(), 30 * MIN), Verdict::Sleep { tab: 1 });
        assert_eq!(
            verdict(&tab(), 30 * MIN - 1),
            Verdict::Keep {
                tab: 1,
                reason: Keep::NotIdleLongEnough
            }
        );
    }

    #[test]
    fn input_and_output_restart_the_clock() {
        let mut t = tab();
        t.last_input_ms = Some(20 * MIN);
        assert!(matches!(verdict(&t, 49 * MIN), Verdict::Keep { .. }));
        assert_eq!(verdict(&t, 50 * MIN), Verdict::Sleep { tab: 1 });
        t.last_output_ms = Some(40 * MIN);
        assert!(matches!(verdict(&t, 60 * MIN), Verdict::Keep { .. }));
    }

    #[test]
    fn every_guard_keeps_the_agent_running() {
        let now = 24 * 60 * MIN;
        type Edit = Box<dyn Fn(&mut TabSnapshot)>;
        let cases: [(&str, Edit, Keep); 8] = [
            (
                "working",
                Box::new(|t| t.state = AgentState::Working),
                Keep::NotDone,
            ),
            (
                "waiting",
                Box::new(|t| t.state = AgentState::Waiting),
                Keep::NotDone,
            ),
            ("visible", Box::new(|t| t.visible = true), Keep::Visible),
            (
                "subagents",
                Box::new(|t| t.live_subagents = 2),
                Keep::SubagentsAttached,
            ),
            (
                "dispatch",
                Box::new(|t| t.dispatch_pending = true),
                Keep::DispatchPending,
            ),
            (
                "remote",
                Box::new(|t| t.remote_driving = true),
                Keep::RemoteDriving,
            ),
            ("nosession", Box::new(|t| t.session = None), Keep::NoSession),
            (
                "dead",
                Box::new(|t| t.process_alive = false),
                Keep::NotRunning,
            ),
        ];
        for (name, edit, reason) in cases {
            let mut t = tab();
            edit(&mut t);
            assert_eq!(verdict(&t, now), Verdict::Keep { tab: 1, reason }, "{name}");
        }
        let mut t = tab();
        t.agent = "cursor".into();
        assert_eq!(
            verdict(&t, now),
            Verdict::Keep {
                tab: 1,
                reason: Keep::NotAHibernatableAgent
            }
        );
        assert_eq!(
            evaluate(&tab(), &Settings::default(), now),
            Verdict::Keep {
                tab: 1,
                reason: Keep::Disabled
            }
        );
    }

    #[test]
    fn legacy_ids_are_accepted() {
        let mut t = tab();
        t.agent = "cursor-agent".into();
        assert!(matches!(
            verdict(&t, 99 * MIN),
            Verdict::Keep {
                reason: Keep::NotAHibernatableAgent,
                ..
            }
        ));
    }

    #[test]
    fn idle_window_is_clamped_to_the_accepted_range() {
        assert_eq!(effective_idle_ms(Some(5_000)), DEFAULT_IDLE_MS);
        assert_eq!(effective_idle_ms(Some(MIN_IDLE_MS)), MIN_IDLE_MS);
        assert_eq!(effective_idle_ms(Some(MAX_IDLE_MS + 1)), DEFAULT_IDLE_MS);
        assert_eq!(effective_idle_ms(None), DEFAULT_IDLE_MS);
    }

    #[test]
    fn plan_sleep_lists_tabs_in_order() {
        let mut a = tab();
        a.tab = 9;
        let mut b = tab();
        b.tab = 3;
        let mut c = tab();
        c.tab = 5;
        c.visible = true;
        assert_eq!(plan_sleep(&[a, b, c], &on(), 31 * MIN), [3, 9]);
    }

    #[test]
    fn wake_replays_the_launch_choices_with_resume() {
        let record = SleepRecord {
            agent: "claude".into(),
            session: SessionRef {
                id: "abc".into(),
                transcript_path: None,
            },
            cwd: "/work".into(),
            user_args: vec!["--verbose".into()],
            user_env: vec![("K".into(), "v".into())],
            model: Some("opus".into()),
            permission: Permission::Yolo,
            slept_at: 1,
        };
        let planned = record.wake_plan(
            spec("claude").unwrap(),
            Some("/bin/claude"),
            Platform::Linux,
        );
        assert_eq!(planned.program, "/bin/claude");
        assert_eq!(
            planned.args,
            [
                "--resume",
                "abc",
                "--verbose",
                "--dangerously-skip-permissions",
                "--model",
                "opus"
            ]
        );
        assert_eq!(planned.env, [("K".to_owned(), "v".to_owned())]);
        assert!(planned.post_start.is_none());
        // A record round-trips through JSON.
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<SleepRecord>(&json).unwrap(), record);
    }

    #[test]
    fn an_agent_without_a_resume_form_wakes_fresh_with_a_note() {
        let record = SleepRecord {
            agent: "aider".into(),
            session: SessionRef {
                id: "x".into(),
                transcript_path: None,
            },
            cwd: "/w".into(),
            user_args: vec![],
            user_env: vec![],
            model: None,
            permission: Permission::Manual,
            slept_at: 0,
        };
        let planned = record.wake_plan(spec("aider").unwrap(), None, Platform::Linux);
        assert!(planned.notes.contains(&PlanNote::ResumeUnavailable));
    }
}
