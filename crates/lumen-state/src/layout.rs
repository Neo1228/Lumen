//! Layout widths, scroll limits, hover/tooltip and seam focus.

use std::time::{Duration, Instant};

use lumen_input::KeyInput;

use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};

use crate::State;
use crate::drag::{Drag, TabDrag};
use crate::persist::{default_inspector_width, default_sidebar_width, default_split_ratio};
use crate::status::StatusMessage;
use crate::tabs::parse_dock_tab_key;
use crate::types::{CenterTab, FocusArea, FocusedSeam, LayoutWidths, PickerKind};

/// Chat column a widened inspector leaves free (window - 320 - occupied).
const WIDE_INSPECTOR_MAIN_MIN: f32 = 320.0;
/// Smallest width the main card keeps when the window narrows.
const MAIN_MIN_W: f32 = 320.0;
/// Sidebar width floor in a window too narrow for its 220 px minimum plus the main card.
const NARROW_SIDEBAR_MIN: f32 = 120.0;
/// Narrowest window that shows the sidebar unasked.
const SIDEBAR_AUTO_COLLAPSE_W: f32 = 760.0;
/// The centre pane keeps at least this much width at narrow windows.
const NARROW_MAIN_MIN: f32 = 160.0;
/// A widened inspector is never narrower than this.
const WIDE_INSPECTOR_MIN: f32 = 220.0;

/// Hover time before a tooltip shows.
pub(super) const TOOLTIP_DELAY: Duration = Duration::from_millis(600);

/// Narrowest window that still gives the inspector its own column.
const INSPECTOR_COLUMN_MIN_W: f32 = 1040.0;
/// Main pane left visible beside the inspector drawer, so a press there can close it.
const INSPECTOR_DRAWER_GAP: f32 = 56.0;

impl State {
    /// Height of the window menu bar while shown.
    pub(crate) fn menu_bar_height(&self) -> f32 {
        if self.menu_bar_visible() {
            lumen_core::layout::MENU_BAR_H
        } else {
            0.0
        }
    }

    /// Height of the menu bar plus header area above a page body.
    pub(crate) fn page_view_h(&self) -> f32 {
        lumen_core::layout::page_view_height(self.viewport.1.max(1.0) - self.menu_bar_height())
    }

    /// Height of the status bar: zero while the View > Appearance toggle hides it.
    #[must_use]
    pub fn status_bar_h(&self) -> f32 {
        if self.pane_prefs().status_bar_visible {
            lumen_core::layout::STATUS_H
        } else {
            0.0
        }
    }

    /// Height of the shell content area (above the status bar, below the menu bar).
    pub(crate) fn content_height(&self) -> f32 {
        (self.viewport.1.max(1.0) - self.status_bar_h() - self.menu_bar_height()).max(0.0)
    }

    pub fn focus_composer(&mut self) {
        self.picker = PickerKind::None;
        self.searching = false;
        self.search_preedit.clear();
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.focused_seam = None;
    }

    /// A press inside the composer field: close pickers and search and give the chat focus.
    pub fn click_composer_field(&mut self) {
        self.picker = PickerKind::None;
        self.searching = false;
        self.search_preedit.clear();
        self.dismiss_chat_find();
        self.set_focus(FocusArea::Chat);
    }

    /// The "N more" row of the session list: page down by `page` rows, wrapping to the top.
    pub fn page_sessions(&mut self, page: usize, max_offset: usize) {
        self.sidebar_scroll = if self.sidebar_scroll < max_offset {
            self.sidebar_scroll.saturating_add(page).min(max_offset)
        } else {
            0
        };
    }

    pub fn focus_terminal(&mut self) {
        self.picker = PickerKind::None;
        self.searching = false;
        self.search_preedit.clear();
        self.set_focus(FocusArea::Terminal);
        self.focused_seam = None;
        self.pane_focus_serial = self.pane_focus_serial.wrapping_add(1);
    }

