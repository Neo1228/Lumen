//! The composer's text field: geometry shared with the view, pointer-to-caret mapping, scrolling
//! and the key handling that sits on top of [`lumen_core::textfield::TextField`]. The caret blinks
//! in the runtime (`El::blink`), not here: a flip never reaches the state.
//!
//! `State::composer.draft`/`State::composer.cursor` stay the text and caret of record (chat, palette and session code
//! read and write them directly); the field is lent them for each edit (`edit_draft`) and carries
//! the selection anchor, undo stack and sticky column between edits.
//!
//! Geometry: at least 48 px high; it grows with the text to half of the pane less 100 px (8 to 20
//! lines) but never past 60% of the pane less 100 px. 14 px text on a 20 px line, 8 px at the sides
//! and 4 px above and below; recall on the visual edge.

use std::time::{Duration, Instant};

use lumen_core::session::RoleKind;
use lumen_core::textfield::wrap::{Layout, layout};
use lumen_core::textfield::{Recall, TextField};

use crate::State;
use crate::types::{CenterTab, FocusArea, PickerKind};

pub(crate) mod field;
mod geometry;
mod keys;
mod pointer;

/// Composer text size in px (the view's `FS_BODY`).
pub const COMPOSER_FONT_PX: f32 = 13.0;
/// Height of one text line.
pub const COMPOSER_LINE_H: f32 = 20.0;
/// Minimum field height.
pub(crate) const FIELD_MIN_H: f32 = 48.0;
/// Vertical padding inside the field; text rows start this far below its top.
pub const FIELD_PAD_Y: f32 = 4.0;
/// Card left edge to the text origin: border 1, card padding 6, editor padding 8.
pub const TEXT_INSET_X: f32 = 15.0;
/// Space right of the text, the same three layers.
pub(crate) const TEXT_INSET_RIGHT: f32 = 15.0;
/// Usage-limit banner on top of the card: 34 px row plus its 1 px rule.
pub const USAGE_BANNER_H: f32 = 35.0;
/// Card chrome around the field: 7 top + 2 gap + 32 controls + 7 bottom.
pub(crate) const CARD_CHROME_H: f32 = 48.0;
/// Row chrome around the card: 8 top + 16 bottom.
pub(crate) const ROW_CHROME_H: f32 = 24.0;
/// Gap above the footer chips: 4 px.
pub const COMPOSER_FOOTER_MT: f32 = 2.0;
/// Height of one footer chip row: 22 px.
pub const COMPOSER_FOOTER_CHIP_H: f32 = 24.0;
/// Footer under the card (host, branch, path): 4 + 22.
pub const COMPOSER_FOOTER_H: f32 = COMPOSER_FOOTER_MT + COMPOSER_FOOTER_CHIP_H;
/// Row top to the card top.
pub(crate) const ROW_PAD_TOP: f32 = 8.0;
/// Card top to the field top.
pub(crate) const CARD_PAD_TOP: f32 = 7.0;
/// Maximum gap between clicks of one multi-click.
const MULTI_CLICK: Duration = Duration::from_millis(450);

/// Width of the chat lane inside a pane: capped so that lines stay readable, with a gutter on both
/// sides.
pub fn chat_lane_width(pane_w: f32) -> f32 {
    let gutter = if pane_w >= 640.0 { 16.0 } else { 12.0 };
    (pane_w - gutter * 2.0).clamp(120.0, lumen_core::layout::CHAT_MAX_WIDTH)
}

/// Maximum field height for a pane of height `pane_h` (`cqh` is the pane height).
pub(crate) fn field_max_h(pane_h: f32) -> f32 {
    let docked =
        (0.5 * pane_h - 100.0).clamp(8.0 * COMPOSER_LINE_H + 8.0, 20.0 * COMPOSER_LINE_H + 8.0);
    docked.min((0.6 * pane_h - 100.0).max(FIELD_MIN_H))
}

/// Advance width of `text` in the composer font. The one measure for paint and hit-testing.
pub fn composer_measure(text: &str) -> f32 {
    lumen_input::measure_text(text, COMPOSER_FONT_PX, false, false)
}

