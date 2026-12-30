//! The single-line text fields of dialogs and panels: shared editing, IME preedit display and
//! pointer mapping on top of [`lumen_core::textfield::TextField`].
//!
//! The view paints these fields itself and reports the text origin and size of each focused
//! field with [`State::report_field_box`]; the pointer handlers here turn a press `x` into a
//! byte index with the same text measure the view lays out with.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use lumen_core::textfield::{TextField, boundary};
use lumen_input::KeyInput;

use crate::State;

/// Geometry of one text field's text area, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldBox {
    /// X of the text origin (where the first grapheme starts).
    pub x: f32,
    /// Y of the text line's top.
    pub y: f32,
    /// Visible text width (the window the text scrolls in).
    pub w: f32,
    /// Line height.
    pub h: f32,
    /// Font size in px.
    pub font: f32,
}

#[derive(Default)]
pub(crate) struct FieldBoxes {
    boxes: RefCell<HashMap<String, FieldBox>>,
}

impl FieldBoxes {
    fn set(&self, key: &str, boxed: FieldBox) {
        self.boxes.borrow_mut().insert(key.to_owned(), boxed);
    }

    fn get(&self, key: &str) -> Option<FieldBox> {
        let boxes = self.boxes.borrow();
        if let Some(found) = boxes.get(key) {
            return Some(*found);
        }
        // Settings fields carry the pane's key prefix; match the stable suffix.
        if key.starts_with("settings.field.") {
            return boxes
                .iter()
                .find(|(name, _)| name.ends_with(key))
                .map(|(_, found)| *found);
        }
        None
    }

    fn clear(&self) {
        self.boxes.borrow_mut().clear();
    }
}

/// What a field shows: committed text with the IME preedit spliced in at the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDisplay {
    pub text: String,
    /// Caret byte offset in `text` (after the preedit).
    pub caret: usize,
    /// Byte range of the preedit in `text`.
    pub preedit: Option<Range<usize>>,
    /// Selection byte range in `text` (none while composing).
    pub selection: Option<Range<usize>>,
}

/// Build the drawn form of `field`: committed text with the IME preedit spliced in at the caret.
/// Single-line display turns newlines into spaces so byte offsets stay aligned with the field.
#[must_use]
pub fn field_display(field: &TextField, single: bool) -> FieldDisplay {
    let text = if single {
        field.text().replace('\n', " ")
    } else {
        field.text().to_owned()
    };
    let caret = field.caret().min(field.text().len());
    if field.preedit().is_empty() {
        return FieldDisplay {
            text,
            caret,
            preedit: None,
            selection: field.selection(),
        };
    }
    let mut shown = String::with_capacity(text.len() + field.preedit().len());
    let start = caret;
    shown.push_str(text.get(..caret).unwrap_or(&text));
    shown.push_str(field.preedit());
    let end = shown.len();
    shown.push_str(text.get(caret..).unwrap_or(""));
    FieldDisplay {
        text: shown,
        caret: end,
        preedit: Some(start..end),
        selection: None,
    }
}

/// Horizontal scroll (px) of a single-line field so the caret stays in its `width` window.
/// Unfocused fields show the end of the text.
#[must_use]
pub fn line_scroll(text: &str, caret: usize, width: f32, font: f32, focused: bool) -> f32 {
    let total = measure(text, font);
    let max = (total + 2.0 - width).max(0.0);
    if !focused {
        return max;
    }
    let caret_x = measure(text.get(..caret.min(text.len())).unwrap_or(""), font);
    if caret_x + 2.0 > width {
        (caret_x + 2.0 - width).clamp(0.0, max)
    } else {
        0.0
    }
}

fn measure(text: &str, font: f32) -> f32 {
    lumen_input::measure_text(text, font, false, false)
}

