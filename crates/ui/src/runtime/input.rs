//! Text inputs ([`crate::El::text_input`]): editing state by key, keyboard,
//! IME, clipboard, pointer selection and text drag-and-drop.

use std::collections::HashMap;
use std::ops::Range;

use lumen_input::{Chord, ChordKey, ChordMods, ImeEvent, KeyInput};
use unicode_segmentation::UnicodeSegmentation;

use crate::el::{El, HandlerKind, NodeKind, TextHandler};
use crate::geometry::Rect;
use crate::layout::FieldRender;
use crate::runtime::Runtime;
use crate::runtime::build::find_node;
use crate::scene::InputRegion;
use crate::text_field::{Motion, TextField};

/// A press must move this far before it starts dragging selected text.
const DRAG_SLOP: f32 = 4.0;

/// Runtime state of one text input.
pub(super) struct FieldState {
    pub(super) field: TextField,
    pub(super) scroll_x: f32,
    /// The value the view returned last time: the app's value is taken over
    /// only when the view returns a different one.
    view_value: String,
    /// Commit that last saw this input in the view; older fields are dropped.
    generation: u64,
}

pub(super) enum InputDrag {
    Select(String),
    Text {
        key: String,
        range: Range<usize>,
        from: (f32, f32),
        moved: bool,
    },
}

/// Create or update the editing state of one committed `El::text_input`.
pub(super) fn sync_field(fields: &mut HashMap<String, FieldState>, el: &El, generation: u64) {
    let (NodeKind::Input(spec), Some(key)) = (&el.kind, el.key.as_deref()) else {
        return;
    };
    match fields.get_mut(key) {
        Some(state) => {
            state.generation = generation;
            if state.view_value != spec.value {
                state.view_value.clone_from(&spec.value);
                // The app mirrored the edit (equal) or changed the
                // value itself (different): only the latter resets.
                if state.field.text() != spec.value {
                    state.field.set_text(&spec.value);
                }
            }
        }
        None => {
            fields.insert(
                key.to_owned(),
                FieldState {
                    field: TextField::new(&spec.value),
                    scroll_x: 0.0,
                    view_value: spec.value.clone(),
                    generation,
                },
            );
        }
    }
}

