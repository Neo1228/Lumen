//! Scroll and keyboard movement of the inspector's sessions list.

use std::cell::Cell;

use lumen_input::KeyInput;

use crate::{InspectorTab, State};

/// Height of one session row.
pub const AGENT_SESSION_ROW_H: f32 = 60.0;
/// Space above the first and below the last session row.
pub const AGENT_SESSION_PAD_Y: f32 = 8.0;

const ROW_PREFIX: &str = "inspector.session.";

/// Where the list is scrolled, and the size the view last drew it at.
#[derive(Default)]
pub(crate) struct SessionList {
    scroll: f32,
    query: String,
    /// `(content height, view height)`.
    extent: Cell<(f32, f32)>,
}

impl SessionList {
    pub(crate) fn rewind(&mut self) {
        self.scroll = 0.0;
    }

    fn max_scroll(&self) -> f32 {
        let (content, view) = self.extent.get();
        (content - view).max(0.0)
    }
}

impl State {
    /// What is typed in the sessions search box.
    #[must_use]
    pub fn agent_session_query(&self) -> &str {
        &self.fleet.agent_launch.list.query
    }

    pub fn set_agent_session_query(&mut self, query: &str) {
        query.clone_into(&mut self.fleet.agent_launch.list.query);
        self.fleet.agent_launch.list.rewind();
        self.mark_dirty();
    }

