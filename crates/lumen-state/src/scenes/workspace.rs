//! Workspace, sidebar, dashboard, inbox and onboarding scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("home", |state| state.home()),
    ("inbox", |state| state.open_inbox()),
    ("inbox-populated", |state| state.scene_inbox_items()),
    ("inbox-working", |state| {
        state.scene_chat_working();
        state.scene_inbox_items();
    }),
    ("history", |state| state.scene_history()),
    ("artifacts", |state| state.scene_artifacts()),
    ("dashboard", |state| state.scene_dashboard()),
    ("light-dashboard", |state| {
        state.set_theme(false);
        state.scene_dashboard();
    }),
    ("dashboard-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_dashboard();
    }),
    ("sidebar-bots", |state| state.scene_bots("sidebar")),
    ("workspaces", |state| state.scene_workspaces()),
    ("workspaces-light", |state| {
        state.set_theme(false);
        state.scene_workspaces();
    }),
    ("new-workspace", |state| state.scene_new_workspace()),
    ("new-workspace-filled", |state| {
        state.scene_new_workspace_filled();
    }),
    ("ko-new-workspace", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_new_workspace();
    }),
    ("new-task", |state| state.scene_new_task()),
    ("ko-new-task", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_new_task();
    }),
    ("task-group", |state| state.scene_task_group()),
    ("ko-task-group", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_task_group();
    }),
    ("workspace-board", |state| state.scene_workspace_board()),
    ("cleanup", |state| state.scene_cleanup()),
    ("add-repo", |state| state.scene_add_repo()),
    ("add-repo-clone", |state| state.scene_add_repo_clone()),
    ("add-repo-error", |state| state.scene_add_repo_error()),
    ("light-add-repo-error", |state| {
        state.set_theme(false);
        state.scene_add_repo_error();
    }),
    ("setup-guide", |state| state.scene_setup_guide()),
    ("cleanup-confirm", |state| state.scene_cleanup_confirm()),
    ("ws-menu", |state| state.scene_ws_menu()),
    ("ws-menu-hand-to-bot", |state| {
        state.scene_ws_menu_hand_to_bot();
    }),
    ("dark-ws-menu-hand-to-bot", |state| {
        state.set_theme(true);
        state.scene_ws_menu_hand_to_bot();
    }),
    ("onboarding", |state| state.open_onboarding()),
    ("onboarding-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_onboarding();
    }),
    ("light-inbox", |state| {
        state.set_theme(false);
        state.scene_inbox_items();
    }),
    ("ko-inbox", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_inbox_items();
    }),
    ("light-new-workspace", |state| {
        state.set_theme(false);
        state.scene_new_workspace();
    }),
    ("light-workspace-board", |state| {
        state.set_theme(false);
        state.scene_workspace_board();
    }),
    ("light-cleanup", |state| {
        state.set_theme(false);
        state.scene_cleanup();
    }),
    ("light-cleanup-confirm", |state| {
        state.set_theme(false);
        state.scene_cleanup_confirm();
    }),
    ("light-onboarding", |state| {
        state.set_theme(false);
        state.open_onboarding();
    }),
    ("workspaces-search-empty", |state| {
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("sidebar-search-hover", |state| {
        state.scene_workspaces();
        state.handle_pointer_move(120.0, 92.0);
        state.set_hover(Some("nav.search".into()));
    }),
    ("workspaces-search-empty-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("confirm-delete", |state| state.scene_confirm_delete()),
    ("edit-details", |state| state.scene_edit_details()),
    ("edit-details-links", |state| {
        state.scene_edit_details_links()
    }),
    ("light-edit-details", |state| {
        state.set_theme(false);
        state.scene_edit_details();
    }),
    ("ko-edit-details-links", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_edit_details_links();
    }),
    ("confirm-delete-workspace", |state| {
        state.scene_confirm_delete_workspace();
    }),
    ("confirm-rename", |state| state.scene_confirm_rename()),
    ("pressed-button", |state| state.scene_pressed_button(true)),
    ("light-pressed-button", |state| {
        state.scene_pressed_button(false)
    }),
    ("pressed-row", |state| state.scene_pressed_row(true)),
    ("light-pressed-row", |state| state.scene_pressed_row(false)),
    ("pressed-chat", |state| state.scene_pressed_chat()),
    ("export-dialog", |state| state.scene_export_dialog()),
    ("sidebar-collapsed", |state| state.scene_sidebar_collapsed()),
    ("sidebar-light", |state| {
        state.set_theme(false);
        state.scene_workspaces();
    }),
    ("sidebar-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_workspaces();
    }),
    ("onboarding-folder", |state| {
        state.scene_onboarding_step(OnboardingStep::Folder);
    }),
    ("onboarding-folder-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::Folder);
    }),
    ("home-landing", |state| state.scene_home_landing()),
    ("ko-export-dialog", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_export_dialog();
    }),
    ("remote-sidebar", |state| {
        state.scene_remote_hosts();
    }),
    ("dark-remote-sidebar", |state| {
        state.set_theme(true);
        state.scene_remote_hosts();
    }),
    ("motion-onboarding-provider", |state| {
        state.open_onboarding();
        state.onboarding_go(OnboardingStep::Provider);
    }),
    ("motion-onboarding-provider-light", |state| {
        state.set_theme(false);
        state.open_onboarding();
        state.onboarding_go(OnboardingStep::Provider);
    }),
    ("motion-onboarding-provider-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_onboarding();
        state.onboarding_go(OnboardingStep::Provider);
    }),
];

