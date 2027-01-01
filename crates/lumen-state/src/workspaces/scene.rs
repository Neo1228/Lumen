//! Deterministic scenes of the workspace features for the headless renderer
//! (`lumen --scene workspaces`, `new-workspace`, `cleanup`, `quick-commands`, `ports`, ...).

use std::path::PathBuf;

use lumen_input::KeyInput;
use lumen_workspace::worktree_scan::{Blame, Evidence, WorktreeEntry};

use super::CreateField;
use super::list::{AgentMark, AgentMarkState, ScanItem, ScanRepo};
use crate::State;

/// 2026-12-20 15:42 UTC: the fixed "now" of the workspace and status-bar scenes.
const SCENE_NOW: u64 = 1_797_781_320;

impl State {
    /// `LUMEN_SCENE_LANG=ko` / `LUMEN_SCENE_THEME=light` pick the language and theme for captures.
    fn scene_theme_lang(&mut self) {
        if lumen_common::proc::login_env::var("LUMEN_SCENE_LANG").unwrap_or_default() == "ko" {
            self.set_language(crate::Lang::Ko);
        }
        if lumen_common::proc::login_env::var("LUMEN_SCENE_THEME").unwrap_or_default() == "light" {
            self.set_theme(false);
        }
    }

    /// Cut a scene off from the machine it renders on: no toolchain probes, no workspace or
    /// port scans and no host name read, so every machine draws the same frame.
    pub fn begin_scene(&mut self) {
        self.host.scene_snap_scrolls = true;
        self.host.scene_fixed = true;
        self.models.provider = crate::connections::FIXTURE_PROVIDER.into();
        self.models.model = crate::connections::FIXTURE_MODEL.into();
        self.isolate_nav_for_scene();
        self.seed_scene_host();
        self.pin_sandbox_for_scene();
        self.leave_launch_folder();
    }

    /// An empty folder of this window's own for a scene's files, so a scene never reads the
    /// working directory, the home folder or another process's leftovers.
    pub(crate) fn scene_fixture_dir(&self, name: &str) -> PathBuf {
        let root = self.host.data_dir.join(name);
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    /// Scenes never scan: what they show is seeded, so a snapshot is the same on every machine.
    fn isolate_nav_for_scene(&mut self) {
        self.ws.nav.live = false;
        self.ws.nav.list.abandon_scan();
        self.ws.nav.ports.abandon_scan();
    }

    /// One project with two worktrees, for the sidebar bots scene.
    pub(crate) fn seed_scene_project(&mut self) {
        let now = lumen_core::timeutil::now_secs();
        let root = PathBuf::from("/work/acme-web");
        let items = [("checkout-flow-v2", 30), ("eu-promo-vat", 240)]
            .into_iter()
            .map(|(name, age)| ScanItem {
                entry: WorktreeEntry {
                    path: root.join(name),
                    branch: Some(name.to_owned()),
                    ..WorktreeEntry::default()
                },
                evidence: Evidence {
                    last_commit: Some(now - age),
                    ..Evidence::default()
                },
            })
            .collect();
        for (name, state) in [
            ("checkout-flow-v2", AgentMarkState::Working),
            ("eu-promo-vat", AgentMarkState::Done),
        ] {
            let mark = |glyph: &str| AgentMark {
                glyph: glyph.to_owned(),
                state,
                count: 1,
            };
            self.ws.nav.list.scene_marks.insert(
                root.join(name).to_string_lossy().into_owned(),
                vec![mark("openai"), mark("anthropic")],
            );
        }
        self.ws.cwd = root.join("eu-promo-vat");
        self.ws.nav.list.repos = vec![ScanRepo {
            root,
            base: "main".to_owned(),
            hidden: Vec::new(),
            git: true,
            extras: Default::default(),
            items,
        }];
    }

    /// The sidebar with a populated workspace list (and the subagents of the agents scene).
    pub(crate) fn scene_workspaces(&mut self) {
        self.isolate_nav_for_scene();
        self.scene_multi_agent();
        self.seed_scene_list();
        self.seed_workspace_need_you();
    }

    /// Add a running subagent waiting for approval in the docs workspace, so the "Needs you"
    /// pill and attention dot are drawn in the workspaces scene.
    fn seed_workspace_need_you(&mut self) {
        let Some(path) = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.name.contains("docs-pass"))
            .map(|row| PathBuf::from(row.path))
        else {
            return;
        };
        let id = self
            .fleet
            .agents
            .iter()
            .map(|run| run.id)
            .max()
            .unwrap_or(0)
            + 1;
        self.fleet.agents.push(crate::agents::AgentRun {
            id,
            role: crate::agents::AgentRole::Scout,
            title: "Approve the docs update".into(),
            prompt: "Update the install docs".into(),
            status: crate::agents::RunState::Running,
            detail: "Waiting for approval".into(),
            output: String::new(),
            tokens: 0,
            cost_usd: 0.0,
            elapsed_secs: 2,
            rx: None,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            started: std::time::Instant::now(),
            // Pinned: a live run counts seconds from `started`, which would drift between renders.
            finished_secs: Some(2),
            writes_in: None,
        });
        self.fleet.bind_folder(id, path);
        self.ws.nav.list.scene_waiting.insert(id);
    }

