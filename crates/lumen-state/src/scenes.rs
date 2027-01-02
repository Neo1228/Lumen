//! Deterministic scene builders used by the headless renderer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use lumen_core::dock::{DockEdge, SplitAxis};
use lumen_core::tabs::TabKind;

use crate::InspectorTab;
use crate::LineAuthor;
use crate::LineKind;
use crate::OnboardingStep;
use crate::State;
use crate::agents::{AgentRole, AgentRun, RunState};
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::remote_hosts::RemoteTab;
use crate::status::StatusMessage;
use crate::util::shorten;
use crate::workspaces::port_forward::ForwardError;
use crate::workspaces::port_forward::PortsDialog;
use lumen_agent_history::workspace_sessions::AgentSessionEntry;
use lumen_core::session::Msg;
use lumen_core::session::ToolNote;
use lumen_git::diff::DiffLayout;
use lumen_git::diff::DiffSource;
use lumen_integrations::browser::LoadFailure;
use lumen_integrations::browser::LoadFailureKind;
use lumen_integrations::browser::PagePrompt;
use lumen_integrations::browser::PagePromptKind;
use std::fs;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

/// Prompts of the recorded runs in the automation scenes.
pub(crate) const RUN_AUDIT_PROMPT: &str =
    "Audit dependency advisories and open a PR for safe updates.";
pub(crate) const RUN_RELEASE_PROMPT: &str = "Draft release notes from merged pull requests.";
pub(crate) const RUN_TRIAGE_PROMPT: &str = "Label new issues and route them to the right owner.";

impl State {
    /// `<slug>[:light][:ko]`: open one settings pane in the chosen theme and language.
    fn apply_pane_scene(&mut self, spec: &str) -> bool {
        let mut parts = spec.split(':');
        let Some(slug) = parts.next() else {
            return false;
        };
        let Some(pane) = crate::SettingsPane::ALL
            .iter()
            .copied()
            .find(|pane| pane.slug() == slug)
        else {
            return false;
        };
        let mut scroll: Option<f32> = None;
        for flag in parts {
            if let Some(value) = flag.strip_prefix("scroll=") {
                scroll = value.parse::<f32>().ok().filter(|value| value.is_finite());
                continue;
            }
            match flag {
                "light" => self.set_theme(false),
                "ko" => self.set_language(crate::Lang::Ko),
                _ => return false,
            }
        }
        self.show_settings_pane(pane);
        if let Some(y) = scroll {
            self.layout.settings_scroll = y.max(0.0);
        }
        true
    }
}

impl State {
    /// Pick which upload dialog the browser prompt scene shows.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scene_set_file_chooser(&mut self, available: bool) {
        self.preview.browser_ui.file_chooser = available;
    }
}

// Scene helpers with fixed English status text: fixtures, so this file is outside the status lint.
impl State {
    pub(crate) fn scene_multi_agent(&mut self) {
        let now = Instant::now();
        self.fleet.agents.push(AgentRun {
            id: 1,
            role: AgentRole::Scout,
            title: "Trace reconnect and backoff paths".into(),
            prompt: "Trace reconnect and backoff paths in stream.ts and backoff.ts".into(),
            status: RunState::Done,
            detail: "Completed".into(),
            output: "stream.ts relies on a 10s heartbeat with no silence failure; backoff.ts resets delay on every message. session.updated can arrive before the initial list fetch.".into(),
            tokens: 1840,
            cost_usd: 0.004,
            elapsed_secs: 4,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            finished_secs: Some(4),
            writes_in: None,
        });
        self.fleet.agents.push(AgentRun {
            id: 2,
            role: AgentRole::Reviewer,
            title: "Review sidebar store ordering race".into(),
            prompt: "Review sidebar store ordering race".into(),
            status: RunState::Running,
            detail: "read_file apps/lumen/src/state.rs · running".into(),
            output: "Checking session.updated handling against the initial list fetch…".into(),
            tokens: 640,
            cost_usd: 0.001,
            elapsed_secs: 3,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            // Pinned: a live run counts seconds from `started`, so the sheet and the sidebar row
            // would read "1s" in a snapshot taken a second late instead of the "0s" they show.
            finished_secs: Some(0),
            writes_in: None,
        });
        self.fleet.continue_run_ids_after(2);
        self.fleet.selected_agent = Some(2);
        self.status = StatusMessage::info("Reviewing sidebar ordering race…");
    }

