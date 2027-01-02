//! Scenes for the dialogs no other scene opens, so the sweeps and the pictures reach them.

use super::*;
use crate::agent_maintain::AgentCommandPrompt;
use lumen_agents::maintain::CommandKind;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("automation-delete", |state| {
        state.scene_automations_editor();
        state.automation_editor_close();
        state.automation_request_delete("nightly-audit");
    }),
    ("bot-new", |state| {
        state.scene_bots("page");
        state.bots_open_new();
    }),
    ("bot-import", |state| {
        state.scene_bots("page");
        state.bots_open_import();
    }),
    ("bot-share", |state| {
        state.scene_bots("page");
        state.bots_open_share();
    }),
    ("skills-install", |state| {
        state.scene_skills();
        state.skills_install_open();
    }),
    ("skills-share", |state| {
        state.scene_skills();
        state.scene_skills_shared();
    }),
    ("link-ask", |state| {
        state.scene_browser_history();
        state.browser_ask_link("https://example.com/docs/guide", |_| true);
    }),
    ("browser-clear", |state| {
        state.scene_browser_history();
        state.browser_ask_clear(crate::BrowserClearKind::Cookies);
    }),
    ("agent-command", |state| state.scene_agent_command()),
];

impl State {
    /// The path a shared skill bundle was written to, shown without writing one.
    fn scene_skills_shared(&mut self) {
        self.pages.skills.share_path = Some("~/.lumen/shared/release-notes.bundle".to_owned());
    }

    /// The question before Lumen runs an agent's installer.
    fn scene_agent_command(&mut self) {
        self.fleet.agent_launch.maintain.prompt = Some(AgentCommandPrompt {
            agent: "claude",
            name: "Claude".to_owned(),
            kind: CommandKind::Install,
            command: "curl -fsSL https://claude.ai/install.sh | bash".to_owned(),
            via_shell: true,
        });
    }
}