    /// The creation dialog with two other projects chosen for one task.
    pub(crate) fn scene_new_task(&mut self) {
        self.scene_new_workspace();
        self.seed_scene_task_choices();
        self.handle_key(KeyInput::Text("login-redirect".to_owned()));
    }

    /// The grouped view of a task over three repositories, one of which failed.
    pub(crate) fn scene_task_group(&mut self) {
        // The composer behind the dialog names the model of the other documentation shots; a
        // script cannot reach its picker through the dialog.
        self.models.provider = "claude-cli".into();
        self.models.model = "sonnet".into();
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.seed_scene_task();
    }

    /// The dialog as it opens: a blank terminal, an empty field and `Advanced` folded.
    pub(crate) fn scene_new_workspace(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_new_workspace();
        self.freeze_new_workspace_for_scene(
            &["main", "develop", "wt/feature-login", "origin/main"],
            1,
        );
    }

    /// The dialog filled in: a name, an agent prompt and `Advanced` open on the base branch.
    pub(crate) fn scene_new_workspace_filled(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_new_workspace();
        self.freeze_new_workspace_for_scene(
            &["main", "develop", "wt/feature-login", "origin/main"],
            1,
        );
        for key in [
            KeyInput::Text("login-redirect".to_owned()),
            KeyInput::Tab,
            KeyInput::Text("Fix the redirect after sign in".to_owned()),
        ] {
            self.handle_key(key);
        }
        // `Advanced` open with the base branch typed; the caret returns to the prompt.
        self.new_workspace_focus(CreateField::Base);
        self.handle_key(KeyInput::Text("main".to_owned()));
        self.new_workspace_focus(CreateField::Prompt);
    }

    pub(crate) fn scene_add_repo(&mut self) {
        self.isolate_nav_for_scene();
        self.open_add_repo();
    }

    /// The clone page with a URL typed and a clone running (progress frozen at 62%).
    pub(crate) fn scene_add_repo_clone(&mut self) {
        self.isolate_nav_for_scene();
        self.open_add_repo();
        self.add_repo_go(super::AddRepoStep::Clone);
        for key in [
            KeyInput::Text("https://github.com/acme/widgets.git".to_owned()),
            KeyInput::Tab,
        ] {
            self.handle_key(key);
        }
        self.ws.nav.add_repo.set_scene_parent("/Users/ada/projects");
    }

    /// The clone page submitted with no URL, so the form shows its error banner.
    pub(crate) fn scene_add_repo_error(&mut self) {
        self.isolate_nav_for_scene();
        self.open_add_repo();
        self.add_repo_go(super::AddRepoStep::Clone);
        self.ws.nav.add_repo.set_scene_parent("/Users/ada/projects");
        self.add_repo_submit();
    }