    pub(crate) fn scene_approval(&mut self) {
        self.scene_multi_agent();
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "cargo test --offline --workspace -- --nocapture".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_approval_full(&mut self) {
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "plan_review".into(),
                preview: None,
                detail: "Edit 3 files in apps/lumen/src and run cargo test".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_approval_diff(&mut self) {
        self.scene_multi_agent();
        use lumen_provider::{
            ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk, PreviewLine,
        };
        let preview = ApprovalPreview {
            files: vec![
                PreviewFile {
                    path: "crates/provider/src/native/fs_tools.rs".into(),
                    kind: ChangeKind::Modified,
                    base_hash: Some("0f1e2d3c4b5a69788796a5b4c3d2e1f0".into()),
                    added: 2,
                    removed: 1,
                    hunks: vec![PreviewHunk {
                        id: "f0.h0".into(),
                        header: "@@ -412,7 +412,8 @@ fn write_file(".into(),
                        old_start: 412,
                        old_count: 5,
                        new_start: 412,
                        new_count: 6,
                        lines: vec![
                            PreviewLine {
                                kind: ChangeKindLine::Context,
                                old: Some(412),
                                new: Some(412),
                                text: "let target = resolve_tool_path(root, path, allow_outside)?;"
                                    .into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Removed,
                                old: Some(413),
                                new: None,
                                text: "let bytes = content.as_bytes();".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Added,
                                old: None,
                                new: Some(413),
                                text: "let bytes = keep_line_endings(&target, content);".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Added,
                                old: None,
                                new: Some(414),
                                text: "let hash = content_hash(&bytes);".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Context,
                                old: Some(414),
                                new: Some(415),
                                text: "match write_atomic(&target, &bytes) {".into(),
                            },
                        ],
                    }],
                    unseen: None,
                },
                PreviewFile {
                    path: "crates/provider/src/native/line_endings.rs".into(),
                    kind: ChangeKind::Added,
                    base_hash: None,
                    added: 2,
                    removed: 0,
                    hunks: vec![PreviewHunk {
                        id: "f1.h0".into(),
                        header: "@@ -0,0 +1,2 @@".into(),
                        old_start: 0,
                        old_count: 0,
                        new_start: 1,
                        new_count: 2,
                        lines: [
                            "/// Text written with the line endings the file already has.",
                            "pub fn keep_line_endings(path: &Path, text: &str) -> Vec<u8> {",
                        ]
                        .into_iter()
                        .zip(1..)
                        .map(|(text, at)| PreviewLine {
                            kind: ChangeKindLine::Added,
                            old: None,
                            new: Some(at),
                            text: text.into(),
                        })
                        .collect(),
                    }],
                    unseen: None,
                },
            ],
            truncated: false,
            full: Default::default(),
        };
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "apply_patch".into(),
                preview: Some(preview),
                detail: "apply_patch 2 file section(s)".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }
}

mod agents;
mod browser;
mod chat;
mod chat_surface;
mod dialogs;
mod editor;
mod forge;
mod git;
mod platform;
mod settings;
mod shell;
mod terminal;
pub(crate) mod viewers;
mod workspace;

/// Puts a `State` into one named scene.
pub type SceneBuilder = fn(&mut State);

/// The product areas that hold scenes, in table order.
pub const SCENE_GROUPS: [&str; 11] = [
    "chat",
    "agents",
    "settings",
    "workspace",
    "git",
    "editor",
    "terminal",
    "browser",
    "platform",
    "shell",
    "dialogs",
];

/// Each group's table, parallel to [`SCENE_GROUPS`].
const TABLES: [&[(&str, SceneBuilder)]; 11] = [
    chat::SCENES,
    agents::SCENES,
    settings::SCENES,
    workspace::SCENES,
    git::SCENES,
    editor::SCENES,
    terminal::SCENES,
    browser::SCENES,
    platform::SCENES,
    shell::SCENES,
    dialogs::SCENES,
];

/// Named scenes for `lumen --scene <name>`: deterministic states the headless renderer
/// snapshots. A new scene is a row in its area's file under `scenes/`.
pub fn scenes() -> &'static [(&'static str, SceneBuilder)] {
    static ALL: LazyLock<Vec<(&'static str, SceneBuilder)>> = LazyLock::new(|| TABLES.concat());
    &ALL
}

/// The scenes of one group (empty for an unknown name).
pub fn group_scenes(group: &str) -> &'static [(&'static str, SceneBuilder)] {
    SCENE_GROUPS
        .iter()
        .position(|name| *name == group)
        .map_or(&[], |index| TABLES[index])
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{SCENE_GROUPS, group_scenes, scenes};

    #[test]
    fn a_scene_window_without_a_workspace_leaves_the_launch_folder() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-scene", "launch");
        let mut state = crate::State::new_with_data_dir(dir.to_path_buf());
        state.begin_scene();
        assert!(
            state.ws.cwd.join("docs/guide/files.md").is_file(),
            "{:?}",
            state.ws.cwd
        );
        assert_ne!(Some(state.ws.cwd.clone()), std::env::current_dir().ok());
    }

    /// Rows listed twice with the same builder; the scene count includes them.
    const REPEATS: [&str; 2] = ["light-settings-mcp", "light-settings-mobile"];

    /// A change in the folder must not start a scan whose result replaces the scene's error.
    #[test]
    fn the_root_error_scene_survives_a_change_in_the_folder() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-scene", "root-error");
        let ws = dir.join("ws");
        std::fs::create_dir_all(&ws).expect("workspace");
        let mut state = crate::State::desktop_in(dir.join("data"), Some(ws.clone()), true);
        state.scene_files_root_error();
        assert!(state.dir_error("").is_some());
        std::fs::write(ws.join("late.txt"), "late").expect("change");
        // Unwatched the error stays; a watched folder replaced it after 50 ms.
        for _ in 0..50 {
            state.tick();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(state.dir_error("").is_some());
    }

    #[test]
    fn scene_names_are_unique_and_kebab_case() {
        let mut seen = HashSet::new();
        for (name, _) in scenes() {
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                    && !name.is_empty(),
                "scene name {name:?} must be lowercase kebab-case"
            );
            assert!(
                seen.insert(*name) || REPEATS.contains(name),
                "duplicate scene name {name:?}"
            );
        }
    }

    #[test]
    fn every_group_is_part_of_the_table() {
        let total: usize = SCENE_GROUPS.iter().map(|g| group_scenes(g).len()).sum();
        assert_eq!(total, scenes().len());
        assert!(group_scenes("no-such-group").is_empty());
    }
}