    /// The sessions the search box lets through: title, last message, agent or model.
    #[must_use]
    pub fn agent_sessions_shown(&self) -> Vec<&crate::AgentSessionEntry> {
        let query = self.fleet.agent_launch.list.query.trim().to_lowercase();
        self.agent_sessions()
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || [&entry.title, &entry.preview, &entry.model]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&query))
                    || entry.agent.contains(&query)
            })
            .collect()
    }

    /// How far the sessions list is scrolled, within what the view last reported.
    #[must_use]
    pub fn agent_session_scroll(&self) -> f32 {
        let list = &self.fleet.agent_launch.list;
        list.scroll.clamp(0.0, list.max_scroll())
    }

    /// The view reports the content and visible height of the sessions list.
    pub fn report_agent_session_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && view_h > 0.0 {
            self.fleet.agent_launch.list.extent.set((content_h, view_h));
        }
    }

    /// Focus key of the row of session `index`.
    #[must_use]
    pub fn agent_session_key(&self, index: usize) -> Option<String> {
        self.agent_sessions_shown()
            .get(index)
            .map(|entry| format!("{ROW_PREFIX}{}.{}", entry.agent, entry.id))
    }

    fn agent_session_list_shown(&self) -> bool {
        self.layout.inspector_open
            && self.inspector_tab() == InspectorTab::Agents
            && !self.viewer_in_inspector()
            && !self.forge_checks().open
    }

    /// Wheel over the inspector while the sessions list shows.
    pub(crate) fn agent_session_wheel(&mut self, delta: f32) -> bool {
        if !self.agent_session_list_shown() {
            return false;
        }
        let top = self.agent_session_scroll() - delta;
        self.fleet.agent_launch.list.scroll =
            top.clamp(0.0, self.fleet.agent_launch.list.max_scroll());
        true
    }

    fn agent_session_index(&self, key: &str) -> Option<usize> {
        let tail = key.strip_prefix(ROW_PREFIX)?;
        let (agent, id) = tail.split_once('.')?;
        self.agent_sessions_shown()
            .iter()
            .position(|entry| entry.agent == agent && entry.id == id)
    }

    /// Scroll so that the row behind `key` is wholly visible (keyboard focus moved onto it).
    pub(crate) fn agent_session_reveal(&mut self, key: &str) {
        let Some(index) = self.agent_session_index(key) else {
            return;
        };
        let (_, view) = self.fleet.agent_launch.list.extent.get();
        let top = AGENT_SESSION_PAD_Y + index as f32 * AGENT_SESSION_ROW_H;
        let bottom = top + AGENT_SESSION_ROW_H;
        let mut scroll = self.agent_session_scroll();
        if top - AGENT_SESSION_PAD_Y < scroll {
            scroll = top - AGENT_SESSION_PAD_Y;
        } else if bottom + AGENT_SESSION_PAD_Y > scroll + view {
            scroll = bottom + AGENT_SESSION_PAD_Y - view;
        }
        self.fleet.agent_launch.list.scroll =
            scroll.clamp(0.0, self.fleet.agent_launch.list.max_scroll());
    }

    /// Up, Down, Page and Home/End move the focused row. `true` when consumed.
    pub(crate) fn agent_session_nav_key(&mut self, key: &KeyInput) -> bool {
        if !self.agent_session_list_shown() {
            return false;
        }
        let Some(focused) = self.composer.fields.kb_focus.as_deref() else {
            return false;
        };
        let at = self.agent_session_index(focused);
        if at.is_none() && focused != "inspector.tab.agents" {
            return false;
        }
        let Some(last) = self.agent_sessions_shown().len().checked_sub(1) else {
            return false;
        };
        let (_, view) = self.fleet.agent_launch.list.extent.get();
        let page = ((view / AGENT_SESSION_ROW_H).floor() as usize).max(1);
        let next = match (key, at) {
            (KeyInput::Down, None) => 0,
            (KeyInput::Down, Some(at)) => (at + 1).min(last),
            (KeyInput::Up, Some(at)) => at.saturating_sub(1),
            (KeyInput::PageDown, Some(at)) => (at + page).min(last),
            (KeyInput::PageUp, Some(at)) => at.saturating_sub(page),
            (KeyInput::Home, Some(_)) => 0,
            (KeyInput::End, Some(_)) => last,
            _ => return false,
        };
        let Some(next_key) = self.agent_session_key(next) else {
            return false;
        };
        self.agent_session_reveal(&next_key);
        self.request_focus_key(&next_key);
        self.composer.fields.kb_focus = Some(next_key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_agent_history::workspace_sessions::AgentSessionEntry;

    fn listed(count: usize) -> State {
        // The state keeps the folder until it is dropped.
        let dir = lumen_common::testutil::temp_dir("session-list");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.set_inspector_tab(InspectorTab::Agents);
        state.set_agent_sessions_for_scene(
            (0..count)
                .map(|n| AgentSessionEntry {
                    agent: "claude",
                    id: format!("s{n}"),
                    title: format!("Session {n}"),
                    updated: 0,
                    tokens: 0,
                    model: String::new(),
                    preview: String::new(),
                })
                .collect(),
        );
        let view = 3.0 * AGENT_SESSION_ROW_H + 2.0 * AGENT_SESSION_PAD_Y;
        let content = count as f32 * AGENT_SESSION_ROW_H + 2.0 * AGENT_SESSION_PAD_Y;
        state.report_agent_session_extent(content, view);
        state
    }

    #[test]
    fn the_wheel_scrolls_the_list_and_stops_at_both_ends() {
        let mut state = listed(10);
        assert!(state.agent_session_wheel(-100.0));
        assert!((state.agent_session_scroll() - 100.0).abs() < 0.01);
        state.agent_session_wheel(-10_000.0);
        assert!((state.agent_session_scroll() - 7.0 * AGENT_SESSION_ROW_H).abs() < 0.01);
        state.agent_session_wheel(10_000.0);
        assert!(state.agent_session_scroll().abs() < 0.01);
    }

    #[test]
    fn arrows_and_end_move_focus_and_keep_the_row_in_view() {
        let mut state = listed(10);
        state.on_focus_key(Some("inspector.tab.agents"));
        assert!(state.agent_session_nav_key(&KeyInput::Down));
        assert_eq!(state.take_focus_key(), state.agent_session_key(0));
        for _ in 0..3 {
            state.agent_session_nav_key(&KeyInput::Down);
        }
        assert_eq!(state.take_focus_key(), state.agent_session_key(3));
        assert!((state.agent_session_scroll() - AGENT_SESSION_ROW_H).abs() < 0.01);
        state.agent_session_nav_key(&KeyInput::End);
        assert_eq!(state.take_focus_key(), state.agent_session_key(9));
        assert!((state.agent_session_scroll() - 7.0 * AGENT_SESSION_ROW_H).abs() < 0.01);
        state.agent_session_nav_key(&KeyInput::Home);
        assert!(state.agent_session_scroll().abs() < 0.01);
    }

    #[test]
    fn keys_elsewhere_are_left_alone() {
        let mut state = listed(10);
        state.on_focus_key(Some("composer"));
        assert!(!state.agent_session_nav_key(&KeyInput::Down));
    }
}