    pub fn focus_resize_seam(&mut self, key: &str) {
        self.focused_seam = match key {
            "resize.left" => Some(FocusedSeam::Sidebar),
            "resize.right" => Some(FocusedSeam::Inspector),
            other => other.strip_prefix("resize.split.").and_then(|rest| {
                let id = rest.rsplit('.').next()?.parse::<u32>().ok()?;
                Some(FocusedSeam::Split(id))
            }),
        };
    }

    pub(super) fn resize_focused_seam(&mut self, seam: FocusedSeam, key: &KeyInput) {
        let step = 24.0_f32;
        let mut changed = false;
        match seam {
            FocusedSeam::Sidebar => {
                let next = match key {
                    KeyInput::Left => self.sidebar_width - step,
                    KeyInput::Right => self.sidebar_width + step,
                    KeyInput::Home => lumen_core::layout::LEFT_SIDEBAR_MIN,
                    KeyInput::End => lumen_core::layout::LEFT_SIDEBAR_MAX,
                    _ => self.sidebar_width,
                };
                let clamped = next.clamp(
                    lumen_core::layout::LEFT_SIDEBAR_MIN,
                    lumen_core::layout::LEFT_SIDEBAR_MAX,
                );
                if (clamped - self.sidebar_width).abs() > f32::EPSILON {
                    self.sidebar_width = clamped;
                    changed = true;
                }
            }
            FocusedSeam::Inspector => {
                let next = match key {
                    KeyInput::Left => self.inspector_width + step,
                    KeyInput::Right => self.inspector_width - step,
                    KeyInput::Home => 220.0,
                    KeyInput::End => 480.0,
                    _ => self.inspector_width,
                };
                let clamped = next.clamp(220.0, 480.0);
                if (clamped - self.inspector_width).abs() > f32::EPSILON {
                    self.inspector_width = clamped;
                    changed = true;
                }
            }
            FocusedSeam::Split(id) => {
                let Some(axis) = self.dock_geometry_abs().seam(id).map(|seam| seam.axis) else {
                    self.focused_seam = None;
                    return;
                };
                let Some(current) = self.dock().split_ratio(id) else {
                    self.focused_seam = None;
                    return;
                };
                let delta = 0.05_f32;
                let next = match (axis, key) {
                    (SplitAxis::Horizontal, KeyInput::Left) => current - delta,
                    (SplitAxis::Horizontal, KeyInput::Right) => current + delta,
                    (SplitAxis::Vertical, KeyInput::Up) => current - delta,
                    (SplitAxis::Vertical, KeyInput::Down) => current + delta,
                    (_, KeyInput::Home) => 0.15,
                    (_, KeyInput::End) => 0.85,
                    _ => current,
                };
                if self.bench.set_split_ratio(id, next) {
                    changed = true;
                }
            }
        }
        if changed {
            self.status = StatusMessage::from(match seam {
                FocusedSeam::Sidebar => crate::i18n::tr_args(
                    "state.msg.sidebar_width_px_px",
                    &[(
                        "px",
                        crate::i18n::Arg::Str(&format!("{:.0}", self.sidebar_width)),
                    )],
                ),
                FocusedSeam::Inspector => crate::i18n::tr_args(
                    "state.msg.inspector_width_px_px",
                    &[(
                        "px",
                        crate::i18n::Arg::Str(&format!("{:.0}", self.inspector_width)),
                    )],
                ),
                FocusedSeam::Split(id) => {
                    let ratio = self
                        .dock()
                        .split_ratio(id)
                        .unwrap_or_else(|| self.dock().root_ratio());
                    crate::i18n::tr_args(
                        "state.msg.split_ratio_ratio",
                        &[("ratio", crate::i18n::Arg::Str(&format!("{:.2}", ratio)))],
                    )
                }
            });
            self.save();
        }
    }