impl<S: 'static> Runtime<S> {
    /// Editing state as the layout needs it.
    pub(super) fn field_render<'a>(
        fields: &'a HashMap<String, FieldState>,
        focus: Option<&str>,
        drop_caret: Option<&(String, usize)>,
        key: &str,
    ) -> Option<FieldRender<'a>> {
        let state = fields.get(key)?;
        Some(FieldRender {
            field: &state.field,
            scroll_x: state.scroll_x,
            focused: focus == Some(key),
            drop_caret: drop_caret
                .filter(|(k, _)| k == key)
                .map(|(_, offset)| *offset),
        })
    }

    /// Drop the fields the committed view no longer contains.
    pub(super) fn sweep_fields(&mut self, generation: u64) {
        self.fields
            .retain(|_, state| state.generation == generation);
        if self.input_drag.is_some() && self.fields.is_empty() {
            self.input_drag = None;
        }
    }

    /// Remember the scroll the layout settled on.
    pub(super) fn sync_input_scroll(&mut self) {
        for region in &self.scene.inputs {
            if let Some(state) = region.key.as_deref().and_then(|k| self.fields.get_mut(k)) {
                state.scroll_x = region.scroll_x;
            }
        }
    }

    /// Key of the focused text input.
    pub fn focused_input(&self) -> Option<&str> {
        let key = self.focus_key.as_deref()?;
        (self.fields.contains_key(key) && self.hit_in_active_layer_pub(key)).then_some(key)
    }

    fn hit_in_active_layer_pub(&self, key: &str) -> bool {
        self.scene
            .hits
            .iter()
            .any(|hit| hit.layer == self.active_layer && hit.key.as_deref() == Some(key))
    }

    /// Current text of the input `key`.
    pub fn text_value(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(|state| state.field.text())
    }

    /// `(anchor, caret)` byte offsets of the input `key`.
    pub fn text_selection(&self, key: &str) -> Option<(usize, usize)> {
        self.fields
            .get(key)
            .map(|state| (state.field.anchor(), state.field.caret()))
    }

    /// The IME composition shown in the input `key`.
    pub fn text_preedit(&self, key: &str) -> Option<&str> {
        self.fields
            .get(key)?
            .field
            .preedit()
            .map(|pre| pre.text.as_str())
    }

    /// Replace the text of the input `key` from outside (no `on_input` call).
    pub fn set_text_value(&mut self, key: &str, value: &str) -> bool {
        let Some(state) = self.fields.get_mut(key) else {
            return false;
        };
        state.field.set_text(value);
        self.blink.restart = true;
        self.dirty = true;
        true
    }

    /// Replace the value of the input `key` on behalf of assistive technology
    /// (the accessibility `SetValue` action): the app's `on_input` runs.
    pub fn access_set_value(&mut self, key: &str, value: &str) -> bool {
        if !self.fields.contains_key(key) {
            return false;
        }
        self.edit_key(key, |f| {
            let changed = f.text() != value;
            if changed {
                f.set_text(value);
            }
            changed
        });
        true
    }

    /// Select `anchor..focus` (byte offsets) in the input `key` on behalf of
    /// assistive technology (`SetTextSelection`).
    pub fn access_set_selection(&mut self, key: &str, anchor: usize, focus: usize) -> bool {
        if !self.fields.contains_key(key) {
            return false;
        }
        self.focus_key = Some(key.to_owned());
        self.edit_key(key, |f| {
            f.place_caret(anchor, false);
            f.place_caret(focus, true);
            false
        });
        true
    }

    /// Where the platform's candidate window should anchor: the caret of the
    /// focused text input.
    pub fn ime_cursor_area(&self) -> Option<Rect> {
        let key = self.focused_input()?;
        self.scene
            .inputs
            .iter()
            .rev()
            .find(|region| region.key.as_deref() == Some(key))
            .map(|region| region.caret)
    }

    /// Run an edit on the focused input. `f` returns whether the *text*
    /// changed (selection and caret moves are always shown).
    fn edit(&mut self, f: impl FnOnce(&mut TextField) -> bool) -> bool {
        let Some(key) = self.focused_input().map(str::to_owned) else {
            return false;
        };
        self.edit_key(&key, f);
        true
    }

    fn edit_key(&mut self, key: &str, f: impl FnOnce(&mut TextField) -> bool) {
        let Some(state) = self.fields.get_mut(key) else {
            return;
        };
        let changed = f(&mut state.field);
        self.blink.restart = true;
        self.dirty = true;
        if changed {
            self.fire_text_handler(HandlerKind::Input, key);
        }
    }

    fn fire_text_handler(&mut self, kind: HandlerKind, key: &str) {
        let Some(value) = self.fields.get(key).map(|s| s.field.text().to_owned()) else {
            return;
        };
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node) = find_node(tree, key) else {
            return;
        };
        for handler in node.handlers.iter().filter(|h| h.kind == kind) {
            if let Some(callback) = handler.func.downcast_ref::<TextHandler<S>>() {
                callback(&mut self.state, &value);
            }
        }
    }

    fn composing(&self) -> bool {
        self.focused_input()
            .and_then(|key| self.fields.get(key))
            .is_some_and(|state| state.field.preedit().is_some())
    }

    /// Offer a plain key to the focused text input. `true` = consumed.
    pub fn input_key(&mut self, key: &KeyInput) -> bool {
        if self.focused_input().is_none() {
            return false;
        }
        // While the IME composes it owns the editing keys; they must neither
        // edit the committed text behind the composition nor reach the app.
        if self.composing()
            && matches!(
                key,
                KeyInput::Backspace
                    | KeyInput::Delete
                    | KeyInput::Left
                    | KeyInput::Right
                    | KeyInput::Home
                    | KeyInput::End
                    | KeyInput::Up
                    | KeyInput::Down
            )
        {
            return true;
        }
        match key {
            KeyInput::Text(text) => self.edit(|f| f.insert(text)),
            KeyInput::Backspace => self.edit(|f| f.backspace(false)),
            KeyInput::Delete => self.edit(|f| f.delete(false)),
            KeyInput::Left => self.edit(|f| {
                f.move_caret(Motion::Left, false);
                false
            }),
            KeyInput::Right => self.edit(|f| {
                f.move_caret(Motion::Right, false);
                false
            }),
            KeyInput::Home => self.edit(|f| {
                f.move_caret(Motion::Home, false);
                false
            }),
            KeyInput::End => self.edit(|f| {
                f.move_caret(Motion::End, false);
                false
            }),
            KeyInput::SelectAll => self.edit(|f| {
                f.select_all();
                false
            }),
            KeyInput::Undo => self.edit(TextField::undo),
            KeyInput::Redo => self.edit(TextField::redo),
            KeyInput::Copy => self.edit(|f| {
                if let Some(text) = f.selected_text() {
                    lumen_input::set_clipboard(text);
                }
                false
            }),
            KeyInput::Cut => self.edit(|f| match f.cut() {
                Some(text) => {
                    lumen_input::set_clipboard(&text);
                    true
                }
                None => false,
            }),
            KeyInput::Paste => match lumen_input::clipboard_text() {
                Some(text) => self.edit(|f| f.insert(&text)),
                None => true,
            },
            KeyInput::Enter => {
                if let Some(key) = self.focused_input().map(str::to_owned) {
                    self.fire_text_handler(HandlerKind::Submit, &key);
                    self.dirty = true;
                }
                true
            }
            // Newline (Shift+Enter) would break the line; the field swallows it.
            KeyInput::Newline => true,
            _ => false,
        }
    }

    /// Offer a modified key to the focused text input (word/line motions,
    /// selection with Shift, word/line deletion). `true` = consumed.
    pub fn input_chord(&mut self, chord: Chord) -> bool {
        self.input_chord_for(chord, cfg!(target_os = "macos"))
    }

    pub(crate) fn input_chord_for(&mut self, chord: Chord, mac: bool) -> bool {
        if self.focused_input().is_none() {
            return false;
        }
        let ChordMods { shift, alt, cmd } = chord.mods;
        // macOS: Option = word, Command = line. Elsewhere Control (= `cmd`) = word.
        let (word, line) = if mac { (alt, cmd) } else { (cmd, false) };
        let motion = match chord.key {
            ChordKey::Left if line => Some(Motion::Home),
            ChordKey::Right if line => Some(Motion::End),
            ChordKey::Left if word => Some(Motion::WordLeft),
            ChordKey::Right if word => Some(Motion::WordRight),
            ChordKey::Left => Some(Motion::Left),
            ChordKey::Right => Some(Motion::Right),
            ChordKey::Home => Some(Motion::Home),
            ChordKey::End => Some(Motion::End),
            _ => None,
        };
        if self.composing() {
            return motion.is_some() || matches!(chord.key, ChordKey::Backspace | ChordKey::Delete);
        }
        if let Some(motion) = motion {
            return self.edit(|f| {
                f.move_caret(motion, shift);
                false
            });
        }
        match chord.key {
            ChordKey::Backspace if line => self.edit(|f| f.delete_to_edge(false)),
            ChordKey::Backspace => self.edit(|f| f.backspace(word)),
            ChordKey::Delete if line => self.edit(|f| f.delete_to_edge(true)),
            ChordKey::Delete => self.edit(|f| f.delete(word)),
            _ => false,
        }
    }

    /// Feed an input-method event to the focused text input. `true` = consumed.
    pub fn input_ime(&mut self, event: &ImeEvent) -> bool {
        match event {
            ImeEvent::Preedit { text, cursor } => self.edit(|f| f.set_preedit(text, *cursor)),
            ImeEvent::Commit(text) => self.edit(|f| f.commit(text)),
            ImeEvent::Clear => {
                let had = self.composing();
                self.edit(|f| {
                    f.clear_preedit();
                    false
                }) && had
            }
        }
    }

    /// The text input under `(x, y)` and its region.
    fn input_at(&self, x: f32, y: f32) -> Option<(&str, &InputRegion)> {
        let key = self.interactive_hit_at(x, y)?.key.as_deref()?;
        self.fields.get(key)?;
        let region = self
            .scene
            .inputs
            .iter()
            .rev()
            .find(|region| region.key.as_deref() == Some(key))?;
        Some((key, region))
    }

    /// Byte offset in the committed text of `key` nearest to pointer `x`.
    fn offset_at(&self, key: &str, region: &InputRegion, x: f32) -> usize {
        let Some(state) = self.fields.get(key) else {
            return 0;
        };
        let text = state.field.text();
        let local = x - region.rect.x + region.scroll_x;
        let width = |end: usize| {
            lumen_input::measure_text(&text[..end], region.size, region.mono, region.bold)
        };
        let ends: Vec<usize> = std::iter::once(0)
            .chain(text.grapheme_indices(true).map(|(at, g)| at + g.len()))
            .collect();
        // First boundary whose width reaches `local`, then the nearer of it and its predecessor.
        let index = ends.partition_point(|end| width(*end) < local);
        match index {
            0 => 0,
            i if i >= ends.len() => text.len(),
            i => {
                let (before, after) = (width(ends[i - 1]), width(ends[i]));
                if local - before <= after - local {
                    ends[i - 1]
                } else {
                    ends[i]
                }
            }
        }
    }

    /// A primary press at `(x, y)`: caret placement, word/line selection,
    /// shift-extend or the start of a text drag. `true` = on a text input.
    pub fn input_pointer_down(&mut self, x: f32, y: f32, clicks: u8, shift: bool) -> bool {
        let Some((key, region)) = self.input_at(x, y) else {
            return false;
        };
        let key = key.to_owned();
        let offset = self.offset_at(&key, region, x);
        self.focus_key = Some(key.clone());
        self.focus_visible = false;
        if self.composing() {
            return true;
        }
        let inside = self.fields.get(&key).is_some_and(|s| {
            s.field.has_selection()
                && s.field.selection().contains(&offset)
                && offset != s.field.selection().end
        });
        self.input_drag = None;
        if clicks == 1 && !shift && inside {
            let range = self.fields[&key].field.selection();
            self.input_drag = Some(InputDrag::Text {
                key,
                range,
                from: (x, y),
                moved: false,
            });
            self.dirty = true;
            return true;
        }
        self.edit_key(&key, |f| {
            match clicks {
                0 | 1 => f.place_caret(offset, shift),
                2 => f.select_word_at(offset),
                _ => f.select_all(),
            }
            false
        });
        self.input_drag = (clicks <= 1).then_some(InputDrag::Select(key));
        true
    }

    /// Pointer movement during a press that started on a text input.
    /// `true` when the drag changed something visible.
    pub fn input_pointer_move(&mut self, x: f32, y: f32) -> bool {
        match self.input_drag.take() {
            Some(InputDrag::Select(key)) => {
                if let Some(region) = self
                    .scene
                    .inputs
                    .iter()
                    .rev()
                    .find(|r| r.key.as_deref() == Some(key.as_str()))
                {
                    let offset = self.offset_at(&key, region, x);
                    self.edit_key(&key, |f| {
                        f.place_caret(offset, true);
                        false
                    });
                }
                self.input_drag = Some(InputDrag::Select(key));
                true
            }
            Some(InputDrag::Text {
                key,
                range,
                from,
                moved,
            }) => {
                let moved = moved || (x - from.0).hypot(y - from.1) >= DRAG_SLOP;
                let target = if moved { self.input_at(x, y) } else { None };
                let caret = target.map(|(k, region)| (k.to_owned(), self.offset_at(k, region, x)));
                let changed = caret != self.drop_caret || moved;
                self.drop_caret = caret;
                self.dirty |= changed;
                self.input_drag = Some(InputDrag::Text {
                    key,
                    range,
                    from,
                    moved,
                });
                changed
            }
            None => false,
        }
    }

    /// End of the press. A dragged selection is moved (copied with `copy`) to
    /// where it was dropped; a plain click inside a selection collapses it.
    /// `true` when the press belonged to a text input.
    pub fn input_pointer_up(&mut self, x: f32, y: f32, copy: bool) -> bool {
        let drop_caret = self.drop_caret.take();
        match self.input_drag.take() {
            Some(InputDrag::Select(_)) => true,
            Some(InputDrag::Text {
                key, range, moved, ..
            }) => {
                self.dirty = true;
                if !moved {
                    let region = self
                        .scene
                        .inputs
                        .iter()
                        .rev()
                        .find(|r| r.key.as_deref() == Some(key.as_str()));
                    if let Some(region) = region {
                        let offset = self.offset_at(&key, region, x);
                        self.edit_key(&key, |f| {
                            f.place_caret(offset, false);
                            false
                        });
                    }
                    return true;
                }
                if let Some((target, offset)) = drop_caret.or_else(|| {
                    self.input_at(x, y)
                        .map(|(k, region)| (k.to_owned(), self.offset_at(k, region, x)))
                }) {
                    self.drop_selection(&key, range, &target, offset, copy);
                }
                true
            }
            None => false,
        }
    }

    fn drop_selection(
        &mut self,
        from: &str,
        range: Range<usize>,
        to: &str,
        offset: usize,
        copy: bool,
    ) {
        if from == to {
            self.edit_key(from, |f| f.move_text(range, offset, copy));
            return;
        }
        let Some(text) = self
            .fields
            .get(from)
            .and_then(|s| s.field.text().get(range.clone()).map(str::to_owned))
        else {
            return;
        };
        if !copy {
            self.edit_key(from, |f| {
                f.replace_range(range, "");
                true
            });
        }
        self.focus_key = Some(to.to_owned());
        self.edit_key(to, |f| {
            f.place_caret(offset, false);
            f.insert(&text)
        });
    }

    /// Text dropped from outside the app at `(x, y)` (a host with OS text
    /// drag-and-drop calls this). `true` when a text input took it.
    pub fn drop_text_at(&mut self, x: f32, y: f32, text: &str) -> bool {
        let Some((key, region)) = self.input_at(x, y) else {
            return false;
        };
        let key = key.to_owned();
        let offset = self.offset_at(&key, region, x);
        self.focus_key = Some(key.clone());
        self.edit_key(&key, |f| {
            f.place_caret(offset, false);
            f.insert(text)
        });
        true
    }
}
