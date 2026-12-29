//! ChatAgents: scenes for `lumen --scene <name>`.
//!
//! Only the ChatAgents owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use lumen_core::session::{Msg, ToolNote};

use crate::State;

/// A 40x24 PNG picture for the lightbox scene (generated stripes, no external files).
const LIGHTBOX_PNG: &str = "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";

/// The registry list of the `agents-registry` scenes: one row for each way an agent is offered.
/// The first row shows the command Add would save: npx -y @tools/packaged-agent@1.4.0 --acp
const REGISTRY: &str = r#"{"version":"1.0.0","agents":[
    {"id":"packaged","name":"Packaged agent","version":"1.4.0","license":"Apache-2.0",
     "description":"Runs through Node.js at a fixed version",
     "distribution":{"npx":{"package":"@tools/packaged-agent@1.4.0","args":["--acp"]}}},
    {"id":"python","name":"Python agent","version":"0.3.1","license":"MIT",
     "description":"Runs through uv","distribution":{"uvx":{"package":"python-agent==0.3.1"}}},
    {"id":"native","name":"Native agent","version":"2.0.0","license":"BSD-3-Clause",
     "description":"Ships as a program to install first","website":"https://agents.invalid/native",
     "distribution":{"binary":{"darwin-aarch64":{"cmd":"./native-agent"},
     "linux-x86_64":{"cmd":"./native-agent"},"windows-x86_64":{"cmd":"native-agent.exe"}}}}
]}"#;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("chat-evidence", |state| state.scene_evidence_chat()),
    ("ko-chat-evidence", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_evidence_chat();
    }),
    ("evidence", |state| state.scene_evidence_page()),
    ("ko-evidence", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_evidence_page();
    }),
    ("evidence-run", |state| state.scene_evidence_run()),
    ("ko-evidence-run", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_evidence_run();
    }),
    ("orchestration-spec", |state| {
        state.scene_orchestration_spec()
    }),
    ("ko-orchestration-spec", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_orchestration_spec();
    }),
    ("settings-routing", |state| state.scene_settings_routing()),
    ("ko-settings-routing", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_routing();
    }),
    ("agents-registry", |state| {
        state.scene_agent_registry(REGISTRY);
    }),
    ("ko-agents-registry", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_registry(REGISTRY);
    }),
    ("agent-changed", |state| state.scene_agent_changed()),
    ("ko-agent-changed", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_changed();
    }),
    ("ko-trust-dialog", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_trust_dialog();
    }),
    ("prompt-outline", |state| state.scene_prompt_outline()),
    ("ko-prompt-outline", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_prompt_outline();
    }),
    ("agent-preset-editor", |state| {
        state.scene_agent_preset_editor();
    }),
    ("ko-agent-preset-editor", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_preset_editor();
    }),
    ("ko-export-dialog", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_export_dialog();
    }),
    ("chat-lightbox", |state| state.scene_chat_lightbox()),
    ("chat-subagents", |state| state.scene_chat_subagents()),
    ("dark-chat-subagents", |state| {
        state.set_theme(true);
        state.scene_chat_subagents();
    }),
    ("ko-chat-subagents", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_subagents();
    }),
    ("chat-subagents-running", |state| {
        state.scene_chat_subagents_running(false);
    }),
    ("dark-chat-subagents-running", |state| {
        state.set_theme(true);
        state.scene_chat_subagents_running(false);
    }),
    ("ko-chat-subagents-running", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_subagents_running(false);
    }),
    ("chat-subagents-approval", |state| {
        state.scene_chat_subagents_running(true);
    }),
    ("ko-chat-subagents-approval", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(true);
        state.scene_chat_subagents_running(true);
    }),
    ("settings-mcp-sign-in", |state| {
        state.scene_settings_mcp_sign_in()
    }),
    ("ko-settings-mcp-sign-in", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(true);
        state.scene_settings_mcp_sign_in();
    }),
    ("ko-settings-provider-key", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_provider_key();
    }),
    ("settings-saved-approvals", |state| {
        state.scene_settings_saved_approvals();
    }),
    ("ko-settings-saved-approvals", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(true);
        state.scene_settings_saved_approvals();
    }),
    ("approval-rule-stale", |state| {
        state.scene_approval_rule_stale();
    }),
    ("ko-approval-rule-stale", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(true);
        state.scene_approval_rule_stale();
    }),
];

impl State {
    /// Scene: the outline of a chat with several prompts.
    pub(crate) fn scene_prompt_outline(&mut self) {
        self.new_session();
        let turns = [
            "Find why the retry delay never resets.",
            "Cap the retry delay at 30 seconds.",
            "Add a test for the cap.",
            "Update the changelog entry.",
        ];
        if let Some(session) = self.active_session_mut() {
            session.messages = turns
                .into_iter()
                .flat_map(|ask| [Msg::user(ask), Msg::assistant("Done.")])
                .collect();
        }
        self.open_prompt_outline();
    }

