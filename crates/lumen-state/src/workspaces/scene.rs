//! Deterministic scenes of the workspace features for the headless renderer
//! (`lumen --scene workspaces`, `new-workspace`, `cleanup`, `quick-commands`, `ports`, ...).

use lumen_input::KeyInput;
use lumen_workspace::worktree_scan::Blame;

use crate::State;

impl State {
    /// Scenes never scan: what they show is seeded, so a snapshot is the same on every machine.
    fn isolate_nav_for_scene(&mut self) {
        self.nav.live = false;
        self.nav.list.abandon_scan();
        self.nav.ports.abandon_scan();
    }

    /// The sidebar with a populated workspace list (and the subagents of the agents scene).
    pub(crate) fn scene_workspaces(&mut self) {
        self.isolate_nav_for_scene();
        self.scene_multi_agent();
        self.seed_scene_list();
    }

    pub(crate) fn scene_new_workspace(&mut self) {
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
            KeyInput::Text("main".to_owned()),
            KeyInput::Tab,
            KeyInput::Text("Fix the redirect after sign in".to_owned()),
        ] {
            self.handle_key(key);
        }
    }

    pub(crate) fn scene_cleanup(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_cleanup();
        self.handle_key(KeyInput::Text("a".to_owned()));
    }

    pub(crate) fn scene_cleanup_confirm(&mut self) {
        self.scene_cleanup();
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

    /// The status bar with blame, ports and usage; the ports panel open over it.
    pub(crate) fn scene_ports(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        let cwd = self.cwd.clone();
        let atlas = std::path::PathBuf::from("/work/atlas");
        self.seed_ports(vec![
            (3000, 48211, "node", cwd.as_path()),
            (5173, 48307, "vite", cwd.as_path()),
            (8080, 51022, "java", atlas.as_path()),
        ]);
        self.seed_blame(Blame {
            author: "Ada Lovelace".to_owned(),
            time: lumen_core::timeutil::now_secs().saturating_sub(3 * 86_400),
            summary: "Keep the sidebar width across restarts".to_owned(),
            commit: "a1b2c3d".to_owned(),
        });
        self.toggle_ports_panel();
    }

    /// The status bar alone (blame, ports and usage chips), no overlay.
    pub(crate) fn scene_status_segments(&mut self) {
        self.scene_ports();
        self.close_nav_overlay();
    }

    /// The workspace board with seeded workspaces, a PR badge and a prompt typed.
    pub(crate) fn scene_workspace_board(&mut self) {
        self.isolate_nav_for_scene();
        self.seed_scene_list();
        self.open_board();
        self.board_move(1);
        self.board_focus_rows(false);
        self.nav
            .board
            .prompt
            .set_text("Review the login redirect change");
        self.nav.board.prompt.move_doc_end(false);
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

    /// The blame chip's commit opened in the viewer (`git show` output, seeded for capture).
    pub(crate) fn scene_blame_commit(&mut self) {
        self.scene_status_segments();
        let commit = "a1b2c3d4e5f6 · Keep the sidebar width across restarts\n\
Author: Ada Lovelace <ada@example.test>\n\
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

    /// A primary tab being dragged over another primary tab (reorder drop preview).
    pub(crate) fn scene_tab_drag(&mut self) {
        self.new_session();
        self.new_session();
        let ids: Vec<String> = self.sessions.iter().take(3).map(|s| s.id.clone()).collect();
        if ids.len() < 3 {
            return;
        }
        self.handle_pointer_down(520.0, 10.0, Some(format!("tab.session.{}", ids[2])));
        self.handle_pointer_move(380.0, 10.0);
        self.set_hover(Some(format!("tab.session.{}", ids[0])));
    }
}
