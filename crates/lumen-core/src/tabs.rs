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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabModel {
    pub tabs: Vec<TabKind>,
    pub active: TabKind,
}

impl Default for TabModel {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: TabKind::Session(String::new()),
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
        Self { tabs, active }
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
    /// number of hidden tabs. `active` is included whenever it exists.
    pub fn visible_window(&self, active: &TabKind, max: usize) -> (Vec<TabKind>, usize) {
        if max == 0 {
            return (Vec::new(), self.tabs.len());
        }
        let len = self.tabs.len();
        if len <= max {
            return (self.tabs.clone(), 0);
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
        let to = to.min(len - 1);
        if from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
    }

    pub(crate) const fn is_special(tab: &TabKind) -> bool {
        matches!(
            tab,
            TabKind::Settings
                | TabKind::Inbox
                | TabKind::Terminal
                | TabKind::Tasks
                | TabKind::PullRequest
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
    fn new_and_default() {
        let empty = TabModel::default();
        assert!(empty.tabs.is_empty());
        assert_eq!(empty.active, session(""));

        let model = TabModel::new("s1".to_string());
        assert_eq!(model.tabs, vec![session("s1")]);
        assert_eq!(model.active, session("s1"));

        let blank = TabModel::new(String::new());
        assert!(blank.tabs.is_empty());
        assert_eq!(blank.active, session(""));
    }

    #[test]
    fn special_open_close_dedup() {
        let mut model = TabModel::new("s1".to_string());
        model.open_special(TabKind::Settings);
        model.open_special(TabKind::Inbox);
        model.open_special(TabKind::Settings);
        assert_eq!(
            model.tabs,
            vec![session("s1"), TabKind::Settings, TabKind::Inbox]
        );
        assert_eq!(model.active, TabKind::Settings);

        model.open_special(session("ignored"));
        assert_eq!(model.tabs.len(), 3);
        assert_eq!(model.active, TabKind::Settings);

        assert!(TabModel::is_special(&TabKind::Terminal));
        assert!(!TabModel::is_special(&session("s1")));

        assert_eq!(model.close_special(&session("s1")), None);
        assert_eq!(model.close_special(&TabKind::Terminal), None);
        assert_eq!(
            model.close_special(&TabKind::Inbox),
            Some(TabKind::Settings)
        );
        assert_eq!(model.tabs, vec![session("s1"), TabKind::Settings]);
    }

    #[test]
    fn close_active_nearest() {
        let mut model = TabModel::default();
        model.open_session("a");
        model.open_session("b");
        model.open_session("c");
        model.select(&session("b"));
        assert_eq!(model.close(&session("b")), Some(session("a")));
        assert_eq!(model.tabs, vec![session("a"), session("c")]);

        model.select(&session("a"));
        assert_eq!(model.close(&session("a")), Some(session("c")));
        assert_eq!(model.active, session("c"));
        assert_eq!(model.close(&session("zzz")), None);

        assert_eq!(model.close(&session("c")), None);
        assert!(model.tabs.is_empty());
        assert_eq!(model.active, session(""));
    }

    #[test]
    fn restore_set_active() {
        let mut model = TabModel::default();
        model.set_active(TabKind::Settings);
        model.set_active(session("a"));
        model.set_active(TabKind::Settings);
        assert_eq!(model.tabs, vec![TabKind::Settings, session("a")]);
        assert_eq!(model.active, TabKind::Settings);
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
    fn move_tab_clamps() {
        let mut model = TabModel::default();
        model.open_session("a");
        model.open_session("b");
        model.open_special(TabKind::Inbox);
        model.move_tab(0, 2);
        assert_eq!(model.tabs, vec![session("b"), TabKind::Inbox, session("a")]);
        assert_eq!(model.active, TabKind::Inbox);

        model.move_tab(9, 0);
        assert_eq!(model.tabs, vec![session("b"), TabKind::Inbox, session("a")]);
        model.move_tab(2, 99);
        assert_eq!(model.tabs, vec![session("b"), TabKind::Inbox, session("a")]);
        model.move_tab(2, 0);
        assert_eq!(model.tabs, vec![session("a"), session("b"), TabKind::Inbox]);
        model.move_tab(1, 1);
        assert_eq!(model.tabs, vec![session("a"), session("b"), TabKind::Inbox]);
    }

    #[test]
    fn sync_dedupes_and_ignores_empty_sessions() {
        let mut model = TabModel::default();
        model.ensure_session("");
        model.open_session("");
        assert!(model.tabs.is_empty());

        model.tabs = vec![
            session("a"),
            session("a"),
            TabKind::Settings,
            TabKind::Settings,
            session("dead"),
            session(""),
        ];
        model.active = session("dead");
        model.sync_sessions(&["a".to_string()]);
        assert_eq!(model.tabs, vec![session("a"), TabKind::Settings]);
        assert_eq!(model.active, session("a"));
        assert_eq!(model.close(&TabKind::Settings), Some(session("a")));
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

/// Pins the window arithmetic of `TabModel::visible_window` (centring on the
/// active tab for odd and even widths, and the clamp at the right end).
#[cfg(test)]
mod visible_window_tests {
    use super::*;

    fn model(count: usize) -> TabModel {
        let tabs = (0..count)
            .map(|i| TabKind::Session(format!("t{i}")))
            .collect();
        TabModel {
            tabs,
            active: TabKind::Session("t0".into()),
        }
    }

    fn ids(tabs: &[TabKind]) -> Vec<usize> {
        tabs.iter()
            .map(|tab| match tab {
                TabKind::Session(id) => id[1..].parse().unwrap_or(usize::MAX),
                _ => usize::MAX,
            })
            .collect()
    }

    fn window(count: usize, active: usize, max: usize) -> (Vec<usize>, usize) {
        let model = model(count);
        let (visible, hidden) = model.visible_window(&TabKind::Session(format!("t{active}")), max);
        (ids(&visible), hidden)
    }

    #[test]
    fn an_even_width_window_keeps_one_more_tab_after_the_active_tab_than_before() {
        // max 4: the active tab sits at index 1 of the window (half = (4 - 1) / 2 = 1).
        assert_eq!(window(10, 5, 4), (vec![4, 5, 6, 7], 6));
        assert_eq!(window(10, 3, 4), (vec![2, 3, 4, 5], 6));
        assert_eq!(window(10, 6, 2), (vec![6, 7], 8));
    }

    #[test]
    fn an_odd_width_window_is_centred_on_the_active_tab() {
        assert_eq!(window(10, 5, 3), (vec![4, 5, 6], 7));
        assert_eq!(window(10, 5, 5), (vec![3, 4, 5, 6, 7], 5));
    }

    #[test]
    fn the_window_is_pulled_back_so_it_never_shrinks_at_the_end() {
        // Active tab at the last positions: the window slides left to stay `max` wide.
        assert_eq!(window(7, 6, 4), (vec![3, 4, 5, 6], 3));
        assert_eq!(window(7, 5, 4), (vec![3, 4, 5, 6], 3));
        assert_eq!(window(7, 5, 3), (vec![4, 5, 6], 4));
        // Exactly fitting at the end leaves the window where it is.
        assert_eq!(window(7, 4, 3), (vec![3, 4, 5], 4));
    }

    #[test]
    fn the_window_is_pulled_back_even_when_it_overshoots_by_one() {
        assert_eq!(window(6, 5, 3), (vec![3, 4, 5], 3));
        assert_eq!(window(5, 4, 2), (vec![3, 4], 3));
    }

    #[test]
    fn the_window_is_always_exactly_max_wide_and_holds_the_active_tab() {
        for count in 1..=12 {
            for max in 1..=count {
                for active in 0..count {
                    let (visible, hidden) = window(count, active, max);
                    assert_eq!(
                        visible.len(),
                        max.min(count),
                        "count {count} max {max} active {active}"
                    );
                    assert_eq!(hidden, count - visible.len());
                    assert!(
                        visible.contains(&active),
                        "count {count} max {max} active {active}"
                    );
                    assert!(visible.windows(2).all(|w| w[1] == w[0] + 1));
                }
            }
        }
    }
}