    /// Scene: a turn that delegated to a subagent, its steps open under the task call.
    pub(crate) fn scene_chat_subagents(&mut self) {
        self.new_session();
        let ask = Msg::user("Find why the retry delay never resets.");
        let mut answer = Msg::assistant("The delay is only reset after a stable connection.");
        let call = |id: &str, parent: &str, name: &str, detail: &str, result: &str| ToolNote {
            id: id.to_owned(),
            parent: parent.to_owned(),
            name: name.to_owned(),
            detail: detail.to_owned(),
            status: "completed".to_owned(),
            result: result.to_owned(),
        };
        answer.tools = vec![
            call(
                "task",
                "",
                "Task",
                "Explore: trace the retry delay",
                "Found it in backoff.rs",
            ),
            call(
                "task/1",
                "task",
                lumen_provider::SUBAGENT_MESSAGE,
                "Reading the retry module first.",
                "Reading the retry module first.",
            ),
            call("r1", "task", "Read", "src/retry.rs", ""),
            call("g1", "task", "Grep", "reset_delay", "2 matches"),
            call("e1", "", "Edit", "src/backoff.rs", ""),
        ];
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer];
            let key = format!("{}:1", session.id);
            self.toggle_details(key.clone());
            self.toggle_details(format!("tool.{key}.0"));
        }
    }

    /// Scene: three subagents of one turn working at the same time and a fourth that is done,
    /// each with its latest step and spend; optionally one of them asks for an approval.
    pub(crate) fn scene_chat_subagents_running(&mut self, asking: bool) {
        self.new_session();
        let ask = Msg::user("Check the retry code, its tests and the docs at the same time.");
        let mut answer = Msg::assistant("");
        let call = |id: &str, parent: &str, name: &str, detail: &str, status: &str| ToolNote {
            id: id.to_owned(),
            parent: parent.to_owned(),
            name: name.to_owned(),
            detail: detail.to_owned(),
            status: status.to_owned(),
            result: String::new(),
        };
        let usage = lumen_provider::SUBAGENT_USAGE;
        answer.tools = vec![
            call(
                "a",
                "",
                "task",
                "scout: trace where the retry delay is reset",
                "running",
            ),
            call("a/u", "a", usage, "11800 640 0.004200", "running"),
            call("a/1", "a", "read_file", "read_file src/backoff.rs", "done"),
            call("a/2", "a", "search_files", "reset_delay", "running"),
            call(
                "b",
                "",
                "task",
                "worker: add a regression test for the reset",
                "running",
            ),
            call("b/u", "b", usage, "23100 1900 0.011800", "running"),
            call("b/1", "b", "edit", "edit src/backoff_tests.rs", "running"),
            call(
                "c",
                "",
                "task",
                "tester: run the retry tests and report failures",
                "running",
            ),
            call("c/u", "c", usage, "4100 210 0.001300", "running"),
            call("c/1", "c", "run_command", "cargo test retry", "running"),
            call("d", "", "task", "reviewer: check the retry docs", "done"),
            call("d/u", "d", usage, "9000 480 0.003100", "done"),
        ];
        let Some((index, session_id)) = self
            .active_session_mut()
            .map(|session| {
                session.messages = vec![ask, answer];
                session.id.clone()
            })
            .map(|id| (self.active_index(), id))
        else {
            return;
        };
        self.agent_slot(&session_id, "lumen-native", 0, 2);
        if asking {
            self.scene_subagent_approval();
        }
        self.simulate_turn(Some((index, 1)));
    }

    /// Scene: the commands a project always allows, with what each is bound to.
    pub(crate) fn scene_settings_saved_approvals(&mut self) {
        self.show_settings_anchor(crate::SettingsPane::Repository, "repo-approvals");
        let saved = |command: &str, bound_to: &str| crate::settings::SavedApproval {
            command: command.to_owned(),
            bound_to: bound_to.to_owned(),
        };
        self.app.settings_ui.git.approvals = vec![
            saved("cargo test --workspace", ""),
            saved(
                "sh scripts/build.sh --release",
                "scripts/build.sh (4f1c09ae)",
            ),
            saved("git push origin main", "https://git.invalid/team/app.git"),
        ];
    }

    /// Scene: MCP servers waiting for, running and past their browser sign-in.
    pub(crate) fn scene_settings_mcp_sign_in(&mut self) {
        use crate::SettingsField as F;
        self.show_settings_pane(crate::SettingsPane::Mcp);
        for name in ["issues", "wiki", "search", "crm"] {
            self.mcp_form_open(None);
            self.settings_set_text(F::McpName, name);
            self.settings_set_text(F::McpTarget, &format!("https://{name}.invalid/mcp"));
            self.mcp_form_submit();
        }
        self.mcp_auth_scene();
    }

    /// Scene: the AI Accounts form ready for an OpenAI-compatible key.
    pub(crate) fn scene_settings_provider_key(&mut self) {
        self.accounts_open_key_form("openai");
        self.show_settings_anchor(crate::SettingsPane::Accounts, "accounts-provider");
    }

    /// Scene: the image lightbox over the chat, zoomed and rotated once, with its controls.
    pub(crate) fn scene_chat_lightbox(&mut self) {
        self.scene_chat_rich();
        self.composer
            .pending_images
            .push(lumen_provider::ImageAttachment {
                name: "diagram.png".into(),
                media_type: "image/png".into(),
                data: LIGHTBOX_PNG.into(),
            });
        self.open_pending_image(0);
        self.zoom_image_lightbox(1.25);
        self.rotate_image_lightbox(true);
    }
}