    pub(crate) fn scene_setup_guide(&mut self) {
        self.isolate_nav_for_scene();
        self.open_setup_guide();
    }

    pub(crate) fn scene_cleanup(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_cleanup();
        self.handle_key(KeyInput::Text("a".to_owned()));
    }

    pub(crate) fn scene_cleanup_confirm(&mut self) {
        self.scene_cleanup();
        // One selected worktree holds files git ignores, so the confirmation lists them.
        if let Some(item) = self
            .ws
            .nav
            .list
            .repos
            .iter_mut()
            .flat_map(|repo| repo.items.iter_mut().skip(1))
            .find(|item| item.evidence.merged && item.evidence.dirty == 0)
        {
            item.evidence.ignored = vec![".env".to_owned(), "data/dev.db".to_owned()];
        }
        self.cleanup_refresh_candidates();
        self.handle_key(KeyInput::Down);
        self.handle_key(KeyInput::Down);
        self.handle_key(KeyInput::Text(" ".to_owned()));
        self.handle_key(KeyInput::Enter);
    }

    fn scene_quick_commands(&mut self) {
        self.isolate_nav_for_scene();
        self.open_quick_manage();
        for (label, command) in [
            ("Run tests", "cargo nextest run"),
            ("Dev server", "npm run dev"),
            ("Git status", "git status -sb"),
        ] {
            self.handle_key(KeyInput::Text(label.to_owned()));
            self.handle_key(KeyInput::Tab);
            self.handle_key(KeyInput::Text(command.to_owned()));
            self.handle_key(KeyInput::Enter);
        }
    }

    pub(crate) fn scene_quick_manage(&mut self) {
        self.scene_quick_commands();
        self.handle_key(KeyInput::Text("Format".to_owned()));
        self.handle_key(KeyInput::Tab);
        self.handle_key(KeyInput::Text("cargo fmt".to_owned()));
    }

    pub(crate) fn scene_quick_menu(&mut self) {
        self.scene_quick_commands();
        self.close_nav_overlay();
        self.open_quick_menu();
        self.handle_key(KeyInput::Down);
    }

    /// The quick-commands menu with a workspace-scoped agent prompt beside global commands.
    pub(crate) fn scene_terminal_quick_menu(&mut self) {
        self.scene_quick_commands();
        let workspace = self.floating_workspace_key();
        self.ws.nav.quick.commands.push(crate::QuickCommand {
            label: "Review changes".to_owned(),
            command: "Review the current diff and list risks.".to_owned(),
            enter: true,
            scope: crate::QuickScope::Workspace,
            action: crate::QuickAction::AgentPrompt,
            agent: "claude".to_owned(),
            model: "sonnet".to_owned(),
            permission: Some(crate::AgentPermission::Auto),
            new_tab: true,
            workspace,
        });
        self.close_nav_overlay();
        self.open_quick_menu();
        self.handle_key(KeyInput::Down);
    }

    /// The add form filled in as an agent preset.
    pub(crate) fn scene_agent_preset_editor(&mut self) {
        self.scene_terminal_quick_menu();
        let last = self.quick_commands().len().saturating_sub(1);
        self.quick_editor_edit(last);
    }

    /// The status bar with blame, ports and usage; the ports panel open over it.
    pub(crate) fn scene_ports(&mut self) {
        self.isolate_nav_for_scene();
        self.pin_scene_clock(SCENE_NOW);
        self.seed_scene_list();
        let cwd = self.ws.cwd.clone();
        let atlas = PathBuf::from("/work/atlas");
        self.seed_ports(vec![
            (3000, 48211, "node", cwd.as_path()),
            (5173, 48307, "vite", cwd.as_path()),
            (8080, 51022, "java", atlas.as_path()),
        ]);
        self.seed_blame(Blame {
            author: "Ada Lovelace".to_owned(),
            time: SCENE_NOW.saturating_sub(3 * 86_400),
            summary: "Keep the sidebar width across restarts".to_owned(),
            commit: "a1b2c3d".to_owned(),
        });
        self.toggle_ports_panel();
    }

