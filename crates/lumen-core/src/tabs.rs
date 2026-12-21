//! Unified tab model for Lumen: sessions and special tabs share one ordered
//! list with a single active entry.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabKind {
    Session(String),
    Settings,
    Inbox,
    Terminal,
    Tasks,
    PullRequest,
    /// An open file buffer (source, Markdown preview or image), named by its workspace path.
    Editor(String),
    /// The open source-control diff or merge-conflict view (one at a time).
    Diff,
    /// The embedded browser.
    Browser,
}

impl TabKind {
    /// Tabs whose body is drawn only by the centre pane: they never move into a split pane.
    pub fn is_centre_only(&self) -> bool {
        matches!(self, TabKind::Editor(_) | TabKind::Diff | TabKind::Browser)
    }

    /// The workspace path of an editor tab.
    pub fn editor_path(&self) -> Option<&str> {
        match self {
            TabKind::Editor(path) => Some(path),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabModel {
    pub tabs: Vec<TabKind>,
    pub active: TabKind,
    /// Tabs pinned in this strip, always the leading prefix of `tabs` in the same order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<TabKind>,
}

impl Default for TabModel {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: TabKind::Session(String::new()),
            pinned: Vec::new(),
        }
    }
}

impl TabModel {
    pub fn new(active_session: String) -> Self {
        let active = TabKind::Session(active_session.clone());
        let mut tabs = Vec::new();
        if !active_session.is_empty() {
            tabs.push(active.clone());
        }
        Self {
            tabs,
            active,
            pinned: Vec::new(),
        }
    }

    /// Whether `tab` is pinned in this strip.
    pub fn is_pinned(&self, tab: &TabKind) -> bool {
        self.pinned.contains(tab) && self.tabs.contains(tab)
    }

    /// How many leading tabs are pinned.
    pub fn pinned_count(&self) -> usize {
        self.tabs
            .iter()
            .take_while(|tab| self.pinned.contains(tab))
            .count()
    }

    /// Pin `tab`, moving it to the end of the pinned group. Preview tabs become permanent.
    pub fn pin_tab(&mut self, tab: &TabKind) {
        if self.is_pinned(tab) {
            return;
        }
        let Some(index) = self.tabs.iter().position(|t| t == tab) else {
            return;
        };
        self.pinned.push(tab.clone());
        self.tabs.remove(index);
        let at = self.pinned_count().min(self.tabs.len());
        self.tabs.insert(at, tab.clone());
    }

    /// Unpin `tab`, moving it to the start of the unpinned group.
    pub fn unpin_tab(&mut self, tab: &TabKind) {
        if !self.is_pinned(tab) {
            return;
        }
        self.pinned.retain(|t| t != tab);
        if let Some(index) = self.tabs.iter().position(|t| t == tab) {
            self.tabs.remove(index);
            let at = self.pinned_count().min(self.tabs.len());
            self.tabs.insert(at, tab.clone());
        }
    }

    pub fn toggle_pin(&mut self, tab: &TabKind) {
        if self.is_pinned(tab) {
            self.unpin_tab(tab);
        } else {
            self.pin_tab(tab);
        }
    }

    /// Add a session tab if absent without changing the active tab.
    pub fn ensure_session(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        let tab = TabKind::Session(id.to_string());
        if !self.tabs.contains(&tab) {
            self.tabs.push(tab);
        }
    }

    /// Add a session tab if absent and make it active.
    pub fn open_session(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        let tab = TabKind::Session(id.to_string());
        if !self.tabs.contains(&tab) {
            self.tabs.push(tab.clone());
        }
        self.active = tab;
    }

    /// Add and activate a special tab. Session variants are ignored.
    pub fn open_special(&mut self, tab: TabKind) {
        if !Self::is_special(&tab) {
            return;
        }
        if !self.tabs.contains(&tab) {
            self.tabs.push(tab.clone());
        }
        self.active = tab;
    }

    /// Add `tab` right after `anchor` (or after the active tab when `anchor` is absent), never
    /// inside the pinned prefix, unless it is already open. Returns whether it was added.
    pub fn insert_after(&mut self, tab: TabKind, anchor: Option<&TabKind>) -> bool {
        if self.tabs.contains(&tab) {
            return false;
        }
        let after = anchor
            .and_then(|a| self.tabs.iter().position(|t| t == a))
            .or_else(|| self.tabs.iter().position(|t| *t == self.active))
            .map_or(self.tabs.len(), |index| index + 1);
        let at = after.max(self.pinned_count()).min(self.tabs.len());
        self.tabs.insert(at, tab);
        true
    }

    /// Swap `old` for `new` in place (the active tab follows when it was `old`). False when
    /// `old` is absent or `new` is already open.
    pub fn replace_tab(&mut self, old: &TabKind, new: TabKind) -> bool {
        if self.tabs.contains(&new) {
            return false;
        }
        let Some(index) = self.tabs.iter().position(|t| t == old) else {
            return false;
        };
        self.tabs[index] = new.clone();
        if self.active == *old {
            self.active = new.clone();
        }
        if let Some(pin) = self.pinned.iter_mut().find(|t| *t == old) {
            *pin = new;
        }
        true
    }