/// Wrapped lines of the composer text and the heights derived from them.
#[derive(Clone, Debug)]
pub struct ComposerGeometry {
    /// Text drawn: the draft with the IME preedit spliced in at the caret.
    pub display: String,
    pub layout: Layout,
    pub text_w: f32,
    pub field_h: f32,
    pub content_h: f32,
    /// Height of the staged image chip row above the field (0 when no images are staged).
    pub chips_h: f32,
    /// Height of the usage-limit banner on top of the card (0 when none shows).
    pub banner_h: f32,
}

impl ComposerGeometry {
    /// Lay out `display` for a chat lane `lane_w` wide inside a pane `pane_h` tall.
    pub fn new(display: String, lane_w: f32, pane_h: f32) -> Self {
        let text_w = (lane_w - TEXT_INSET_X - TEXT_INSET_RIGHT).max(40.0);
        let layout = layout(&display, text_w, &composer_measure);
        let content_h = layout.lines.len() as f32 * COMPOSER_LINE_H;
        let field_h = (content_h + 2.0 * FIELD_PAD_Y)
            .clamp(FIELD_MIN_H, field_max_h(pane_h).max(FIELD_MIN_H));
        Self {
            display,
            layout,
            text_w,
            field_h,
            content_h,
            chips_h: 0.0,
            banner_h: 0.0,
        }
    }

    /// Reserve a chip row above the field.
    pub fn with_chips(mut self, chips_h: f32) -> Self {
        self.chips_h = chips_h.max(0.0);
        self
    }

    /// Reserve the usage-limit banner on top of the card.
    pub fn with_banner(mut self, banner_h: f32) -> Self {
        self.banner_h = banner_h.max(0.0);
        self
    }

    /// Height of the whole composer row (card plus its padding).
    pub fn row_h(&self) -> f32 {
        self.field_h
            + self.chips_h
            + self.banner_h
            + CARD_CHROME_H
            + ROW_CHROME_H
            + COMPOSER_FOOTER_H
    }

    /// Height of the card.
    pub fn card_h(&self) -> f32 {
        self.field_h + self.chips_h + self.banner_h + CARD_CHROME_H
    }

    /// Visible text height inside the field.
    pub fn viewport_h(&self) -> f32 {
        self.field_h - 2.0 * FIELD_PAD_Y
    }

    /// Largest scroll offset (0 when everything fits).
    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.viewport_h()).max(0.0)
    }

    /// Scroll offset that keeps the caret line visible, starting from `scroll`.
    pub fn scroll_to_caret(&self, scroll: f32, caret: usize) -> f32 {
        let line = self.layout.line_of(caret) as f32;
        let top = line * COMPOSER_LINE_H;
        let bottom = top + COMPOSER_LINE_H;
        let mut scroll = scroll.clamp(0.0, self.max_scroll());
        if top < scroll {
            scroll = top;
        } else if bottom > scroll + self.viewport_h() {
            scroll = bottom - self.viewport_h();
        }
        scroll.clamp(0.0, self.max_scroll())
    }
}

/// What the view paints for the composer field.
#[derive(Clone, Debug)]
pub struct ComposerPaint {
    pub geometry: ComposerGeometry,
    /// Selected byte range of `geometry.display`.
    pub selection: Option<std::ops::Range<usize>>,
    /// Byte range of the IME preedit inside `geometry.display`.
    pub preedit: Option<std::ops::Range<usize>>,
    /// Caret byte offset inside `geometry.display`.
    pub caret: usize,
    /// Caret drawn this frame (focus; the host blinks it).
    pub caret_visible: bool,
    pub scroll: f32,
}

/// Absolute position of the composer on screen.
#[derive(Clone, Copy, Debug)]
struct ComposerBox {
    text_left: f32,
    text_top: f32,
    field_bottom: f32,
    lane_w: f32,
}

/// Who receives typed text right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextTarget {
    /// A picker with a query line.
    Picker,
    /// A picker that is only a list.
    PickerList,
    Editor,
    Terminal,
    /// A text field of the Settings page.
    SettingsField,
    Composer,
}

