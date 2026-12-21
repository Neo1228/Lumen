//! EditorFiles: scenes for `lumen --scene <name>`.
//!
//! Only the EditorFiles owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("files-root-error", |state| state.scene_files_root_error()),
    ("viewer-front-matter", |state| {
        state.scene_viewer_front_matter()
    }),
    ("light-viewer-front-matter", |state| {
        state.set_theme(false);
        state.scene_viewer_front_matter()
    }),
    ("files-root-error-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_files_root_error()
    }),
    ("viewer-front-matter-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_front_matter()
    }),
    ("light-viewer-front-matter-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(false);
        state.scene_viewer_front_matter()
    }),
    ("editor-conflict-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_editor_conflict()
    }),
    ("viewer-preview-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_preview()
    }),
    ("search-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_search()
    }),
];

impl crate::State {
    /// The workspace root could not be listed: a centred status with a Retry button.
    fn scene_files_root_error(&mut self) {
        // Let the real root scan land first so a late result cannot replace the error.
        for _ in 0..200 {
            self.tick();
            if self.tree.dir_children.contains_key("") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.tree.dir_children.remove("");
        self.tree.scan_side.record(
            "",
            0,
            Some(
                "EACCES: permission denied, scandir '/Users/alexandria.hernandez/Projects/platform/monorepo/services/customer-identity-and-access-management/packages/shared-contracts/generated'",
            ),
            &[],
        );
        self.inspector_open = true;
        self.bump_file_tree();
        self.file_rows_changed();
    }
}

const FRONT_MATTER_DOC: &str = "---\ntitle: Release notes\nauthor: Docs team\ntags: [release, changelog]\ndraft: false\n---\n# Release notes\n\nThe editor split now takes the caret in either pane, and large files save without freezing the window.\n\n- BMP and ICO images open in the viewer\n- Semicolon separated CSV files open as tables\n";

impl crate::State {
    /// A Markdown page with a YAML front-matter block, shown as a preview.
    fn scene_viewer_front_matter(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        self.viewer = Some(ViewerState {
            rev: 1,
            path: "docs/release-notes.md".into(),
            is_binary: false,
            size: FRONT_MATTER_DOC.len() as u64,
            lines: std::sync::Arc::new(FRONT_MATTER_DOC.lines().map(str::to_owned).collect()),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.inspector_open = true;
        self.viewer_preview = true;
        self.scene_adopt_viewer();
        self.set_focus(FocusArea::Viewer);
    }
}
