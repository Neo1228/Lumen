//! Utility, not a gate: fingerprints the element tree of many view states so a refactor can be
//! proven structure-preserving by running it in two trees
//! (`cargo test --release -p lumen view_structure_hash -- --ignored --nocapture`).
//! `view_structure_hash` is the base set; `view_structure_hash_extended` covers rows that need
//! `State` test hooks.
use super::bench::{markdown_doc_lines, viewer_state};
use super::transcript::stress_state;
use super::*;
use crate::state::CenterTab;
use std::hash::{Hash, Hasher};

fn normalise(text: &str, dir: &std::path::Path) -> String {
    let dir = dir.to_string_lossy();
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(&line.replace(dir.as_ref(), "DIR"));
        out.push('\n');
    }
    // Session ids embed the wall clock: `s<N>-<secs>`.
    let mut cleaned = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'-' && i > 0 && bytes[i - 1].is_ascii_digit() {
            let digits = bytes[i + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits >= 9 {
                cleaned.push_str("-T");
                i += 1 + digits;
                continue;
            }
        }
        cleaned.push(bytes[i] as char);
        i += 1;
    }
    cleaned
}

/// Accumulates the structure hash of every recorded state (`LUMEN_GOLDEN_DUMP` writes each tree,
/// `LUMEN_GOLDEN_LIST` prints a hash per state).
struct Recorder {
    hasher: std::collections::hash_map::DefaultHasher,
    count: usize,
}

impl Recorder {
    fn new() -> Self {
        Self {
            hasher: std::collections::hash_map::DefaultHasher::new(),
            count: 0,
        }
    }

    fn record(&mut self, label: &str, mut state: State, dir: &std::path::Path, w: f32, h: f32) {
        // The status bar prints the workspace: pin it so widths do not depend on the checkout.
        *state.raw().cwd = "/golden/workspace".into();
        let text = normalise(&tree(state, w, h), dir);
        label.hash(&mut self.hasher);
        text.hash(&mut self.hasher);
        if let Some(out) = std::env::var_os("LUMEN_GOLDEN_DUMP") {
            let name = label.replace('/', "_");
            let _ = std::fs::write(std::path::Path::new(&out).join(name), &text);
        }
        if std::env::var_os("LUMEN_GOLDEN_LIST").is_some() {
            let mut each = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut each);
            println!("STATE {label} {:016x}", each.finish());
        }
        self.count += 1;
    }

    fn finish(self, name: &str) {
        println!("{name} {} states {:016x}", self.count, self.hasher.finish());
    }
}

