//! Live, plugin-drawn UI state shared between a running plugin process and the app: status bar
//! item overrides and the trees a plugin renders into its panels and pages. The app reads it each
//! tick; a plugin writes it through `statusBar.update` and `ui.render` (validated first).

use super::ui_tree::UiNode;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusOverride {
    pub text: Option<String>,
    pub icon: Option<String>,
    pub tone: Option<String>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Default)]
pub struct LiveUi {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    status: BTreeMap<String, StatusOverride>,
    trees: BTreeMap<(bool, String), UiNode>,
    revision: u64,
}

impl LiveUi {
    fn with<T>(&self, apply: impl FnOnce(&mut Inner) -> T) -> T {
        apply(
            &mut self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    pub fn set_status(&self, id: &str, update: StatusOverride) {
        self.with(|inner| {
            let entry = inner.status.entry(id.to_owned()).or_default();
            if update.text.is_some() {
                entry.text = update.text;
            }
            if update.icon.is_some() {
                entry.icon = update.icon;
            }
            if update.tone.is_some() {
                entry.tone = update.tone;
            }
            if update.tooltip.is_some() {
                entry.tooltip = update.tooltip;
            }
            inner.revision += 1;
        });
    }

    pub fn status(&self, id: &str) -> Option<StatusOverride> {
        self.with(|inner| inner.status.get(id).cloned())
    }

    /// `page` false is a sidebar panel, true a full page.
    pub(crate) fn set_tree(&self, page: bool, id: &str, tree: UiNode) {
        self.with(|inner| {
            inner.trees.insert((page, id.to_owned()), tree);
            inner.revision += 1;
        });
    }

    pub fn tree(&self, page: bool, id: &str) -> Option<UiNode> {
        self.with(|inner| inner.trees.get(&(page, id.to_owned())).cloned())
    }

    /// Bumps on every change, so the app can skip redraws.
    pub fn revision(&self) -> u64 {
        self.with(|inner| inner.revision)
    }

    pub fn clear(&self) {
        self.with(|inner| {
            inner.status.clear();
            inner.trees.clear();
            inner.revision += 1;
        });
    }
}
