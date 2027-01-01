//! Split panes that show a file, a diff or the browser beside a chat or a terminal.
//!
//! The workbench says which pane holds which tab. One file buffer is live (it has the caret,
//! undo and the file tools): the one in the focused pane, else the one that was live last.
//! Every other pane showing a file draws its stashed text and takes over on a click. There is
//! one diff and one browser page, so those draw in whichever pane holds their tab.

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::tabs::TabKind;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::types::{CenterTab, FocusArea};
use lumen_git::diff::{DiffSource, DiffView};

/// A file pane that is not the live buffer, as the view paints it.
#[derive(Clone, Copy, Debug)]
pub struct PeekView<'a> {
    pub lines: &'a lumen_core::textlines::TextLines,
    pub scroll: f32,
    /// The buffer has unsaved edits.
    pub dirty: bool,
}

/// The diff a split pane showed, kept so the layout comes back with its content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SplitDiff {
    pub(crate) path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) old_path: Option<String>,
    pub(crate) source: String,
}

fn source_key(source: &DiffSource) -> Option<String> {
    Some(match source {
        DiffSource::Staged => "staged".to_owned(),
        DiffSource::Unstaged => "unstaged".to_owned(),
        DiffSource::Untracked => "untracked".to_owned(),
        DiffSource::Branch(base) => format!("branch:{base}"),
        DiffSource::Commit(id) => format!("commit:{id}"),
        DiffSource::Range { from, to } => format!("range:{from}..{to}"),
        DiffSource::All(scope) => format!("all:{}", source_key(scope)?),
        // Compares an unsaved buffer: there is nothing on disk to read back.
        DiffSource::Compare(_) | DiffSource::Turn(_) => return None,
    })
}

fn source_from_key(key: &str) -> Option<DiffSource> {
    let (kind, rest) = key.split_once(':').unwrap_or((key, ""));
    Some(match kind {
        "staged" => DiffSource::Staged,
        "unstaged" => DiffSource::Unstaged,
        "untracked" => DiffSource::Untracked,
        "branch" if !rest.is_empty() => DiffSource::Branch(rest.to_owned()),
        "commit" if !rest.is_empty() => DiffSource::Commit(rest.to_owned()),
        "range" => {
            let (from, to) = rest.split_once("..")?;
            DiffSource::Range {
                from: from.to_owned(),
                to: to.to_owned(),
            }
        }
        "all" => DiffSource::All(Box::new(source_from_key(rest)?)),
        _ => return None,
    })
}

fn draws_viewer(tab: &TabKind) -> bool {
    matches!(tab, TabKind::Editor(_) | TabKind::Diff)
}

impl State {
    /// The pane whose selected tab is `tab`.
    pub fn group_showing(&self, tab: &TabKind) -> Option<u32> {
        self.layout.bench.group_showing(tab)
    }

    /// The pane that draws the live file buffer.
    pub(crate) fn live_editor_group(&self) -> u32 {
        self.preview
            .viewer
            .as_ref()
            .and_then(|viewer| self.group_showing(&TabKind::Editor(viewer.path.clone())))
            .unwrap_or(PRIMARY_GROUP)
    }

    /// Where a newly opened file or diff goes: the focused pane when it already shows one,
    /// else a split pane that does, else the primary pane.
    pub(crate) fn viewer_host_group(&self) -> u32 {
        let shows = |group: u32| {
            self.layout
                .bench
                .group(group)
                .is_some_and(|model| draws_viewer(&model.active))
        };
        let focused = self.focused_group();
        if shows(focused) {
            return focused;
        }
        self.dock()
            .leaf_groups()
            .into_iter()
            .find(|group| *group != PRIMARY_GROUP && shows(*group))
            .unwrap_or(PRIMARY_GROUP)
    }

    /// A split pane holding a file, a diff or the page has the keyboard, so keys are not the
    /// primary pane's.
    pub(crate) fn viewer_pane_focused(&self) -> bool {
        let group = self.focused_group();
        group != PRIMARY_GROUP
            && self.layout.bench.group(group).is_some_and(|model| {
                draws_viewer(&model.active) || model.active == TabKind::Browser
            })
    }

    /// Typing goes to the file editor. With panes split, only while its own pane is focused.
    pub(crate) fn editor_has_keys(&self) -> bool {
        if !self.code.edit_mode || self.code.editor.is_none() {
            return false;
        }
        if !self.dock().is_split() || !self.editor_in_centre() {
            return true;
        }
        self.focus() == FocusArea::Viewer && self.focused_group() == self.live_editor_group()
    }

    /// The browser page is on screen and its pane is the focused one.
    pub(crate) fn browser_has_focus(&self) -> bool {
        self.preview.browser_ui.open
            && (!self.dock().is_split()
                || self.group_showing(&TabKind::Browser) == Some(self.focused_group()))
    }

    /// What the focused pane shows.
    pub(crate) fn focused_view(&self) -> CenterTab {
        let group = self.focused_group();
        match self
            .layout
            .bench
            .group(group)
            .filter(|_| group != PRIMARY_GROUP)
        {
            Some(model) => match model.active {
                TabKind::Terminal => CenterTab::Terminal,
                TabKind::PullRequest => CenterTab::PullRequest,
                TabKind::Editor(_) => CenterTab::Editor,
                TabKind::Diff => CenterTab::Diff,
                TabKind::Browser => CenterTab::Browser,
                TabKind::Session(_) | TabKind::Settings | TabKind::Inbox | TabKind::Tasks => {
                    CenterTab::Chat
                }
            },
            None => self.center_tab(),
        }
    }