impl State {
    /// The primary button of a dialog while it is held down.
    fn scene_pressed_button(&mut self, dark: bool) {
        self.set_theme(dark);
        self.scene_confirm_rename();
        self.host.scene_pressed = Some("confirm.accept");
    }

    /// A row of the session list while it is held down.
    fn scene_pressed_row(&mut self, dark: bool) {
        self.set_theme(dark);
        self.home();
        self.host.scene_pressed = Some("session.1");
    }

    /// The transcript while the pointer is held on empty space: it is no control and stays as it is.
    fn scene_pressed_chat(&mut self) {
        self.home();
        self.host.scene_pressed = Some("chat.flow");
    }

    pub(crate) fn scene_inbox_items(&mut self) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let title = self
            .active_session()
            .map(|session| session.title.clone())
            .unwrap_or_else(|| "Session".into());
        self.push_inbox(
            &lumen_i18n::tr_with(
                "state.msg.turn_complete_title",
                &[("title", &shorten(&title, 42))],
            ),
            "Finished the request and updated the workspace.",
            "turn",
            &session_id,
        );
        self.push_inbox(
            "Review PR #42",
            "Needs your approval before merging the reconnect fix.",
            "bot",
            &session_id,
        );
        self.push_inbox(
            "Worker #2 Done",
            "Implemented the fix and verified targeted tests.",
            "agent",
            &session_id,
        );
        self.push_inbox(
            "Reviewer #1 Done",
            "Found one regression risk in the reconnect loop.",
            "agent",
            &session_id,
        );
        self.push_inbox(
            "Approval needed",
            "Run cargo test --offline --workspace before committing.",
            "approval",
            &session_id,
        );
        self.push_inbox(
            "Background command failed",
            "cargo nextest run --offline -p lumen exited with code 101.",
            "error",
            &session_id,
        );
        // Seed two paired clients so the Activity page shows its paired-clients section.
        let now = self.display_now_secs();
        let devices = serde_json::json!({
            "devices": [
                {
                    "id": "phone-1",
                    "name": "Ada's iPhone",
                    "token_hash": "00".repeat(32),
                    "created_unix": now.saturating_sub(86_400),
                    "last_seen_unix": now.saturating_sub(240)
                },
                {
                    "id": "tablet-1",
                    "name": "Desk iPad",
                    "token_hash": "00".repeat(32),
                    "created_unix": now.saturating_sub(3 * 86_400),
                    "last_seen_unix": now.saturating_sub(7_200)
                }
            ]
        });
        let _ = fs::create_dir_all(&self.host.data_dir);
        let _ = fs::write(
            self.host.data_dir.join("companion.json"),
            serde_json::to_string_pretty(&devices).unwrap_or_default(),
        );
        self.mobile_refresh_devices();
        self.open_inbox();
    }

    /// An empty chat in a folder that is not a project: the landing replaces the chat intro.
    pub(super) fn scene_home_landing(&mut self) {
        self.new_session();
    }

    /// Artifacts from edit tool events with a workspace file preview.
    pub(crate) fn scene_artifacts(&mut self) {
        use crate::model::{Msg, Session, ToolNote};
        let root = self.scene_fixture_dir("lumen-scene-artifacts");
        let files: [(&str, &str); 3] = [
            (
                "src/pipeline.rs",
                "pub fn run(input: &str) -> usize {\n    input.lines().filter(|line| !line.trim().is_empty()).count()\n}\n",
            ),
            (
                "docs/notes.md",
                "# Pipeline notes\n\n- Input is split per line.\n- Empty lines are skipped.\n",
            ),
            (
                "README.md",
                "# Atlas\n\nPipeline utilities for the workspace.\n",
            ),
        ];
        for (relative, body) in files {
            let path = root.join(relative);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&path, body);
        }
        let workspace = root.display().to_string();
        let mut sessions = Vec::new();
        let rows = [
            (
                "s1",
                "Stream reconnect fix",
                "write_file src/pipeline.rs (142 bytes)",
                "replace_in_file docs/notes.md",
            ),
            (
                "s2",
                "Release checklist",
                "write_file README.md (48 bytes)",
                "write_file docs/notes.md (76 bytes)",
            ),
        ];
        for (index, (id, title, first, second)) in rows.into_iter().enumerate() {
            let mut msg = Msg::assistant("Edited the workspace files.");
            msg.tools.push(ToolNote {
                id: String::new(),
                parent: String::new(),
                name: "write_file".to_owned(),
                detail: first.to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            msg.tools.push(ToolNote {
                id: String::new(),
                parent: String::new(),
                name: if second.starts_with("replace_in_file") {
                    "replace_in_file".to_owned()
                } else {
                    "write_file".to_owned()
                },
                detail: second.to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            let mut read = Msg::assistant("Read the file first.");
            read.tools.push(ToolNote {
                id: String::new(),
                parent: String::new(),
                name: "read_file".to_owned(),
                detail: "read_file src/pipeline.rs".to_owned(),
                status: "done".to_owned(),
                result: String::new(),
            });
            sessions.push(Session {
                extra: Default::default(),
                id: id.to_owned(),
                parent_id: None,
                title: title.to_owned(),
                badge: if index == 0 {
                    "A".to_owned()
                } else {
                    "B".to_owned()
                },
                badge_color: index as u8,
                messages: vec![Msg::user("Update the pipeline files."), read, msg],
                updated: 1_797_680_049 - index as u64 * 3_600,
                unread: false,
            });
        }
        self.chats.sessions = sessions;
        self.chats.active = 0;
        self.chats.reset_serial();
        let entries: Vec<crate::stats::UsageEntry> = ["s1", "s2"]
            .iter()
            .enumerate()
            .map(|(index, id)| crate::stats::UsageEntry {
                ts: 1_797_680_049 - index as u64 * 3_600,
                session_id: (*id).to_owned(),
                workspace: workspace.clone(),
                provider: "opengateway".to_owned(),
                model: "deepseek/deepseek-v4.1-flash-eco".to_owned(),
                input_tokens: 12_000,
                output_tokens: 2_000,
                cached_tokens: 3_000,
                cost_usd: 0.031,
            })
            .collect();
        let mut text = String::new();
        for entry in &entries {
            if let Ok(line) = serde_json::to_string(entry) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        let _ =
            lumen_core::fsutil::write_private(&crate::stats::usage_path(&self.host.data_dir), text);
        self.pages.stats.entries = entries;
        self.pages.stats.loaded = true;
        self.ws.cwd = root;
        self.artifacts_refresh();
        self.route_to_page(crate::PageKind::Artifacts);
        self.artifacts_select(0);
    }
}