    pub(super) fn scroll_active(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        if self.page_hosted() {
            self.scroll_page(delta);
            return;
        }
        match self.center_tab() {
            CenterTab::Settings => {
                self.scroll_settings(delta);
            }
            CenterTab::Inbox => {
                self.scroll_inbox(delta);
            }
            CenterTab::Tasks => self.scroll_forge_tasks(delta),
            CenterTab::PullRequest => self.scroll_forge_pr(delta),
            _ => self.scroll_focused(delta),
        }
    }

    fn scroll_focused(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        match self.focus() {
            FocusArea::Viewer => self.scroll_viewer_wheel(delta),
            FocusArea::Files => {
                let steps = (delta.abs() / self.files_row_h()).ceil() as usize;
                let max = self.max_files_scroll();
                if delta >= 0.0 {
                    self.files_scroll =
                        self.clamp_scroll_offset(self.files_scroll.saturating_sub(steps), max);
                } else {
                    self.files_scroll =
                        self.clamp_scroll_offset(self.files_scroll.saturating_add(steps), max);
                }
            }
            FocusArea::Chat => {
                self.chat_scroll_add(delta);
            }
            FocusArea::Terminal => {}
        }
    }

    pub fn handle_scroll(&mut self, delta: f32) {
        self.note_user_input();
        self.scroll_active(delta);
    }

    pub fn set_hover(&mut self, key: Option<String>) {
        self.editor_tab_drag_over(key.as_deref());
        self.menu_pointer_over(key.as_deref());
        if let Drag::Tab(TabDrag::Moving {
            tab, group, over, ..
        }) = &mut self.drag
        {
            // The reorder target is the tab of the same pane under the pointer.
            *over = key
                .as_deref()
                .and_then(parse_dock_tab_key)
                .filter(|(target_group, target)| target_group == group && target != tab);
        }
        if self.hovered != key {
            self.hovered = key;
            self.hover_since = self.hovered.as_ref().map(|_| Instant::now());
            self.tooltip_shown = false;
            self.tooltip_pinned = false;
            self.seam_hover = self
                .hovered
                .as_ref()
                .filter(|hovered| hovered.starts_with("resize.split."))
                .map(|hovered| (hovered.clone(), Instant::now()));
            self.seam_hover_lit = false;
        }
    }

    /// True once the pointer rested on dock seam `key` for 200ms (reference gutter delay).
    #[must_use]
    pub fn seam_hot(&self, key: &str) -> bool {
        self.seam_hover_lit
            && self
                .seam_hover
                .as_ref()
                .is_some_and(|(hovered, _)| hovered == key)
    }

    /// Repaint when a hovered dock seam crosses the 200ms delay.
    pub(crate) fn sync_seam_hover(&mut self) -> bool {
        if self.seam_hover_lit {
            return false;
        }
        let Some((key, since)) = self.seam_hover.as_ref() else {
            return false;
        };
        if since.elapsed() >= Duration::from_millis(200) {
            let still = self.hovered.as_deref() == Some(key.as_str());
            if still {
                self.seam_hover_lit = true;
                return true;
            }
        }
        false
    }