    /// The status bar alone (blame, ports, usage, keep-awake, resources, SSH, accounts and the
    /// attention pill), no overlay.
    pub(crate) fn scene_status_segments(&mut self) {
        self.scene_theme_lang();
        self.pin_scene_clock(SCENE_NOW);
        self.scene_ports();
        self.close_nav_overlay();
        self.seed_workspace_need_you();
        let now = SCENE_NOW;
        self.record_provider_headers(lumen_provider::ResponseHeaders {
            rate_limit_remaining: Some(42),
            rate_limit_limit: Some(60),
            rate_limit_reset: Some(now + 3_600),
            retry_after_secs: None,
            request_id: Some("req-status".to_owned()),
        });
        self.set_keepawake_mode(lumen_integrations::keepawake::KeepAwakeMode::Busy);
        self.seed_resources(crate::status_bar::ResourceSnapshot {
            rss_kib: 184_320,
            sessions: self.chats.sessions.len(),
            agents: self.fleet.agents.len(),
            terminals: 1,
            tokens: self.chats.total_tokens.max(64_600),
            captured: Some(now),
        });
        self.app.settings_ui.workflow.remote_hosts = vec![crate::RemoteHost {
            label: "Build machine".to_owned(),
            host: "build.internal".to_owned(),
            port: Some(2222),
            ..crate::RemoteHost::default()
        }];
        let _ = self.accounts_save_profile(
            None,
            "Work gateway",
            "https://apis.opengateway.ai/v1",
            "sk-work-0001",
            "deepseek/deepseek-v4.1-flash-eco",
            "",
        );
        let _ = self.accounts_save_profile(
            None,
            "Fast lane",
            "https://fast.opengateway.ai/v1",
            "sk-fast-0001",
            "amazon/ergo-1.0-ultrafast",
            "",
        );
        self.accounts_select("work-gateway");
    }

    /// The workspace board with seeded workspaces, a PR badge and a prompt typed.
    pub(crate) fn scene_workspace_board(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_board();
        self.board_move(1);
        self.board_focus_rows(false);
        self.ws
            .nav
            .board
            .prompt
            .set_text("Review the login redirect change");
        self.ws.nav.board.prompt.move_doc_end(false);
    }

    /// The workspace card context menu open on a non-main worktree.
    pub(crate) fn scene_ws_menu(&mut self) {
        self.scene_workspaces();
        let row = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .enumerate()
            .find(|(_, row)| !row.main && !row.active)
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.handle_context(196.0, 216.0, Some(format!("ws.open.{row}")));
    }

    /// The card menu with two bots, the pointer on "Hand to bot…" and its submenu open.
    pub(crate) fn scene_ws_menu_hand_to_bot(&mut self) {
        self.scene_bots_seed();
        self.scene_ws_menu();
        let key = self
            .frame
            .context_menu
            .as_ref()
            .and_then(|menu| menu.key.clone())
            .unwrap_or_default();
        let row = self
            .context_menu_entries(&key)
            .iter()
            .position(|row| matches!(row.action, crate::menus::MenuAction::HandToBot { .. }));
        if let Some(row) = row {
            self.menu_pointer_over(Some(&format!("context.item.{row}")));
        }
    }