    /// Activate a tab only if it is already present.
    pub fn select(&mut self, tab: &TabKind) {
        if self.tabs.contains(tab) {
            self.active = tab.clone();
        }
    }

    /// Remove a tab and return the new active tab, or `None` when empty.
    pub fn close(&mut self, tab: &TabKind) -> Option<TabKind> {
        let idx = self.tabs.iter().position(|t| t == tab)?;
        self.tabs.remove(idx);
        self.pinned.retain(|t| t != tab);
        if self.active == *tab {
            self.active = self.nearest_active(idx);
        }
        if self.tabs.is_empty() {
            self.active = TabKind::Session(String::new());
            None
        } else {
            Some(self.active.clone())
        }
    }

    /// Drop session tabs whose ids are not in `valid_ids`; keep special tabs.
    pub fn sync_sessions(&mut self, valid_ids: &[String]) {
        let mut seen: Vec<TabKind> = Vec::with_capacity(self.tabs.len());
        let mut deduped = Vec::with_capacity(self.tabs.len());
        for tab in self.tabs.drain(..) {
            let keep = match &tab {
                TabKind::Session(id) => !id.is_empty() && valid_ids.contains(id),
                _ => true,
            };
            if keep && !seen.contains(&tab) {
                seen.push(tab.clone());
                deduped.push(tab);
            }
        }
        self.tabs = deduped;
        self.normalize_pinned();
        if !self.tabs.contains(&self.active) {
            self.active = self
                .tabs
                .first()
                .cloned()
                .unwrap_or_else(|| TabKind::Session(String::new()));
        }
    }

    /// Repair a model read from an untrusted source: drop repeated tabs and the empty-id
    /// placeholder session, and make `active` one of the tabs (the first one, or the empty
    /// placeholder when none is left).
    pub fn repair(&mut self) {
        let mut kept: Vec<TabKind> = Vec::with_capacity(self.tabs.len());
        for tab in self.tabs.drain(..) {
            let placeholder = matches!(&tab, TabKind::Session(id) if id.is_empty());
            if !placeholder && !kept.contains(&tab) {
                kept.push(tab);
            }
        }
        self.tabs = kept;
        self.normalize_pinned();
        if !self.tabs.contains(&self.active) {
            self.active = self
                .tabs
                .first()
                .cloned()
                .unwrap_or_else(|| TabKind::Session(String::new()));
        }
    }

    /// Restore helper: activate if present, otherwise add and activate.
    pub fn set_active(&mut self, tab: TabKind) {
        if !self.tabs.contains(&tab) {
            self.tabs.push(tab.clone());
        }
        self.active = tab;
    }

    /// Remove a special tab (Settings/Inbox/Terminal) if present.
    pub fn close_special(&mut self, tab: &TabKind) -> Option<TabKind> {
        if !Self::is_special(tab) || !self.tabs.contains(tab) {
            return None;
        }
        self.close(tab)
    }

    /// Return a window of at most `max` visible tabs around `active` plus the
    /// number of hidden tabs. `active` is included whenever it exists, and pinned
    /// tabs stay visible (leading the window) while there is room for them.
    pub fn visible_window(&self, active: &TabKind, max: usize) -> (Vec<TabKind>, usize) {
        if max == 0 {
            return (Vec::new(), self.tabs.len());
        }
        let len = self.tabs.len();
        if len <= max {
            return (self.tabs.clone(), 0);
        }
        // Pinned tabs lead the strip and always show; the rest scroll around the active tab.
        let pinned = self.pinned_count().min(max.saturating_sub(1));
        if pinned > 0 {
            let rest = &self.tabs[self.pinned_count()..];
            let room = max - pinned;
            let active_in_rest = rest.iter().position(|t| t == active).unwrap_or(0);
            let half = room.saturating_sub(1) / 2;
            let mut start = active_in_rest.saturating_sub(half);
            if start + room > rest.len() {
                start = rest.len().saturating_sub(room);
            }
            let end = (start + room).min(rest.len());
            let mut visible: Vec<TabKind> = self.tabs[..pinned].to_vec();
            visible.extend_from_slice(&rest[start..end]);
            let hidden = len.saturating_sub(visible.len());
            return (visible, hidden);
        }
        let pos = self.tabs.iter().position(|t| t == active).unwrap_or(0);
        let half = (max - 1) / 2;
        let mut start = pos.saturating_sub(half);
        if start + max > len {
            start = len - max;
        }
        let end = (start + max).min(len);
        let visible = self
            .tabs
            .get(start..end)
            .map(|slice| slice.to_vec())
            .unwrap_or_default();
        let hidden = len.saturating_sub(visible.len());
        (visible, hidden)
    }