    pub fn tooltip_ready(&self) -> bool {
        self.tooltip_shown
            && self
                .hover_since
                .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY)
    }

    pub(crate) fn tooltip_pending(&self) -> bool {
        self.hovered.is_some()
            && !self.tooltip_ready()
            && self
                .hover_since
                .is_some_and(|since| since.elapsed() < Duration::from_millis(500))
    }

    /// A page fills the window beside the rail: no sidebar, tab strip or inspector.
    pub fn page_fullscreen(&self) -> bool {
        self.pages.open.is_some()
    }

    /// Whether the rail is auto-hidden and not currently hovered, focused or holding a context menu.
    pub fn rail_hidden(&self) -> bool {
        if !self.feature_enabled(crate::FeatureFlag::AppRail) {
            return true;
        }
        if !self.pane_prefs().rail_auto_hide {
            return false;
        }
        let over_rail = self
            .hovered
            .as_deref()
            .is_some_and(|k| k.starts_with("rail"));
        let focus_rail = self
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|k| k.starts_with("rail"));
        let menu_rail = self
            .context_menu
            .as_ref()
            .and_then(|c| c.key.as_deref())
            .is_some_and(|k| k.starts_with("rail"));
        !(over_rail || focus_rail || menu_rail)
    }

    /// Open the inspector: its column, or the drawer when the window is too narrow for one.
    pub fn reveal_inspector(&mut self) {
        self.inspector_open = true;
        self.inspector_peek = true;
    }

    /// Whether the inspector is on screen, as a column or a drawer.
    pub fn inspector_shown(&self) -> bool {
        self.layout_widths().inspector > 0.0
    }

    pub fn layout_widths(&self) -> LayoutWidths {
        let width = self.viewport.0.max(1.0);
        if self.page_fullscreen() {
            // Full-width rail pages (Tasks): the rail stays, no sidebar. The checks panel keeps
            // its explicit inspector column when open. Settings has its own navigation and takes
            // the rail's place too; closing it brings the rail back.
            let rail = if self.rail_hidden() || self.settings_fullscreen() {
                0.0
            } else {
                lumen_core::layout::RAIL_W
            };
            let inspector = if self.forge.checks.open && width >= 760.0 {
                self.inspector_width
                    .clamp(220.0, 480.0)
                    .min((width - rail - 320.0).max(0.0))
            } else {
                0.0
            };
            return LayoutWidths {
                rail,
                sidebar: 0.0,
                inspector,
                main: (width - rail - inspector).max(0.0),
                inspector_overlay: false,
            };
        }
        let rail = if self.rail_hidden() {
            0.0
        } else {
            lumen_core::layout::RAIL_W
        };
        // Below this width the sidebar would leave the chat too little room, so it folds away
        // until the user asks for it.
        let wanted = self.sidebar_open && (width >= SIDEBAR_AUTO_COLLAPSE_W || self.sidebar_peek);
        let sidebar = if wanted && width >= rail + NARROW_SIDEBAR_MIN + NARROW_MAIN_MIN {
            // Narrow windows give the main card its 320 px minimum first: the sidebar yields
            // down to a compact rail-like column instead of pushing the card off-screen. Below
            // that floor the sidebar hides so the centre pane keeps NARROW_MAIN_MIN.
            let requested = self.sidebar_width.clamp(
                lumen_core::layout::LEFT_SIDEBAR_MIN,
                lumen_core::layout::LEFT_SIDEBAR_MAX,
            );
            let room = (width - rail - MAIN_MIN_W).max(NARROW_SIDEBAR_MIN);
            requested.min(room)
        } else {
            0.0
        };
        let available_after_rail = (width - rail - sidebar).max(0.0);
        // Widening is the old viewer's affordance: with files in the centre the inspector keeps
        // its own width.
        let wide = self.inspector_wide && !self.editor_in_centre();
        let mut inspector = if self.inspector_open && width >= INSPECTOR_COLUMN_MIN_W {
            if wide {
                // Widen: everything the rail, the sidebar and a 320 px chat column leave over.
                (available_after_rail - WIDE_INSPECTOR_MAIN_MIN).max(WIDE_INSPECTOR_MIN)
            } else {
                self.inspector_width.clamp(220.0, 480.0)
            }
        } else {
            0.0
        };
        if inspector > 0.0 {
            let main_min = if wide { WIDE_INSPECTOR_MAIN_MIN } else { 340.0 };
            let max_inspector = (available_after_rail - main_min).max(0.0);
            inspector = inspector.min(max_inspector);
            if max_inspector < 200.0 {
                inspector = 0.0;
            }
        }
        let main = (width - rail - sidebar - inspector).max(0.0);
        // Below the column breakpoint the panel is a drawer over the main pane, opened on demand.
        let overlay = width < INSPECTOR_COLUMN_MIN_W && self.inspector_open && self.inspector_peek;
        if overlay {
            inspector = self
                .inspector_width
                .clamp(220.0, 480.0)
                .min((width - rail - INSPECTOR_DRAWER_GAP).max(0.0));
        }
        LayoutWidths {
            rail,
            sidebar,
            inspector,
            main: if overlay {
                (width - rail - sidebar).max(0.0)
            } else {
                main
            },
            inspector_overlay: overlay,
        }
    }

    pub fn jump_latest(&mut self) {
        self.scroll_up = 0.0;
        self.chat_scroll_extra.set(0.0);
        self.mark_chat_at_bottom();
    }

    /// Row height of the inspector file tree at the current density.
    pub fn files_row_h(&self) -> f32 {
        if self.settings_ui.prefs.is_compact() {
            lumen_core::layout::FILES_ROW_H_COMPACT
        } else {
            lumen_core::layout::FILES_ROW_H
        }
    }

    pub(super) fn max_files_scroll(&self) -> usize {
        let content_h = self.content_height();
        let body_h = (content_h - 70.0).max(0.0);
        let view_h = (body_h - 16.0).max(0.0);
        let visible = ((view_h / self.files_row_h()).floor() as usize).max(1);
        self.file_rows().len().saturating_sub(visible)
    }

    /// Moves a row-offset scroll by `delta` pixels in `step`-pixel rows, within `0..=max`.
    pub(super) fn step_offset(current: usize, delta: f32, step: f32, max: usize) -> usize {
        let steps = (delta.abs() / step).ceil() as usize;
        let next = if delta >= 0.0 {
            current.saturating_sub(steps)
        } else {
            current.saturating_add(steps)
        };
        next.min(max)
    }

    pub(super) fn scroll_settings(&mut self, delta: f32) {
        if self.settings_nav_hovered() {
            self.scroll_settings_nav(delta);
            return;
        }
        if delta.is_finite() {
            let max = self.max_settings_scroll();
            self.settings_scroll = (self.settings_scroll - delta).clamp(0.0, max);
        }
    }

    pub(super) fn scroll_inbox(&mut self, delta: f32) {
        if delta.is_finite() {
            let max = self.max_inbox_scroll();
            self.inbox_scroll = Self::step_offset(
                self.inbox_scroll,
                delta,
                lumen_core::layout::INBOX_SCROLL_STEP,
                max,
            );
        }
    }

    pub(super) fn scroll_sidebar(&mut self, delta: f32) {
        if delta.is_finite() {
            let max = self.max_sidebar_scroll();
            self.sidebar_scroll = Self::step_offset(self.sidebar_scroll, delta, 34.0, max);
        }
    }

    pub(super) fn clamp_scroll_offset(&self, offset: usize, max: usize) -> usize {
        offset.min(max)
    }

    pub(super) fn chat_scroll_add(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        let base = self.scroll_up + self.chat_scroll_extra.get();
        self.chat_scroll_extra.set(0.0);
        let max = self.max_chat_scroll();
        self.scroll_up = (base + delta).clamp(0.0, max);
        if self.scroll_up <= 0.5 {
            self.mark_chat_at_bottom();
        } else {
            self.mark_chat_scrolled_away();
        }
    }

    /// Where the transcript is scrolled to right now, as a distance from the bottom: `scroll_up`
    /// plus the compensation `anchored_chat_scroll` keeps. Read-only; the view uses it to decide
    /// which messages need exact heights before it knows the transcript's total.
    pub fn chat_scroll_peek(&self, session_id: &str) -> f32 {
        let extra = self.chat_scroll_extra.get();
        if self.scroll_up <= 0.5 && extra <= 0.5 {
            return 0.0;
        }
        if *self.transcript_last_session.borrow() != session_id {
            return (self.scroll_up + extra).max(0.0);
        }
        (self.scroll_up + extra).max(0.0)
    }

    /// `anchored_chat_scroll` for a view that tracks the first visible row itself (a transcript
    /// with estimated heights): the caller says how far from the bottom the transcript must be
    /// scrolled for that row to stay put. The total and the offset are recorded like
    /// `anchored_chat_scroll` does, so wheel scrolling clamps against the same extent. A
    /// transcript pinned to the bottom stays there.
    pub fn pin_chat_scroll(&self, session_id: &str, total: f32, view_h: f32, scroll: f32) -> f32 {
        let max_scroll = (total - view_h).max(0.0);
        let pinned = self.scroll_up <= 0.5 && self.chat_scroll_extra.get() <= 0.5;
        let scroll = if pinned {
            self.scroll_up.min(max_scroll)
        } else {
            scroll.clamp(0.0, max_scroll)
        };
        self.chat_scroll_extra
            .set(if pinned { 0.0 } else { scroll - self.scroll_up });
        self.transcript_last_total.set(total);
        self.transcript_last_view.set(view_h);
        session_id.clone_into(&mut self.transcript_last_session.borrow_mut());
        scroll
    }

    pub fn anchored_chat_scroll(&self, session_id: &str, total: f32, view_h: f32) -> f32 {
        let max_scroll = (total - view_h).max(0.0);
        let same_session = *self.transcript_last_session.borrow() == session_id;
        let previous_total = self.transcript_last_total.get();
        let previous_view = self.transcript_last_view.get();
        let mut extra = self.chat_scroll_extra.get();
        if !same_session || (self.scroll_up <= 0.5 && extra <= 0.5) {
            extra = 0.0;
        } else if previous_view > 0.0 && total > previous_total {
            extra += total - previous_total;
        }
        extra = extra.min(max_scroll);
        self.chat_scroll_extra.set(extra);
        self.transcript_last_total.set(total);
        self.transcript_last_view.set(view_h);
        session_id.clone_into(&mut self.transcript_last_session.borrow_mut());
        (self.scroll_up + extra).min(max_scroll)
    }

    pub(super) fn reset_layout(&mut self) {
        self.sidebar_width = default_sidebar_width();
        self.inspector_width = default_inspector_width();
        self.bench.set_root_ratio(default_split_ratio());
        self.save();
    }
}