/// Byte offset in `text` nearest the screen point `x` for a field drawn at `text_left` with
/// horizontal scroll `scroll`.
#[must_use]
pub fn index_at_x(text: &str, x: f32, text_left: f32, scroll: f32, font: f32) -> usize {
    let target = x - text_left + scroll;
    if target <= 0.0 {
        return 0;
    }
    let mut off = 0;
    let mut prev_x = 0.0_f32;
    loop {
        if off >= text.len() {
            return text.len();
        }
        let next = boundary::next(text, off);
        let next_x = measure(text.get(..next).unwrap_or(text), font);
        if target < (prev_x + next_x) * 0.5 {
            return off;
        }
        off = next;
        prev_x = next_x;
    }
}

/// Map a byte offset in the drawn display text back to a committed byte offset of `field`.
pub(crate) fn display_to_committed(field: &TextField, index: usize) -> usize {
    let caret = field.caret().min(field.text().len());
    let preedit = field.preedit();
    if preedit.is_empty() {
        return boundary::floor(field.text(), index);
    }
    if index <= caret {
        boundary::floor(field.text(), index)
    } else if index < caret + preedit.len() {
        caret
    } else {
        boundary::floor(field.text(), index - preedit.len())
    }
}

/// Apply the shared editing keys to `field` (text, preedit, deletion, caret, undo, select all).
/// Returns true when the key was an editing key. Enter/Tab/Escape and chords stay with the caller.
pub(crate) fn edit_field_key(field: &mut TextField, key: &KeyInput) -> bool {
    match key {
        KeyInput::Text(text) => {
            field.insert(text);
        }
        KeyInput::Preedit(text) => field.set_preedit(text),
        KeyInput::Backspace => {
            if field.preedit().is_empty() {
                field.backspace();
            } else {
                field.set_preedit("");
            }
        }
        KeyInput::Delete => {
            if field.preedit().is_empty() {
                field.delete_forward();
            } else {
                field.set_preedit("");
            }
        }
        KeyInput::Left => {
            field.set_preedit("");
            field.move_left(false)
        }
        KeyInput::Right => {
            field.set_preedit("");
            field.move_right(false)
        }
        KeyInput::Home => {
            field.set_preedit("");
            field.move_line_start(false);
        }
        KeyInput::End => {
            field.set_preedit("");
            field.move_line_end(false);
        }
        KeyInput::Up => {
            field.set_preedit("");
            field.move_up(false);
        }
        KeyInput::Down => {
            field.set_preedit("");
            field.move_down(false);
        }
        KeyInput::Undo => {
            field.undo();
        }
        KeyInput::Redo => {
            field.redo();
        }
        KeyInput::SelectAll => field.select_all(),
        _ => return false,
    }
    true
}

impl State {
    /// Record where a field's text area is drawn (the view calls this each frame).
    pub fn report_field_box(&self, key: &str, boxed: FieldBox) {
        self.composer.fields.boxes.set(key, boxed);
    }

    /// Drop the geometry of the previous frame (called at the start of the view).
    pub fn clear_field_boxes(&self) {
        self.composer.fields.boxes.clear();
    }

    /// Geometry last reported for `key`.
    pub fn field_box(&self, key: &str) -> Option<FieldBox> {
        self.composer.fields.boxes.get(key)
    }