    /// The blame chip's commit opened in the viewer (`git show` output, seeded for capture).
    pub(crate) fn scene_blame_commit(&mut self) {
        self.scene_status_segments();
        let commit = "a1b2c3d4e5f6 · Keep the sidebar width across restarts\n\
Author: Ada Lovelace <ada@host.invalid>\n\
Date:   Mon Dec 15 10:42:18 2025 +0000\n\
\n\
    Keep the sidebar width across restarts\n\
\n\
diff --git a/apps/lumen/src/view/shell/sidebar.rs b/apps/lumen/src/view/shell/sidebar.rs\n\
index 2f1c9a0..b7e4d21 100644\n\
--- a/apps/lumen/src/view/shell/sidebar.rs\n\
+++ b/apps/lumen/src/view/shell/sidebar.rs\n\
@@ -120,7 +120,7 @@ pub(in crate::view) fn sidebar(\n\
     let widths = state.layout_widths();\n\
-    let width = widths.sidebar.max(240.0);\n\
+    let width = widths.sidebar.clamp(240.0, 480.0);\n\
     col()\n\
         .size(Size::Fixed(width), Size::Fixed(height))\n";
        self.show_commit_viewer("a1b2c3d4e5f6", commit);
    }

    /// The new-tab popover open under the plus button: two detected agents and recent items.
    pub(crate) fn scene_new_tab_menu(&mut self) {
        self.seed_agent_cli("claude", "2.1.0");
        self.seed_agent_cli("codex", "0.42.0");
        self.scene_theme_lang();
        self.scene_workspaces();
        self.new_session();
        self.open_new_tab_menu(696.0, 66.0);
        if lumen_common::proc::login_env::var("LUMEN_SCENE_NEWTAB_SUBMENU").unwrap_or_default()
            == "1"
        {
            self.handle_key(KeyInput::Right);
        }
    }

    /// The sidebar with Agents, Activity and Sessions folded; their headers stay with chevrons.
    pub(crate) fn scene_sidebar_collapsed(&mut self) {
        self.scene_workspaces();
        self.toggle_sidebar_section(crate::SidebarSection::Agents);
        self.toggle_sidebar_section(crate::SidebarSection::Activity);
        self.toggle_sidebar_section(crate::SidebarSection::Sessions);
    }

    /// The usage popover open over seeded session and app totals.
    pub(crate) fn scene_usage_popover(&mut self) {
        self.scene_theme_lang();
        self.isolate_nav_for_scene();
        self.pin_scene_clock(SCENE_NOW);
        self.seed_scene_list();
        let now = SCENE_NOW;
        self.record_provider_headers(lumen_provider::ResponseHeaders {
            rate_limit_remaining: Some(18),
            rate_limit_limit: Some(60),
            rate_limit_reset: Some(now + 5_400),
            retry_after_secs: None,
            request_id: Some("req-usage".to_owned()),
        });
        if let Some(session) = self.active_session_mut() {
            let mut msg = lumen_core::session::Msg::assistant(
                "The reconnect loop now waits for silence before retrying.",
            );
            msg.tokens = 12_400;
            msg.cached_tokens = 3_200;
            msg.cost_usd = 0.42;
            msg.cache_write_tokens = 2_000;
            crate::cost::add_detail(&mut msg, 1_100, Some(lumen_provider::Purpose::Compaction));
            msg.usage_detail.get_or_insert_default().cache_breaks.push(
                lumen_core::session::CacheBreakNote {
                    cause: "model".to_owned(),
                    write_tokens: 2_000,
                    extra_usd: 0.031,
                },
            );
            // `updated` keeps the wall clock the sidebar ages it against: a fixed date
            // would read one day older every day.
            session.messages.push(msg);
        }
        self.chats.total_tokens = 64_600;
        self.chats.total_cost = 1.84;
        self.toggle_usage_panel();
    }

    /// A primary tab being dragged over another primary tab (reorder drop preview).
    pub(crate) fn scene_tab_drag(&mut self) {
        self.new_session();
        self.new_session();
        let ids: Vec<String> = self
            .chats
            .sessions
            .iter()
            .take(3)
            .map(|s| s.id.clone())
            .collect();
        if ids.len() < 3 {
            return;
        }
        self.handle_pointer_down(520.0, 10.0, Some(format!("tab.session.{}", ids[2])));
        self.handle_pointer_move(380.0, 10.0);
        self.set_hover(Some(format!("tab.session.{}", ids[0])));
    }
}