    /// A split pane that has the keyboard, for its focus line.
    pub fn pane_focused(&self, group: u32) -> bool {
        self.dock().is_split() && self.focused_group() == group
    }

    /// Give a pane the keyboard: keys follow what it shows.
    pub fn focus_pane(&mut self, group: u32) {
        if !self.layout.bench.focus_group(group) || !self.dock().is_split() {
            return;
        }
        let Some(active) = self
            .layout
            .bench
            .group(group)
            .map(|model| model.active.clone())
        else {
            return;
        };
        match active {
            TabKind::Editor(path) => {
                self.bring_buffer_forward(&path);
                self.set_focus(FocusArea::Viewer);
                self.sync_peek_lines();
            }
            TabKind::Diff => self.set_focus(FocusArea::Viewer),
            TabKind::Terminal => self.set_focus(FocusArea::Terminal),
            _ => self.set_focus(FocusArea::Chat),
        }
    }

    /// Show `tab` in the pane that has it, or in the primary pane when it is closed, leaving
    /// any page that covers the workbench.
    pub(crate) fn reveal_tab(&mut self, tab: TabKind) {
        if !self.layout.bench.contains(&tab)
            || self.layout.bench.group_of(&tab) == Some(PRIMARY_GROUP)
        {
            self.show_tab(tab);
            return;
        }
        self.drop_page();
        self.layout.bench.reveal(tab);
    }

    /// Scroll the diff or conflict view drawn in a workbench pane.
    pub(crate) fn diff_pane_wheel(&mut self, delta: f32) -> bool {
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.scroll_by(-delta);
            true
        } else if let Some(conflict) = self.scm.conflict.as_mut() {
            conflict.scroll_by(-delta);
            true
        } else {
            false
        }
    }

    /// After panes changed: the live buffer is one that is on screen, preferring the focused
    /// pane's, and the strips and the browser agree with the layout.
    pub(crate) fn settle_panes(&mut self) {
        if self.editor_in_centre() {
            let path_of = |group: u32| {
                self.layout
                    .bench
                    .group(group)
                    .and_then(|model| model.active.editor_path().map(str::to_owned))
            };
            let live_shown = self.preview.viewer.as_ref().is_some_and(|viewer| {
                self.group_showing(&TabKind::Editor(viewer.path.clone()))
                    .is_some()
            });
            let wanted = path_of(self.focused_group()).or_else(|| {
                if live_shown {
                    None
                } else {
                    self.dock().leaf_groups().into_iter().find_map(path_of)
                }
            });
            if let Some(path) = wanted {
                self.bring_buffer_forward(&path);
            }
        }
        self.sync_centre_tabs();
    }

    /// The page shows while its tab is some pane's selected one; a tab left behind hides it.
    pub(crate) fn sync_browser_pane(&mut self) {
        let shown = self.group_showing(&TabKind::Browser);
        match shown {
            Some(group) if group != PRIMARY_GROUP => {
                if !self.preview.browser_ui.open && self.page().is_none() {
                    self.preview.browser_ui.open = true;
                }
            }
            Some(_) => {}
            None if self.preview.browser_ui.open
                && self.layout.bench.contains(&TabKind::Browser) =>
            {
                self.browser_hide_panel();
            }
            None => {}
        }
    }

    /// A buffer stashed while editing keeps only the editor's text; a pane that draws it needs
    /// the lines.
    pub(crate) fn sync_peek_lines(&mut self) {
        for path in self.paths_in_panes() {
            self.fill_stashed_lines(&path);
        }
    }

    /// The buffers the split layout has on screen.
    pub(crate) fn paths_in_panes(&self) -> Vec<String> {
        self.dock()
            .leaf_groups()
            .into_iter()
            .filter_map(|group| self.layout.bench.group(group))
            .filter_map(|model| model.active.editor_path().map(str::to_owned))
            .collect()
    }

    /// The diff pane a split layout holds, for persisting.
    pub(crate) fn split_diff_record(&self) -> Option<SplitDiff> {
        if self.layout.bench.group_of(&TabKind::Diff)? == PRIMARY_GROUP {
            return None;
        }
        let diff = self.scm.diff.as_ref()?;
        Some(SplitDiff {
            path: diff.path.clone(),
            old_path: diff.old_path.clone(),
            source: source_key(&diff.source)?,
        })
    }

    /// Read the diff of a restored split pane again; without a record the pane's diff tab goes.
    pub(crate) fn restore_split_diff(&mut self, record: Option<SplitDiff>) {
        if self.layout.bench.group_of(&TabKind::Diff).is_none() {
            return;
        }
        let view = record
            .filter(|_| self.editor_in_centre())
            .and_then(|record| {
                let source = source_from_key(&record.source)?;
                Some(DiffView::new(
                    &record.path,
                    record.old_path.as_deref(),
                    source,
                    self.default_diff_layout(),
                ))
            });
        match view {
            Some(view) => {
                self.scm.diff = Some(view);
                self.reload_diff();
            }
            None => {
                self.layout.bench.close(&TabKind::Diff);
            }
        }
    }
}