    /// The text field named by a view key (dialogs, panels, agent catalog, settings).
    pub fn field_by_key(&self, key: &str) -> Option<&TextField> {
        if let Some((_, slug)) = key.rsplit_once("settings.field.") {
            let field = crate::SettingsField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)?;
            return self.settings_field(field);
        }
        if let Some(rest) = key.strip_prefix("agents.") {
            let (_, slug) = rest.rsplit_once(".field.")?;
            let field = crate::AgentField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)?;
            return self.agent_edit_field(field);
        }
        if let Some(field) = Self::automation_field_key(key) {
            return self.automation_editor_field(field);
        }
        if key == "skills.field.install" {
            return Some(self.skills_install_field());
        }
        if key == "plugin.field.edit" {
            return Some(&self.ext.plugin_host.edit_field);
        }
        if key == "artifacts.field.search" {
            return Some(self.artifacts_query_field());
        }
        match key {
            "newws.link" => Some(&self.ws.nav.create.link),
            "newws.name" => Some(&self.ws.nav.create.name),
            "newws.branch" => Some(&self.ws.nav.create.branch_field),
            "newws.base" => Some(&self.ws.nav.create.base),
            "newws.prompt" => Some(&self.ws.nav.create.prompt),
            "newws.queue" => Some(&self.ws.nav.create.queue),
            "task.message" => Some(&self.ws.nav.tasks.message),
            "board.prompt" => Some(&self.ws.nav.board.prompt),
            "addrepo.path" => Some(&self.ws.nav.add_repo.path),
            "addrepo.url" => Some(&self.ws.nav.add_repo.url),
            "addrepo.parent" => Some(&self.ws.nav.add_repo.parent),
            "addrepo.name" => Some(&self.ws.nav.add_repo.name),
            "quick.label" => Some(&self.ws.nav.quick.label),
            "quick.command" => Some(&self.ws.nav.quick.command),
            "onboarding.folder" => Some(&self.app.onboarding.folder),
            "scm.field.message" => Some(&self.scm.message),
            "scm.field.note" => Some(&self.scm.note),
            "scm.field.filter" => Some(&self.scm.filter),
            "search.field.query" => Some(&self.files.search_panel.query),
            "search.field.include" => Some(&self.files.search_panel.include),
            "search.field.exclude" => Some(&self.files.search_panel.exclude),
            "search.field.replace" => Some(&self.files.search_panel.replacement),
            _ => None,
        }
    }

    pub(crate) fn field_mut_by_key(&mut self, key: &str) -> Option<&mut TextField> {
        if let Some(slug) = key.rsplit_once("settings.field.").map(|(_, slug)| slug) {
            let field = crate::SettingsField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)?;
            return self.settings_field_mut(field);
        }
        if let Some(rest) = key.strip_prefix("agents.") {
            let (_, slug) = rest.rsplit_once(".field.")?;
            let field = crate::AgentField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)?;
            return self.agent_edit_field_mut(field);
        }
        if let Some(field) = Self::automation_field_key(key) {
            return self.automation_editor_field_mut(field);
        }
        if key == "skills.field.install" {
            return Some(self.skills_install_field_mut());
        }
        if key == "plugin.field.edit" {
            return Some(&mut self.ext.plugin_host.edit_field);
        }
        if key == "artifacts.field.search" {
            return Some(&mut self.pages.artifacts.query);
        }
        match key {
            "newws.link" => Some(&mut self.ws.nav.create.link),
            "newws.name" => Some(&mut self.ws.nav.create.name),
            "newws.branch" => Some(&mut self.ws.nav.create.branch_field),
            "newws.base" => Some(&mut self.ws.nav.create.base),
            "newws.prompt" => Some(&mut self.ws.nav.create.prompt),
            "newws.queue" => Some(&mut self.ws.nav.create.queue),
            "task.message" => Some(&mut self.ws.nav.tasks.message),
            "board.prompt" => Some(&mut self.ws.nav.board.prompt),
            "addrepo.path" => Some(&mut self.ws.nav.add_repo.path),
            "addrepo.url" => Some(&mut self.ws.nav.add_repo.url),
            "addrepo.parent" => Some(&mut self.ws.nav.add_repo.parent),
            "addrepo.name" => Some(&mut self.ws.nav.add_repo.name),
            "quick.label" => Some(&mut self.ws.nav.quick.label),
            "quick.command" => Some(&mut self.ws.nav.quick.command),
            "onboarding.folder" => Some(&mut self.app.onboarding.folder),
            "scm.field.message" => Some(&mut self.scm.message),
            "scm.field.note" => Some(&mut self.scm.note),
            "scm.field.filter" => Some(&mut self.scm.filter),
            "search.field.query" => Some(&mut self.files.search_panel.query),
            "search.field.include" => Some(&mut self.files.search_panel.include),
            "search.field.exclude" => Some(&mut self.files.search_panel.exclude),
            "search.field.replace" => Some(&mut self.files.search_panel.replacement),
            _ => None,
        }
    }

    /// Focus the field named by its view key and place its caret at the press.
    pub(crate) fn dialog_field_pointer_down(
        &mut self,
        key: &str,
        x: f32,
        shift: bool,
        clicks: u8,
    ) -> bool {
        // Focus may reset the buffer (agent edit) before the caret is placed.
        self.focus_field_by_key(key);
        let Some(boxed) = self.field_box(key) else {
            return false;
        };
        let single = self.field_is_single(key);
        let Some(field) = self.field_mut_by_key(key) else {
            return false;
        };
        let display = field_display(field, single);
        let scroll = line_scroll(&display.text, display.caret, boxed.w, boxed.font, true);
        let mut index = index_at_x(&display.text, x, boxed.x, scroll, boxed.font);
        if let Some(preedit) = &display.preedit
            && index > preedit.start
            && index < preedit.end
        {
            index = preedit.start;
        }
        let index = display_to_committed(field, index);
        field.set_preedit("");
        match clicks {
            2 => {
                let text = field.text();
                let start = boundary::word_left(text, boundary::next(text, index));
                let end = boundary::word_right(text, start);
                field.select(start.min(index)..end.max(index));
            }
            3 => {
                let text = field.text();
                let start = boundary::line_start(text, index);
                let end = boundary::line_end(text, index);
                field.select(start..end);
            }
            _ => field.move_to(index, shift),
        }
        self.composer.fields.drag_field = (clicks == 1).then(|| key.to_owned());
        true
    }

    /// Drag-extend the selection of the field being dragged to the pointer `x`.
    pub(crate) fn field_pointer_drag(&mut self, key: &str, x: f32) -> bool {
        let Some(boxed) = self.field_box(key) else {
            return false;
        };
        let single = self.field_is_single(key);
        let Some(field) = self.field_mut_by_key(key) else {
            return false;
        };
        let display = field_display(field, single);
        let scroll = line_scroll(&display.text, display.caret, boxed.w, boxed.font, true);
        let index = index_at_x(&display.text, x, boxed.x, scroll, boxed.font);
        let index = display_to_committed(field, index);
        let before = (field.caret(), field.anchor());
        field.move_to(index, true);
        before != (field.caret(), field.anchor())
    }

    fn field_is_single(&self, key: &str) -> bool {
        !((key.starts_with("scm.field.") && !key.ends_with("filter"))
            || key == "newws.prompt"
            || key == "automation.field.prompt")
    }

    /// Move keyboard focus to the field a view key names (part of the press).
    fn focus_field_by_key(&mut self, key: &str) {
        if let Some((_, slug)) = key.rsplit_once("settings.field.") {
            if let Some(field) = crate::SettingsField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)
            {
                self.settings_focus_field(field);
            }
            return;
        }
        if let Some(rest) = key.strip_prefix("agents.") {
            let Some((id, slug)) = rest.rsplit_once(".field.") else {
                return;
            };
            let Some(field) = crate::AgentField::ALL
                .iter()
                .copied()
                .find(|field| field.slug() == slug)
            else {
                return;
            };
            if self
                .agent_editing()
                .is_some_and(|(editing, active, _)| editing == id && active == field)
            {
                return;
            }
            self.begin_agent_edit(id, field);
            return;
        }
        if let Some(field) = Self::automation_field_key(key) {
            self.automation_editor_focus_field(field);
            return;
        }
        if key == "skills.field.install"
            || key == "artifacts.field.search"
            || key == "plugin.field.edit"
        {
            return;
        }
        match key {
            "newws.link" => self.new_workspace_focus(crate::CreateField::Link),
            "newws.name" => self.new_workspace_focus(crate::CreateField::Name),
            "newws.branch" => self.new_workspace_focus(crate::CreateField::Branch),
            "newws.base" => self.new_workspace_focus(crate::CreateField::Base),
            "newws.prompt" => self.new_workspace_focus(crate::CreateField::Prompt),
            "newws.queue" => self.new_workspace_focus(crate::CreateField::Queue),
            "task.message" => {}
            "board.prompt" => self.board_focus_rows(false),
            "addrepo.path" => self.add_repo_focus(crate::AddRepoField::Path),
            "addrepo.url" => self.add_repo_focus(crate::AddRepoField::Url),
            "addrepo.parent" => self.add_repo_focus(crate::AddRepoField::Parent),
            "addrepo.name" => self.add_repo_focus(crate::AddRepoField::Name),
            "quick.label" => self.quick_manage_focus(crate::QuickField::Label),
            "quick.command" => self.quick_manage_focus(crate::QuickField::Command),
            "onboarding.folder" => {}
            "scm.field.message" => self.scm_focus_field(crate::ScmField::Message),
            "scm.field.note" => self.scm_focus_field(crate::ScmField::Note),
            "scm.field.filter" => self.scm_focus_field(crate::ScmField::Filter),
            "search.field.query" => self.search_focus_field(crate::SearchField::Query),
            "search.field.include" => self.search_focus_field(crate::SearchField::Include),
            "search.field.exclude" => self.search_focus_field(crate::SearchField::Exclude),
            "search.field.replace" => self.search_focus_field(crate::SearchField::Replace),
            _ => {}
        }
    }

    /// Caret rectangle of the focused dialog field, for the IME candidate window.
    pub fn focused_field_caret_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let key = self.focused_field_key()?;
        let boxed = self.field_box(&key)?;
        let single = self.field_is_single(&key);
        let field = self.field_by_key(&key)?;
        let display = field_display(field, single);
        let scroll = line_scroll(&display.text, display.caret, boxed.w, boxed.font, true);
        let x =
            boxed.x + measure(display.text.get(..display.caret).unwrap_or(""), boxed.font) - scroll;
        Some((x, boxed.y, 1.5, boxed.h))
    }

    /// View key of the text field that currently takes keys, when it paints its own text.
    pub(crate) fn focused_field_key(&self) -> Option<String> {
        if self.pages.open == Some(crate::PageKind::Automations)
            && let Some(draft) = self.pages.automations.editor.as_ref()
        {
            return Some(format!("automation.field.{}", draft.field.slug()));
        }
        if self.pages.open == Some(crate::PageKind::Skills) && self.pages.skills.install_open {
            return Some("skills.field.install".to_owned());
        }
        if self.pages.open == Some(crate::PageKind::Artifacts) {
            return Some("artifacts.field.search".to_owned());
        }
        if self.app.onboarding.active()
            && self.app.onboarding.step() == crate::OnboardingStep::Folder
        {
            return Some("onboarding.folder".to_owned());
        }
        if self.ws.nav.overlay == crate::NavOverlay::NewWorkspace {
            return Some(
                match self.ws.nav.create.focus {
                    crate::CreateField::Link => "newws.link",
                    crate::CreateField::Name => "newws.name",
                    crate::CreateField::Branch => "newws.branch",
                    crate::CreateField::Base => "newws.base",
                    crate::CreateField::Prompt => "newws.prompt",
                    crate::CreateField::Queue => "newws.queue",
                    _ => return None,
                }
                .to_owned(),
            );
        }
        if self.ws.nav.overlay == crate::NavOverlay::AddRepo {
            return self.add_repo_focused_key().map(str::to_owned);
        }
        if self.ws.nav.overlay == crate::NavOverlay::TaskGroup {
            return Some("task.message".to_owned());
        }
        if self.ws.nav.overlay == crate::NavOverlay::Board {
            if !self.ws.nav.board.rows_focus {
                return Some("board.prompt".to_owned());
            }
            return None;
        }
        if self.ws.nav.overlay == crate::NavOverlay::QuickManage {
            return Some(
                match self.ws.nav.quick.focus {
                    crate::QuickField::Label => "quick.label",
                    crate::QuickField::Command => "quick.command",
                    _ => return None,
                }
                .to_owned(),
            );
        }
        if let Some((id, field, _)) = self.agent_editing() {
            return Some(format!("agents.{id}.field.{}", field.slug()));
        }
        if let Some(field) = self.scm_field_focused() {
            return Some(field.key().to_owned());
        }
        if let Some(field) = self.search_field_focused() {
            return Some(field.key().to_owned());
        }
        if self.settings_field_active()
            && let Some(field) = self.settings_ui().focus()
        {
            return Some(format!("settings.field.{}", field.slug()));
        }
        None
    }
}