#[cfg(test)]
mod layout_invariants_tests {
    use super::*;

    #[test]
    fn a_narrow_window_opens_the_inspector_as_a_drawer() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-layout", "drawer").canonical();
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.viewport = (800.0, 600.0);
        assert!(!state.inspector_shown(), "closed until asked for");
        let main = state.layout_widths().main;
        state.toggle_inspector();
        let widths = state.layout_widths();
        assert!(widths.inspector_overlay && widths.inspector > 0.0);
        assert_eq!(widths.main, main, "a drawer takes no width from the chat");
        state.toggle_inspector();
        assert!(!state.inspector_shown());
        state.toggle_source_control();
        assert!(state.inspector_shown(), "Source Control opens the drawer");
        state.viewport = (1512.0, 948.0);
        assert!(!state.layout_widths().inspector_overlay);
    }

    #[test]
    fn narrow_windows_keep_the_centre_pane_minimum_and_sum_to_the_viewport() {
        let dir = std::env::temp_dir().join(format!(
            "lumen-layout-invariant-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let mut state = State::new_with_data_dir(dir.clone());
        state.inspector_open = true;
        for width in [160.0_f32, 260.0, 320.0, 480.0, 700.0, 960.0, 1040.0, 1512.0] {
            state.handle_resize(width, 800.0);
            for open in [false, true] {
                state.sidebar_open = open;
                let lw = state.layout_widths();
                for part in [lw.rail, lw.sidebar, lw.inspector, lw.main] {
                    assert!(part.is_finite() && part >= 0.0, "{width} {lw:?}");
                }
                assert!(
                    (lw.rail + lw.sidebar + lw.inspector + lw.main - width).abs() <= 0.51,
                    "{width} {lw:?}"
                );
                if width >= lw.rail {
                    let floor = NARROW_MAIN_MIN.min(width - lw.rail);
                    assert!(
                        lw.main >= floor - 0.01,
                        "{width} sidebar={open}: main {} < {floor} ({lw:?})",
                        lw.main
                    );
                }
                if lw.inspector > 0.0 {
                    assert!(width >= 1040.0 || state.page_fullscreen());
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