#[test]
#[ignore = "utility: prints a structure hash"]
fn view_structure_hash() {
    let mut recorder = Recorder::new();
    let mut record = |label: &str, state: State, dir: &std::path::Path, w: f32, h: f32| {
        recorder.record(label, state, dir, w, h);
    };
    for dark in [true, false] {
        for (w, h) in [(1512.0_f32, 948.0_f32), (1000.0, 700.0)] {
            let mut scenario = 0;
            let mut next = |label: &str| {
                scenario += 1;
                format!("{label}/{dark}/{w}x{h}/{scenario}")
            };
            for scroll in [0.0_f32, 900.0] {
                let (dir, mut state) = stress_state("golden-home", 80);
                *state.raw().theme_dark = dark;
                *state.raw().scroll_up = scroll;
                record(&next("home"), state, &dir, w, h);
            }
            for kind in [
                PickerKind::Models,
                PickerKind::Modes,
                PickerKind::Efforts,
                PickerKind::Commands,
                PickerKind::Quick,
                PickerKind::Jump,
            ] {
                for (query, index) in [("", 0usize), ("m", 2)] {
                    let (dir, mut state) = stress_state("golden-picker", 20);
                    *state.raw().theme_dark = dark;
                    *state.raw().picker = kind;
                    *state.raw().picker_query = query.into();
                    *state.raw().picker_index = index;
                    record(&next("picker"), state, &dir, w, h);
                }
            }
            for tab in [CenterTab::Settings, CenterTab::Inbox] {
                for scroll in [0.0_f32, 300.0] {
                    let (dir, mut state) = stress_state("golden-page", 10);
                    *state.raw().theme_dark = dark;
                    state.show_center(tab);
                    *state.raw().settings_scroll = scroll;
                    if tab == CenterTab::Inbox {
                        state.apply_scene("inbox-populated");
                    }
                    record(&next("page"), state, &dir, w, h);
                }
            }
            let scenes = [
                ("approval", "approval"),
                ("approval-full", "approval-full"),
                ("worker", "worker"),
                ("context", "context"),
                ("multi", "agents"),
            ];
            for (name, scene) in scenes {
                let (dir, mut state) = stress_state("golden-scene", 12);
                *state.raw().theme_dark = dark;
                assert!(state.apply_scene(scene));
                record(&next(name), state, &dir, w, h);
            }
            for (sidebar, inspector) in [(false, false), (true, false), (false, true)] {
                let (dir, mut state) = stress_state("golden-shell", 12);
                *state.raw().theme_dark = dark;
                *state.raw().sidebar_open = sidebar;
                *state.raw().inspector_open = inspector;
                record(&next("shell"), state, &dir, w, h);
            }
            for (path, lines, preview) in [
                ("README.md", markdown_doc_lines(12), true),
                ("README.md", markdown_doc_lines(12), false),
                ("src/lib.rs", markdown_doc_lines(30), false),
            ] {
                let (dir, mut state) = viewer_state("golden-viewer", path, lines, preview);
                *state.raw().theme_dark = dark;
                *state.raw().inspector_open = true;
                *state.raw().viewer_scroll = 120.0;
                if let Some(viewer) = state.raw().viewer.as_mut() {
                    viewer.search_matches = vec![3, 9];
                    viewer.selected_line = Some(5);
                }
                record(&next("viewer"), state, &dir, w, h);
            }
        }
    }
    recorder.finish("VIEW-STRUCTURE-HASH");
}

/// Rows and states the base hash does not reach: filled plugin/automation/project rows, the
/// checkpoint row, tab drag-and-drop previews, a session list that overflows the sidebar and a
/// live terminal. Built through the `test-support` hooks of `State`.
#[test]
#[ignore = "utility: prints a structure hash"]
fn view_structure_hash_extended() {
    let mut recorder = Recorder::new();
    for dark in [true, false] {
        for (w, h) in [(1512.0_f32, 948.0_f32), (1000.0, 700.0)] {
            let mut scenario = 0;
            let mut next = |label: &str| {
                scenario += 1;
                format!("{label}/{dark}/{w}x{h}/{scenario}")
            };
            let (dir, mut state) = stress_state("golden-ext-rows", 6);
            *state.raw().theme_dark = dark;
            state.seed_extension_rows();
            state.show_settings();
            recorder.record(&next("extension-rows"), state, &dir, w, h);

            for settings in [false, true] {
                let (dir, mut state) = stress_state("golden-checkpoint", 6);
                *state.raw().theme_dark = dark;
                *state.raw().cwd = "/golden/workspace".into();
                state.seed_checkpoint("Restore the reconnect work before review", "in-progress");
                if settings {
                    state.show_settings();
                }
                recorder.record(&next("checkpoint"), state, &dir, w, h);
            }

            for to_edge in [false, true] {
                let (dir, mut state) = stress_state("golden-drag", 6);
                *state.raw().theme_dark = dark;
                state.seed_tab_drag(to_edge);
                recorder.record(&next("tab-drag"), state, &dir, w, h);
            }

            for scroll in [0usize, 7, 30] {
                let (dir, mut state) = stress_state("golden-long-list", 6);
                *state.raw().theme_dark = dark;
                state.seed_session_list(40, scroll);
                recorder.record(&next("long-session-list"), state, &dir, w, h);
            }

            #[cfg(unix)]
            {
                let (dir, mut state) = stress_state("golden-live-terminal", 6);
                *state.raw().theme_dark = dark;
                if state.seed_live_terminal() {
                    recorder.record(&next("live-terminal"), state, &dir, w, h);
                } else {
                    println!("SKIP live-terminal: no PTY");
                }
            }
        }
    }
    recorder.finish("VIEW-STRUCTURE-HASH-EXTENDED");
}