    /// Reorder tabs, clamping both indices safely.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        let len = self.tabs.len();
        if len == 0 || from >= len {
            return;
        }
        let pinned_count = self.pinned_count();
        let from_pinned = from < pinned_count;
        let (lo, hi) = if from_pinned {
            (0, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, len - 1)
        };
        let to = to.clamp(lo, hi);
        if from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
    }

    /// Keep pinned entries valid and stable-partition pinned tabs to the front.
    fn normalize_pinned(&mut self) {
        self.pinned.retain(|tab| self.tabs.contains(tab));
        if self.pinned.is_empty() {
            return;
        }
        let mut pinned = Vec::new();
        let mut rest = Vec::new();
        for tab in self.tabs.drain(..) {
            if self.pinned.contains(&tab) {
                pinned.push(tab);
            } else {
                rest.push(tab);
            }
        }
        pinned.extend(rest);
        self.tabs = pinned;
    }

    pub(crate) const fn is_special(tab: &TabKind) -> bool {
        matches!(
            tab,
            TabKind::Settings
                | TabKind::Inbox
                | TabKind::Terminal
                | TabKind::Tasks
                | TabKind::PullRequest
                | TabKind::Diff
                | TabKind::Browser
        )
    }

    fn nearest_active(&self, removed_idx: usize) -> TabKind {
        if self.tabs.is_empty() {
            return TabKind::Session(String::new());
        }
        let idx = if removed_idx > 0 { removed_idx - 1 } else { 0 };
        self.tabs
            .get(idx)
            .cloned()
            .unwrap_or_else(|| TabKind::Session(String::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> TabKind {
        TabKind::Session(id.to_string())
    }

    #[test]
    fn pinned_tabs_stay_in_the_visible_window() {
        let mut model = TabModel::default();
        for id in ["a", "b", "c", "d", "e", "f"] {
            model.ensure_session(id);
        }
        model.pin_tab(&session("a"));
        model.select(&session("f"));
        let (visible, hidden) = model.visible_window(&session("f"), 3);
        assert_eq!(visible, vec![session("a"), session("e"), session("f")]);
        assert_eq!(hidden, 3);
        // With no room beyond the pins the window still shows the active tab's neighbourhood.
        let (visible, _) = model.visible_window(&session("c"), 3);
        assert_eq!(visible.first(), Some(&session("a")));
        assert!(visible.contains(&session("c")));
    }

    #[test]
    fn session_open_ensure_sync() {
        let mut model = TabModel::default();
        model.ensure_session("a");
        model.ensure_session("a");
        model.ensure_session("b");
        assert_eq!(model.tabs, vec![session("a"), session("b")]);
        assert_eq!(model.active, session(""));

        model.open_session("c");
        assert_eq!(model.active, session("c"));
        model.select(&session("a"));
        assert_eq!(model.active, session("a"));
        model.select(&session("missing"));
        assert_eq!(model.active, session("a"));

        model.open_special(TabKind::Terminal);
        model.sync_sessions(&["b".to_string(), "z".to_string()]);
        assert_eq!(model.tabs, vec![session("b"), TabKind::Terminal]);
        assert_eq!(model.active, TabKind::Terminal);

        model.select(&session("b"));
        model.sync_sessions(&["z".to_string()]);
        assert_eq!(model.tabs, vec![TabKind::Terminal]);
        assert_eq!(model.active, TabKind::Terminal);

        model.close(&TabKind::Terminal);
        assert_eq!(model.tabs, Vec::new());
        assert_eq!(model.active, session(""));
    }

    #[test]
    fn visible_window_active_always_included() {
        let mut model = TabModel::default();
        for id in ["a", "b", "c", "d", "e"] {
            model.open_session(id);
        }
        let active = session("c");
        let (vis, hidden) = model.visible_window(&active, 3);
        assert_eq!(vis, vec![session("b"), session("c"), session("d")]);
        assert_eq!(hidden, 2);
        assert!(vis.contains(&active));

        let (vis, hidden) = model.visible_window(&session("e"), 3);
        assert_eq!(vis, vec![session("c"), session("d"), session("e")]);
        assert_eq!(hidden, 2);

        let (vis, hidden) = model.visible_window(&session("a"), 2);
        assert_eq!(vis, vec![session("a"), session("b")]);
        assert_eq!(hidden, 3);

        let (vis, hidden) = model.visible_window(&session("a"), 0);
        assert!(vis.is_empty());
        assert_eq!(hidden, 5);

        let (vis, hidden) = model.visible_window(&session("a"), 10);
        assert_eq!(vis.len(), 5);
        assert_eq!(hidden, 0);
    }

    #[test]
    fn serde_roundtrip() {
        let mut model = TabModel::new("s1".to_string());
        model.open_special(TabKind::Terminal);
        let encoded = serde_json::to_string(&model);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<TabModel, _> = serde_json::from_str(&json);
            assert!(decoded.is_ok());
            if let Ok(restored) = decoded {
                assert_eq!(restored, model);
            }
        }
    }
}
