//! Resumable sessions listed under each agent.

use super::*;
use lumen_agents::ForkStyle;

impl State {
    pub fn agent_expanded(&self) -> Option<&str> {
        self.fleet.agent_launch.expanded.as_deref()
    }

    pub fn agent_sessions(&self) -> &[AgentSessionEntry] {
        &self.fleet.agent_launch.sessions
    }

    pub fn agent_sessions_loading(&self) -> bool {
        self.fleet.agent_launch.sessions_loading
    }

    /// Start (or restart) the Claude/Codex session scan for the current workspace.
    pub fn refresh_agent_sessions(&mut self) {
        let home = self
            .fleet
            .agent_launch
            .sessions_home
            .clone()
            .or_else(home_dir);
        let Some(home) = home else {
            self.fleet.agent_launch.sessions.clear();
            self.fleet.agent_launch.sessions_loading = false;
            self.fleet.agent_launch.sessions_job = None;
            return;
        };
        let workspace = self.ws.cwd.clone();
        if self.fleet.agent_launch.sessions_workspace.as_ref() != Some(&workspace) {
            // Another workspace lists other sessions: start at its newest.
            self.fleet.agent_launch.list.rewind();
        }
        self.fleet.agent_launch.sessions_workspace = Some(workspace.clone());
        self.fleet.agent_launch.sessions_loading = true;
        self.fleet.agent_launch.sessions_job = Some(Job::spawn(move || {
            discover_agent_sessions(&home, &workspace)
        }));
    }

    /// Expand or collapse the settings panel of one agent row.
    pub fn toggle_agent_expanded(&mut self, id: &str) {
        if self.fleet.agent_launch.expanded.as_deref() == Some(id) {
            self.fleet.agent_launch.expanded = None;
            if self
                .fleet
                .agent_launch
                .editing
                .as_ref()
                .is_some_and(|(editing, _)| editing == id)
            {
                self.fleet.agent_launch.editing = None;
                self.fleet.agent_launch.edit_field.set_text("");
            }
        } else {
            self.fleet.agent_launch.expanded = Some(id.to_owned());
        }
    }

    /// Resume a past session in the terminal with the agent's own resume form
    /// (`claude --resume <id>`, `codex resume <id>`, ...).
    pub fn resume_agent_session(&mut self, agent: &str, session_id: &str) -> bool {
        self.resume_or_fork_agent_session(agent, session_id, false)
    }

    /// Start a copy of a past session in a new terminal tab (`claude --resume <id>
    /// --fork-session`, `codex fork <id>`). False when the agent cannot fork.
    pub fn fork_agent_session(&mut self, agent: &str, session_id: &str) -> bool {
        self.resume_or_fork_agent_session(agent, session_id, true)
    }

    pub(super) fn resume_or_fork_agent_session(
        &mut self,
        agent: &str,
        session_id: &str,
        fork: bool,
    ) -> bool {
        let Some((row, program, env)) = self.launch_target(agent) else {
            return false;
        };
        let args = split_tokens(&row.args);
        let prefix: Vec<String> = split_tokens(&row.command).into_iter().skip(1).collect();
        let model = (!row.model.trim().is_empty()).then(|| row.model.trim().to_owned());
        let resume = lumen_agents::launch::ResumeTarget {
            id: session_id,
            transcript_path: None,
        };
        let planned = self.plan_agent_launch(
            &row,
            &LaunchChoices {
                program: &program,
                prefix_args: &prefix,
                user_args: &args,
                env: &env,
                model: model.as_deref(),
                prompt: None,
                resume: Some(resume),
                permission: None,
            },
        );
        let mut planned = planned;
        if fork {
            match lumen_agents::spec(row.id).and_then(|spec| spec.fork) {
                Some(ForkStyle::Flag(flag)) => planned.args.push(flag.to_owned()),
                Some(ForkStyle::Subcommand(subcommand)) => {
                    let Some(at) = planned.args.iter().position(|arg| arg == "resume") else {
                        return false;
                    };
                    planned.args[at] = subcommand.to_owned();
                }
                None => return false,
            }
        }
        let title = format!("{} {}", row.name, if fork { "fork" } else { "resume" });
        self.fleet.agent_launch.last_request = None;
        add_task_roots(
            row.id,
            &mut planned.args,
            &self.task_extra_roots(&self.ws.cwd),
        );
        let ok = self.spawn_agent_program(&row, planned, &title, false);
        if ok {
            let permission = permission_of(self.fleet.agent_launch.prefs.permission_for(row.id));
            let session = lumen_agents::sleep::SessionRef {
                id: session_id.to_owned(),
                transcript_path: None,
            };
            self.register_tab_agent(AgentLaunchRecord {
                agent: row.spec.id,
                user_args: args,
                user_env: env,
                model,
                permission,
                // A fork is a new conversation; its id is found from the agent's files later.
                session: (!fork).then_some(session),
            });
        }
        ok
    }

    /// Hand the list its sessions: scenes and tests never scan the account's home.
    pub(crate) fn set_agent_sessions_for_scene(&mut self, sessions: Vec<AgentSessionEntry>) {
        self.fleet.agent_launch.sessions = sessions;
        self.fleet.agent_launch.sessions_job = None;
        self.fleet.agent_launch.sessions_loading = false;
        self.fleet.agent_launch.sessions_workspace = Some(self.ws.cwd.clone());
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Point session discovery at a test home instead of the account's home.
    pub fn set_agent_sessions_home_for_test(&mut self, home: PathBuf) {
        self.fleet.agent_launch.sessions_home = Some(home);
    }
}
