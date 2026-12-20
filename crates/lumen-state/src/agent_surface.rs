//! Chat or terminal: where an agent opens by default.
//!
//! An installed agent CLI can open as a terminal tab (its own TUI) or as a chat session that
//! drives the CLI through its structured protocol. "Open agents as" sets the default for every
//! agent; one agent can override it. Chat is only possible where a structured backend exists
//! (Claude, Codex, and the agents that speak ACP); anything else keeps opening in a terminal.

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

/// Where an agent opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSurface {
    /// The agent's own CLI in a terminal tab.
    #[default]
    Terminal,
    /// A chat session backed by the CLI's structured protocol.
    Chat,
}

impl AgentSurface {
    pub const ALL: [Self; 2] = [Self::Terminal, Self::Chat];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Chat => "chat",
        }
    }
}

/// The chat provider that drives catalog agent `agent`, when one exists.
#[must_use]
pub fn chat_provider_for(agent: &str) -> Option<String> {
    let id = lumen_agents::canonical_id(agent);
    Some(match id {
        "claude" => "claude-cli".to_owned(),
        "codex" => "codex-cli".to_owned(),
        "qwen-code" => "acp-qwen".to_owned(),
        "aug" => "acp-auggie".to_owned(),
        "mimo-code" => "acp-mimo".to_owned(),
        other => format!("acp-{other}"),
    })
}

impl State {
    /// Where `agent` opens: its own choice, else the default.
    #[must_use]
    pub fn agent_surface(&self, agent: &str) -> AgentSurface {
        let prefs = &self.agent_launch.prefs;
        prefs
            .agent_surfaces
            .get(lumen_agents::canonical_id(agent))
            .copied()
            .unwrap_or(prefs.agent_default_surface)
    }

    /// The first usable model of the chat backend of `agent`.
    fn agent_chat_model(&self, agent: &str) -> Option<lumen_provider::ModelSpec> {
        let provider = chat_provider_for(agent)?;
        self.providers
            .models()
            .iter()
            .find(|model| model.provider == provider && model.available)
            .cloned()
    }

    /// True when `agent` can open as a chat (its backend was found).
    #[must_use]
    pub fn agent_chat_available(&self, agent: &str) -> bool {
        self.agent_chat_model(agent).is_some()
    }

    pub fn set_agent_default_surface(&mut self, surface: AgentSurface) {
        self.edit_pane_prefs(|p| p.agent_default_surface = surface);
    }

    /// Give one agent its own surface; `None` returns it to the default.
    pub fn set_agent_surface_override(&mut self, agent: &str, surface: Option<AgentSurface>) {
        let agent = lumen_agents::canonical_id(agent).to_owned();
        self.edit_pane_prefs(|p| match surface {
            Some(surface) => {
                p.agent_surfaces.insert(agent, surface);
            }
            None => {
                p.agent_surfaces.remove(&agent);
            }
        });
    }

    /// Open `agent` on its surface. A chat surface without a working backend falls back to the
    /// terminal (the status line says so).
    pub fn open_agent(&mut self, agent: &str, model: Option<&str>, prompt: Option<&str>) -> bool {
        if self.agent_surface(agent) == crate::agent_surface::AgentSurface::Chat {
            if self.open_agent_in_chat(agent, model, prompt) {
                return true;
            }
            let name = self.agent_cli_name(agent);
            let launched = self.launch_agent_cli_with(agent, model, prompt);
            if launched {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.name_opened_in_the_terminal_chat_is_not_available",
                    &[("name", crate::i18n::Arg::Str(&name))],
                ));
            }
            return launched;
        }
        self.launch_agent_cli_with(agent, model, prompt)
    }

    /// Start a new chat session on the agent's structured backend. False when there is none.
    pub fn open_agent_in_chat(
        &mut self,
        agent: &str,
        model: Option<&str>,
        prompt: Option<&str>,
    ) -> bool {
        if !self.agent_launch.prefs.agent_enabled(agent) {
            return false;
        }
        let Some(provider) = chat_provider_for(agent) else {
            return false;
        };
        let spec = self
            .providers
            .models()
            .iter()
            .filter(|spec| spec.provider == provider && spec.available)
            .find(|spec| model.is_some_and(|wanted| spec.id == wanted))
            .cloned()
            .or_else(|| self.agent_chat_model(agent));
        let Some(spec) = spec else {
            return false;
        };
        self.select_model(&spec.provider, &spec.id);
        self.new_session();
        self.select_center_chat();
        if let Some(prompt) = prompt.map(str::trim).filter(|p| !p.is_empty()) {
            self.send_prompt_text(prompt);
        }
        true
    }
}