/// Transient pointer/blink/scroll state of the text fields.
pub(crate) struct FieldAux {
    pub(crate) draft: TextField,
    pub(crate) picker: TextField,
    pub(crate) recall: Recall,
    pub(crate) goal_x: Option<f32>,
    pub(crate) scroll: f32,
    pub(crate) drag: Option<FieldDrag>,
    pub(crate) drag_field: Option<String>,
    pub(crate) drag_scm: Option<crate::ScmField>,
    /// Active minimap drag: `(press_y, scroll_at_press, content_h, view_h)`.
    pub(crate) minimap_drag: Option<(f32, f32, f32, f32)>,
    pub(crate) boxes: field::FieldBoxes,
    pub(crate) kb_focus: Option<String>,
    pub(crate) last_click: Option<(Instant, f32, f32, u8)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldDrag {
    Composer,
    Editor,
}

impl FieldAux {
    pub(crate) fn new() -> Self {
        Self {
            draft: TextField::default(),
            picker: TextField::new(lumen_core::textfield::Lines::Single).with_limit(120),
            recall: Recall::default(),
            goal_x: None,
            scroll: 0.0,
            drag: None,
            drag_field: None,
            drag_scm: None,
            minimap_drag: None,
            boxes: field::FieldBoxes::default(),
            kb_focus: None,
            last_click: None,
        }
    }

    /// Click count (1, 2, 3) of a press at `(x, y)`, cycling after a triple click.
    pub(crate) fn register_click(&mut self, x: f32, y: f32) -> u8 {
        let count = match self.last_click {
            Some((at, px, py, n))
                if at.elapsed() <= MULTI_CLICK && (px - x).hypot(py - y) <= 4.0 && n < 3 =>
            {
                n + 1
            }
            _ => 1,
        };
        self.last_click = Some((Instant::now(), x, y, count));
        count
    }
}

impl State {
    pub(crate) fn terminal_exited(&self) -> bool {
        self.terms
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| terminal.exited)
    }

    /// The composer owns arrows, Home/End, Cut and Select All (not the sidebar search, the
    /// inspector or a split pane).
    pub(crate) fn composer_has_arrows(&self) -> bool {
        self.focus() == FocusArea::Chat
            && self.center_tab() == CenterTab::Chat
            && !self.chats.searching
            && !self.chat_find_is_open()
            && !self.viewer_pane_focused()
    }

    /// A picker query changed: restart the highlight and refilter file/jump lists.
    pub(crate) fn picker_query_changed(&mut self) {
        self.palette.picker_index = 0;
        if matches!(self.palette.picker, PickerKind::Quick | PickerKind::Jump) {
            self.refresh_picker_results();
        }
    }

    // ---- who gets keys -----------------------------------------------------------------------

    pub(crate) fn text_target(&self) -> TextTarget {
        // An open context menu reads keys like a list popup, over any picker beneath it.
        if self.frame.context_menu.is_some() || self.nav_overlay_open() {
            return TextTarget::PickerList;
        }
        if self.palette.picker != PickerKind::None {
            return if matches!(
                self.palette.picker,
                PickerKind::Quick | PickerKind::Jump | PickerKind::Models | PickerKind::Commands
            ) {
                TextTarget::Picker
            } else {
                TextTarget::PickerList
            };
        }
        if self.editor_has_keys() {
            return TextTarget::Editor;
        }
        if self.terminal_input_active() {
            return TextTarget::Terminal;
        }
        if self.settings_field_active() {
            return TextTarget::SettingsField;
        }
        TextTarget::Composer
    }

