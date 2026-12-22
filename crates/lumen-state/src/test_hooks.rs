//! Hooks other crates' tests need to drive `State` deterministically.
//! Compiled only for this crate's tests and under the `test-support` feature.
//!
//! Every hook reaches its state through the code paths the app uses (real plugin discovery,
//! the automation/project stores, the pointer handlers, a real PTY) so a view golden recorded
//! through a hook keeps meaning something after `State` internals move.

use std::time::{Duration, Instant};

use lumen_core::dock::SplitDock;
use lumen_core::tabs::{TabKind, TabModel};
use lumen_core::timeutil::now_secs;
use lumen_core::workbench::Workbench;

use crate::State;
use crate::model::{Msg, Session};
use crate::status::StatusMessage;
use crate::types::{PickerKind, WorkspaceMeta};

/// Direct access to presentation fields the app only changes through input handlers. View tests
/// set a precise state with it; it exists only with the `test-support` feature.
#[derive(Debug)]
pub struct RawFields<'a> {
    pub sessions: &'a mut Vec<Session>,
    pub cwd: &'a mut std::path::PathBuf,
    pub theme_dark: &'a mut bool,
    pub scroll_up: &'a mut f32,
    pub picker: &'a mut PickerKind,
    pub picker_query: &'a mut String,
    pub picker_index: &'a mut usize,
    pub settings_scroll: &'a mut f32,
    pub sidebar_open: &'a mut bool,
    pub inspector_open: &'a mut bool,
    pub sidebar_scroll: &'a mut usize,
    pub viewer_scroll: &'a mut f32,
    pub viewer_preview: &'a mut bool,
    pub hovered: &'a mut Option<String>,
    pub sample_data: &'a mut bool,
    pub pointer: &'a mut (f32, f32),
    pub viewer: &'a mut Option<crate::types::ViewerState>,
    pub expanded_details: &'a mut std::collections::HashSet<String>,
}