    /// `AppSpec::wants_text_input`: Space, Enter, Shift+Enter and Escape must reach `on_key` as
    /// text/keys instead of activating a focused button.
    pub fn wants_text_input(&self) -> bool {
        // An open menu reads Enter and Space itself: they must not press what it covers.
        if self.frame.context_menu.is_some() || self.browser_page_focused() {
            return true;
        }
        // The quick command menu reads Enter for its list, also under the question whether to
        // delete a command: that question's buttons take Enter themselves.
        if self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.starts_with("quick.delete."))
        {
            return false;
        }
        // A focused way out of a dialog takes Enter itself, whatever field also takes text.
        if self.dialog_open()
            && self.composer.fields.kb_focus.as_deref().is_some_and(|key| {
                matches!(
                    key.rsplit('.').next(),
                    Some("cancel" | "close" | "close_x" | "dismiss")
                )
            })
        {
            return false;
        }
        // A field the automation editor draws itself types through the app's keys.
        if self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.starts_with("automation.field."))
        {
            return true;
        }
        // Confirmations have no text field: Enter and Space press their focused button.
        if self.side_confirm_open() {
            return false;
        }
        if self.scm_input_active()
            || self.search_input_active()
            || self.approval_field_focused()
            || self.orchestration_field_focused()
        {
            return true;
        }
        if self.app.onboarding.active()
            && self.app.onboarding.step() == crate::OnboardingStep::Folder
        {
            return true;
        }
        if self.nav_overlay_open() {
            let key = self.composer.fields.kb_focus.as_deref();
            return match self.nav_overlay() {
                crate::NavOverlay::QuickMenu | crate::NavOverlay::NewTab => true,
                crate::NavOverlay::NewWorkspace => !key.is_some_and(|key| {
                    key.ends_with("newws.cancel") || key.ends_with("newws.create")
                }),
                crate::NavOverlay::QuickManage => key.is_some_and(|key| {
                    key.ends_with("quick.label") || key.ends_with("quick.command")
                }),
                crate::NavOverlay::Board => !self.ws.nav.board.rows_focus,
                crate::NavOverlay::TaskGroup => key.is_none_or(|key| key.ends_with("task.message")),
                crate::NavOverlay::AddRepo => self.add_repo_focused_key().is_some(),
                // Search takes typed text while it is focused; the rest of the dialog is buttons.
                crate::NavOverlay::Cleanup => self.cleanup_searching(),
                crate::NavOverlay::SetupGuide
                | crate::NavOverlay::Ports
                | crate::NavOverlay::Usage
                | crate::NavOverlay::Caffeinate
                | crate::NavOverlay::Accounts
                | crate::NavOverlay::Attention
                | crate::NavOverlay::Resources
                | crate::NavOverlay::Ssh
                | crate::NavOverlay::None => false,
            };
        }
        match self.text_target() {
            // A popup list needs Enter and Space too: they must not press the focused button.
            TextTarget::Picker
            | TextTarget::PickerList
            | TextTarget::Editor
            | TextTarget::SettingsField
            | TextTarget::Terminal => true,
            TextTarget::Composer => {
                !self.chats.searching
                    && self.fleet.worker_sheet.is_none()
                    && matches!(self.center_tab(), CenterTab::Chat)
                    && self
                        .composer
                        .fields
                        .kb_focus
                        .as_deref()
                        .is_none_or(|key| key == "composer" || key.starts_with("composer."))
            }
        }
    }
}

impl State {
    // ---- editing primitives ------------------------------------------------------------------

    /// Run `edit` on the composer field with the draft lent to it. Marks the draft dirty and
    /// scrolls the caret into view when the text or caret changed.
    pub(crate) fn edit_draft<R>(&mut self, edit: impl FnOnce(&mut TextField) -> R) -> R {
        let mut field = std::mem::take(&mut self.composer.fields.draft);
        field.swap_in(
            std::mem::take(&mut self.composer.draft),
            self.composer.cursor,
        );
        let rev = field.revision();
        let caret = field.caret();
        self.composer.fields.goal_x = None;
        let out = edit(&mut field);
        let changed = field.revision() != rev;
        let moved = field.caret() != caret;
        let (text, caret) = field.swap_out();
        self.composer.draft = text;
        self.composer.cursor = caret;
        self.composer.fields.draft = field;
        if changed {
            self.mark_dirty();
        }
        if changed || moved {
            self.ensure_composer_caret_visible();
        }
        out
    }

    /// Same as [`Self::edit_draft`] for the picker query.
    pub(crate) fn edit_picker_query<R>(&mut self, edit: impl FnOnce(&mut TextField) -> R) -> R {
        let mut field = std::mem::take(&mut self.composer.fields.picker);
        let caret = self.palette.picker_query.len();
        field.swap_in(std::mem::take(&mut self.palette.picker_query), caret);
        let out = edit(&mut field);
        // The query is drawn with its caret at the end: keep it there.
        field.move_doc_end(false);
        let (text, _) = field.swap_out();
        self.palette.picker_query = text;
        self.composer.fields.picker = field;
        out
    }

    fn prompt_history(&self) -> Vec<String> {
        let mut prompts: Vec<String> = Vec::new();
        let Some(session) = self.active_session() else {
            return prompts;
        };
        for msg in &session.messages {
            if msg.role != RoleKind::User {
                continue;
            }
            let text = msg.text.trim();
            if text.is_empty() {
                continue;
            }
            if prompts.last().is_some_and(|last| last == text) {
                prompts.pop();
            }
            prompts.push(text.to_owned());
        }
        prompts
    }
}