impl State {
    /// Mutable access to presentation fields (see [`RawFields`]).
    pub fn raw(&mut self) -> RawFields<'_> {
        RawFields {
            sessions: &mut self.sessions,
            cwd: &mut self.cwd,
            theme_dark: &mut self.theme_dark,
            scroll_up: &mut self.scroll_up,
            picker: &mut self.picker,
            picker_query: &mut self.picker_query,
            picker_index: &mut self.picker_index,
            settings_scroll: &mut self.settings_scroll,
            sidebar_open: &mut self.sidebar_open,
            inspector_open: &mut self.inspector_open,
            sidebar_scroll: &mut self.sidebar_scroll,
            viewer_scroll: &mut self.viewer_scroll,
            viewer_preview: &mut self.viewer_preview,
            hovered: &mut self.hovered,
            sample_data: &mut self.sample_data,
            pointer: &mut self.pointer,
            viewer: &mut self.viewer,
            expanded_details: &mut self.expanded_details,
        }
    }

    /// Replace the primary strip with `tabs`, `active` showing (view tests that need a specific
    /// strip). The workbench repairs what cannot be: duplicates, a missing active tab.
    /// Let every background job (plugin discovery and writes, file ops, tasks) land, up to ten
    /// seconds, so a test can read the result of an action that finishes on a worker.
    pub fn settle_jobs(&mut self) {
        self.settle_background_jobs(Duration::from_secs(10));
    }

    pub fn seed_tabs(&mut self, tabs: Vec<TabKind>, active: TabKind) {
        let mut primary = TabModel::default();
        for tab in tabs {
            match &tab {
                TabKind::Session(id) => primary.ensure_session(id),
                other => primary.open_special(other.clone()),
            }
        }
        primary.set_active(active);
        let ids: Vec<String> = self.sessions.iter().map(|s| s.id.clone()).collect();
        self.bench = Workbench::restore(primary, SplitDock::default(), self.bench.area(), &ids);
    }

    /// Run the named `lumen --scene` builder (`"approval"`, `"worker"`, `"jump"`, ...).
    /// Returns false for an unknown name.
    pub fn apply_scene(&mut self, name: &str) -> bool {
        match crate::scenes().iter().find(|(scene, _)| *scene == name) {
            Some((_, build)) => {
                self.begin_scene();
                build(self);
                true
            }
            None => false,
        }
    }

    /// Open `tab` in a new split along `axis` (dock tests).
    pub fn split_tab(&mut self, tab: TabKind, axis: lumen_core::dock::SplitAxis) {
        self.open_tab_in_split(tab, axis);
    }

    /// Open `tab` docked to `edge` of `target_group` (dock tests).
    pub fn split_tab_at(
        &mut self,
        tab: TabKind,
        target_group: u32,
        edge: lumen_core::dock::DockEdge,
    ) {
        self.open_tab_in_split_at(tab, target_group, edge);
    }

    /// Make the hover tooltip appear on the next frame without waiting for the real delay.
    pub fn prime_tooltip(&mut self) {
        self.tooltip_shown = true;
        self.tooltip_pinned = true;
        self.hover_since =
            Some(Instant::now() - crate::layout::TOOLTIP_DELAY - Duration::from_millis(50));
    }

    /// Settings rows for plugins (one untrusted, one trusted and enabled), automations (one
    /// enabled) and projects (one active), with fixed ids. Writes plugin manifests and trust
    /// into the data dir.
    pub fn seed_extension_rows(&mut self) {
        for (id, version) in [("alpha-tools", "0.3.1"), ("bravo-review", "1.0.0")] {
            let dir = self.data_dir.join("plugins").join(id);
            let _ = std::fs::create_dir_all(&dir);
            let manifest = format!(r#"{{"name":"{id}","version":"{version}","permissions":[]}}"#);
            let _ = std::fs::write(dir.join("lumen-plugin.json"), manifest);
        }
        self.refresh_plugins();
        self.toggle_plugin_trusted("bravo-review");
        self.toggle_plugin_enabled("bravo-review");
        // The toggles write on a worker: land them before the rows are read.
        self.settle_background_jobs(Duration::from_secs(10));
        let workspace = self.cwd.to_string_lossy().into_owned();
        for (name, schedule, prompt) in [
            ("nightly-audit", "every 1h", "Audit the workspace"),
            ("weekly-digest", "every 24h", "Summarise the week"),
        ] {
            let _ = lumen_workspace::automations::add(
                &mut self.automations,
                name,
                schedule,
                &workspace,
                prompt,
                "",
            );
        }
        let _ =
            lumen_workspace::automations::set_enabled(&mut self.automations, "nightly-audit", true);
        let root = self.data_dir.to_string_lossy().into_owned();
        for name in ["platform", "mobile-app"] {
            let _ = lumen_workspace::projects::create(&mut self.projects, name, &root);
        }
        let _ =
            lumen_workspace::projects::add_member(&mut self.projects, "platform", "api", &root, "");
        let _ = lumen_workspace::projects::set_active(&mut self.projects, Some("platform"));
        self.status = StatusMessage::ready();
    }

    /// Host accessibility flags for robustness sweeps (reduced motion and high contrast).
    pub fn set_os_accessibility(&mut self, reduce_motion: bool, high_contrast: bool) {
        self.set_os_reduce_motion(reduce_motion);
        self.set_os_high_contrast(high_contrast);
    }

    /// A pinned Source Control snapshot with `count` entries (staged, changes and untracked).
    /// Paths get long, unicode-heavy names when `unicode` is set.
    pub fn seed_scm_stress(&mut self, count: usize, unicode: bool) {
        use crate::{ScmArea, ScmEntry, ScmKind, ScmLoad, ScmSnapshot};
        let areas = [ScmArea::Staged, ScmArea::Changes, ScmArea::Untracked];
        let kinds = [ScmKind::Modified, ScmKind::Added, ScmKind::Untracked];
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let area = areas[index % areas.len()];
            let kind = kinds[index % kinds.len()];
            let path = if unicode {
                format!(
                    "crates/模块-{index}/ファイル-{index}/very_long_directory_name_that_keeps_going_{index}/مجلد_{index}/source_{index}.rs"
                )
            } else if index % 7 == 0 {
                format!(
                    "crates/very-long-directory-name-{index}/another-long-segment-{index}/file-with-a-very-long-name-{index}.rs"
                )
            } else {
                format!("src/module_{}/file_{index}.rs", index % 40)
            };
            entries.push(ScmEntry {
                path,
                old_path: None,
                area,
                kind,
                counts: (kind != ScmKind::Untracked)
                    .then_some((index as u32 % 200, index as u32 % 50)),
                conflict: None,
            });
        }
        self.scm.pinned = true;
        self.scm.cwd = self.cwd.clone();
        self.scm.load = ScmLoad::Ready;
        self.scm.snapshot = Some(ScmSnapshot {
            root: self.cwd.clone(),
            branch: Some("feature/a-very-long-branch-name-that-must-fit-the-footer".to_owned()),
            head: "9b7d0e2".to_owned(),
            detached: false,
            upstream: Some(
                "origin/feature/a-very-long-branch-name-that-must-fit-the-footer".to_owned(),
            ),
            ahead: 2,
            behind: 1,
            has_commits: true,
            remote: Some("origin".to_owned()),
            operation: None,
            entries,
            truncated: false,
        });
        self.scm.compare = Some(crate::BranchCompare {
            base: "origin/main".to_owned(),
            ahead: 0,
            behind: 0,
            entries: Vec::new(),
            error: None,
        });
        self.scm.base_default = Some("origin/main".to_owned());
        self.inspector_open = true;
        self.scm.tab = crate::InspectorTab::SourceControl;
    }

    /// An empty Source Control snapshot (ready, no changes) or a failed read.
    pub fn seed_scm_state(&mut self, failure: Option<&str>) {
        use crate::{ScmLoad, ScmSnapshot};
        self.scm.pinned = true;
        self.scm.cwd = self.cwd.clone();
        self.scm.snapshot = None;
        self.scm.load = match failure {
            Some(message) => ScmLoad::Failed(message.to_owned()),
            None => ScmLoad::Ready,
        };
        self.scm.tab = crate::InspectorTab::SourceControl;
        self.inspector_open = true;
        if failure.is_none() {
            self.scm.load = ScmLoad::Ready;
            self.scm.snapshot = Some(ScmSnapshot {
                root: self.cwd.clone(),
                branch: Some("main".to_owned()),
                head: "0000000".to_owned(),
                has_commits: true,
                ..ScmSnapshot::default()
            });
        }
    }

    /// A checkpoint note and status on the current workspace (sidebar and settings rows).
    pub fn seed_checkpoint(&mut self, comment: &str, status: &str) {
        let key = self.cwd.to_string_lossy().into_owned();
        self.workspace_meta.insert(
            key,
            WorkspaceMeta {
                comment: comment.into(),
                status: status.into(),
            },
        );
    }

    /// `count` titled sessions (ids `s<N>-1`, the first `unread`) so the sidebar overflows, with
    /// the session list scrolled `scroll` rows down.
    pub fn seed_session_list(&mut self, count: usize, scroll: usize) {
        for index in 0..count {
            let mut session = Session {
                id: format!("s{}-1", 900 + index),
                parent_id: None,
                title: format!("Overflow session {index} with a fairly long title to clip"),
                badge: ((b'A' + (index % 26) as u8) as char).to_string(),
                badge_color: (index % 5) as u8,
                messages: Vec::new(),
                updated: now_secs(),
                unread: index == 0,
            };
            session
                .messages
                .push(Msg::user(format!("question {index}")));
            self.sessions.push(session);
        }
        self.sidebar_scroll = scroll;
        self.sync_open_tabs();
    }

    /// Mid-drag state through the real pointer handlers: a session tab is held; `to_edge`
    /// carries it over the right edge of the main pane (a split preview), otherwise over the
    /// first tab (a reorder preview).
    pub fn seed_tab_drag(&mut self, to_edge: bool) {
        while self.sessions.len() < 3 {
            let index = self.sessions.len();
            self.sessions.push(Session {
                id: format!("s{}-1", 800 + index),
                parent_id: None,
                title: format!("Dragged session {index}"),
                badge: ((b'A' + (index % 26) as u8) as char).to_string(),
                badge_color: (index % 5) as u8,
                messages: Vec::new(),
                updated: now_secs(),
                unread: false,
            });
        }
        let ids: Vec<String> = self.sessions.iter().take(3).map(|s| s.id.clone()).collect();
        self.seed_tabs(
            ids.iter().cloned().map(TabKind::Session).collect(),
            TabKind::Session(ids[2].clone()),
        );
        self.handle_pointer_down(520.0, 10.0, Some(format!("tab.session.{}", ids[2])));
        if to_edge {
            let widths = self.layout_widths();
            let card_x = widths.rail + widths.sidebar;
            let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
            let drop_x = card_x + card_w - 8.0;
            let drop_y = lumen_core::layout::APP_HEADER_H + 120.0;
            self.handle_pointer_move(drop_x, drop_y);
        } else {
            self.handle_pointer_move(380.0, 10.0);
            self.set_hover(Some(format!("tab.session.{}", ids[0])));
        }
    }

    /// A live PTY on screen: a scripted program prints fixed coloured text and stays alive.
    /// Returns false when no PTY can be spawned here (the caller should skip its scenario).
    #[cfg(unix)]
    pub fn seed_live_terminal(&mut self) -> bool {
        use std::os::unix::fs::PermissionsExt;
        let script = self.data_dir.join("golden-terminal.sh");
        let body = "#!/bin/sh\nprintf '\\033[32mready\\033[0m $ cargo test\\r\\n   Compiling lumen v0.1.0\\r\\n\\033[1;31merror\\033[0m: build\\r\\n$ '\nexec sleep 30\n";
        let _ = std::fs::create_dir_all(&self.data_dir);
        if std::fs::write(&script, body).is_err() {
            return false;
        }
        let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        let Some(program) = script.to_str() else {
            return false;
        };
        let cwd = self.data_dir.clone();
        let Ok(session) =
            lumen_terminal::terminal::TerminalSession::spawn_program(&cwd, program, 20, 80)
        else {
            return false;
        };
        self.term.session = Some(session);
        self.show_tab(TabKind::Terminal);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            self.tick();
            let shown = self.term.session.as_ref().is_some_and(|terminal| {
                terminal
                    .lines()
                    .iter()
                    .any(|line| line.starts_with("error"))
            });
            if shown {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

impl State {
    /// Show `center` in the centre pane the way navigation does (view and input tests).
    pub fn show_center(&mut self, center: crate::types::CenterTab) {
        use crate::types::CenterTab;
        let tab = match center {
            CenterTab::Settings => return self.route_to_page(crate::PageKind::Settings),
            CenterTab::Inbox => return self.route_to_page(crate::PageKind::Inbox),
            CenterTab::Tasks => return self.route_to_page(crate::PageKind::Tasks),
            CenterTab::Terminal => TabKind::Terminal,
            CenterTab::PullRequest => TabKind::PullRequest,
            CenterTab::Diff => TabKind::Diff,
            CenterTab::Browser => TabKind::Browser,
            // A buffer tab needs its path: show the foreground buffer, or leave the centre alone.
            CenterTab::Editor => match self.viewer.as_ref().map(|viewer| viewer.path.clone()) {
                Some(path) => TabKind::Editor(path),
                None => return,
            },
            CenterTab::Chat => match self.active_session().map(|session| session.id.clone()) {
                Some(id) if !id.is_empty() => TabKind::Session(id),
                _ => return,
            },
        };
        self.show_tab(tab);
    }

    /// Replace the primary strip with `tabs` (the split panes stay).
    pub fn replace_tabs(&mut self, tabs: TabModel) {
        let ids: Vec<String> = self.sessions.iter().map(|s| s.id.clone()).collect();
        let dock = self.bench.dock().clone();
        self.bench = Workbench::restore(tabs, dock, self.bench.area(), &ids);
    }
}

impl State {
    /// Register an in-process fake provider for tests (no sockets or network).
    pub fn add_fake_model(
        &mut self,
        provider: &str,
        model: &str,
        responder: impl Fn(&lumen_provider::ChatRequest, &mut dyn FnMut(lumen_provider::ChatEvent))
        + Send
        + Sync
        + 'static,
    ) -> bool {
        let spec = lumen_provider::ModelSpec {
            provider: provider.to_owned(),
            provider_label: provider.to_owned(),
            id: model.to_owned(),
            label: model.to_owned(),
            efforts: lumen_provider::Effort::ALL.to_vec(),
            available: true,
            note: String::new(),
            agentic: false,
        };
        let Some(registry) = std::sync::Arc::get_mut(&mut self.providers) else {
            return false;
        };
        registry.add_fake_model(spec, std::sync::Arc::new(responder));
        true
    }
}
