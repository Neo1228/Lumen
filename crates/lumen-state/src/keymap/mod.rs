//! Keymap: the effective chord bindings (table defaults plus the user's overrides), chord
//! resolution, conflict detection and the `keybindings.json` file.
//!
//! The table lives in `table.rs`; `chord.rs` reads and prints chords; `actions.rs` runs an
//! action on the `State`; `view.rs` shapes the Shortcuts pane and `/keys` rows.

mod actions;
pub(crate) mod chord;
mod disable;
mod file;
mod parts;
mod surface_actions;
pub(crate) mod table;
mod view;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, ChordKey, HoldChord};

use crate::dictation::hold_key;

pub(crate) use self::chord::normalize as normalize_chord;
pub(crate) use self::table::action;
pub use self::table::{ACTIONS, ActionDef, Category, Kind, Scope};
pub use self::view::{ShortcutConflict, ShortcutGroup, ShortcutRow};

/// File name inside Lumen's data directory.
pub const KEYBINDINGS_FILE: &str = "keybindings.json";
/// SetPanesC43: file written by the Shortcuts pane's Export button.
pub(crate) const KEYBINDINGS_EXPORT_FILE: &str = "keybindings-export.json";

/// UI zoom bounds and step (`Mod+=` / `Mod+-`).
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;
pub(crate) const ZOOM_STEP: f32 = 0.1;

/// The bound action a chord resolved to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resolved {
    pub(crate) def: &'static ActionDef,
    /// 1 to 9 for a digit-range binding.
    pub(crate) digit: Option<u8>,
}

/// Effective bindings for every action, in table order.
#[derive(Clone, Debug)]
pub struct Keymap {
    /// Per action id: the user's chord list (empty list = disabled).
    overrides: BTreeMap<String, Vec<Chord>>,
    /// Effective chords, parallel to [`ACTIONS`].
    effective: Vec<Vec<Chord>>,
    /// User hold bindings for the press-and-release action (`None` = defaults).
    hold_override: Option<Vec<HoldChord>>,
    /// Effective hold bindings for `chat.dictationHold`.
    hold: Vec<HoldChord>,
    /// Problems found while reading the file or building the map.
    diagnostics: Vec<String>,
    /// How many leading diagnostics come from the file; `rebuild` replaces the conflicts after them.
    file_problems: usize,
}

/// Default hold shortcuts from the table.
fn default_hold_chords() -> Vec<HoldChord> {
    action(table::HOLD_ACTION)
        .map(|def| {
            def.defaults()
                .iter()
                .filter_map(|text| hold_key::parse(text).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_all(texts: &[&str]) -> Vec<Chord> {
    texts
        .iter()
        .filter_map(|text| chord::parse(text).ok())
        .collect()
}

/// Whether two bindings can fire on the same key press.
fn overlap(a: (Chord, bool), b: (Chord, bool)) -> bool {
    let (a, a_digits) = a;
    let (b, b_digits) = b;
    if a.mods != b.mods {
        return false;
    }
    match (a.key, b.key) {
        (ChordKey::Char(x), ChordKey::Char(y)) => {
            x == y
                || ((a_digits || b_digits)
                    && x.is_ascii_digit()
                    && y.is_ascii_digit()
                    && x != '0'
                    && y != '0')
        }
        (x, y) => x == y,
    }
}

impl Default for Keymap {
    /// The table's defaults: a `Keymap` always has every action's effective chords.
    fn default() -> Self {
        Self::defaults()
    }
}

impl Keymap {
    /// Empty seed before `rebuild` fills the effective table.
    fn empty() -> Self {
        Self {
            overrides: BTreeMap::new(),
            effective: Vec::new(),
            hold_override: None,
            hold: Vec::new(),
            diagnostics: Vec::new(),
            file_problems: 0,
        }
    }

    /// Defaults only.
    #[must_use]
    pub fn defaults() -> Self {
        let mut map = Self::empty();
        map.rebuild();
        map
    }

    /// Defaults with the overrides in `data_dir/keybindings.json`; problems become
    /// [`Keymap::diagnostics`], never an error.
    #[must_use]
    pub fn load(data_dir: &Path) -> Self {
        let mut map = Self::empty();
        match file::read(&data_dir.join(KEYBINDINGS_FILE)) {
            Ok(read) => {
                map.overrides = read.overrides;
                map.hold_override = read.hold;
                map.diagnostics = read.problems;
            }
            Err(problem) => map.diagnostics.push(problem),
        }
        map.file_problems = map.diagnostics.len();
        map.rebuild();
        map
    }

    /// Recompute the effective chords. A default chord a user binding took over yields to it.
    fn rebuild(&mut self) {
        let mac = cfg!(target_os = "macos");
        let user_claims: Vec<(Chord, bool, &'static ActionDef)> = ACTIONS
            .iter()
            .filter(|def| !table::is_hold_action(def.id))
            .filter_map(|def| self.overrides.get(def.id).map(|chords| (def, chords)))
            .flat_map(|(def, chords)| chords.iter().map(move |c| (*c, def.digits, def)))
            .collect();
        self.hold = match &self.hold_override {
            Some(chords) => chords.clone(),
            None => default_hold_chords()
                .into_iter()
                .filter(|chord| {
                    !user_claims.iter().any(|(other, _digits, claim)| {
                        table::scopes_overlap(claim.scope, Scope::Global)
                            && hold_key::overlaps_chord(*chord, *other, mac)
                    })
                })
                .collect(),
        };
        self.effective = ACTIONS
            .iter()
            .map(|def| {
                if table::is_hold_action(def.id) {
                    return Vec::new();
                }
                match self.overrides.get(def.id) {
                    Some(chords) => chords.clone(),
                    None => parse_all(def.defaults())
                        .into_iter()
                        .filter(|chord| {
                            !user_claims.iter().any(|(other, digits, claim)| {
                                table::defs_overlap(claim, def)
                                    && overlap((*chord, def.digits), (*other, *digits))
                            })
                        })
                        .collect(),
                }
            })
            .collect();
        self.diagnostics.truncate(self.file_problems);
        let conflicts = self.conflicts();
        self.diagnostics.extend(conflicts);
    }

    /// One line each for chords two actions share in the effective map.
    fn conflicts(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mac = cfg!(target_os = "macos");
        for (i, a) in ACTIONS.iter().enumerate() {
            if table::is_hold_action(a.id) {
                continue;
            }
            for (j, b) in ACTIONS.iter().enumerate().skip(i + 1) {
                if table::is_hold_action(b.id) || !table::defs_overlap(a, b) {
                    continue;
                }
                for x in &self.effective[i] {
                    if self.effective[j]
                        .iter()
                        .any(|y| overlap((*x, a.digits), (*y, b.digits)))
                    {
                        out.push(crate::i18n::tr_with(
                            "korean.msg.conflict_is_bound_to_both_and",
                            &[
                                ("a1", &(chord::display(*x, mac))),
                                ("a2", &a.title),
                                ("a3", &b.title),
                            ],
                        ));
                    }
                }
            }
        }
        let Some(hold_def) = action(table::HOLD_ACTION) else {
            return out;
        };
        for x in &self.hold {
            for (i, other) in ACTIONS.iter().enumerate() {
                if table::is_hold_action(other.id) {
                    continue;
                }
                let claimed = self.effective[i]
                    .iter()
                    .any(|y| hold_key::overlaps_chord(*x, *y, mac));
                if claimed && table::scopes_overlap(Scope::Global, other.scope) {
                    out.push(crate::i18n::tr_with(
                        "korean.msg.conflict_is_bound_to_both_and",
                        &[
                            ("a1", &(hold_key::display(*x, mac))),
                            ("a2", &hold_def.title),
                            ("a3", &other.title),
                        ],
                    ));
                }
            }
        }
        out
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    fn index(id: &str) -> Option<usize> {
        ACTIONS.iter().position(|def| def.id == id)
    }

    /// Effective chords of `id` (empty for the hold action).
    #[must_use]
    pub fn chords(&self, id: &str) -> &[Chord] {
        Self::index(id)
            .and_then(|i| self.effective.get(i))
            .map_or(&[][..], Vec::as_slice)
    }

    /// Effective hold bindings of the press-and-release action.
    #[must_use]
    pub fn hold_chords(&self) -> &[HoldChord] {
        &self.hold
    }

    /// Whether `pressed` fires the hold-to-dictate binding.
    #[must_use]
    pub fn matches_hold(&self, pressed: HoldChord) -> bool {
        self.hold
            .iter()
            .any(|binding| hold_key::matches(*binding, pressed))
    }

    /// Effective chords of `id` as shown to the user.
    #[must_use]
    pub fn labels(&self, id: &str) -> Vec<String> {
        let mac = cfg!(target_os = "macos");
        if table::is_hold_action(id) {
            return self
                .hold
                .iter()
                .map(|chord| hold_key::display(*chord, mac))
                .collect();
        }
        match action(id) {
            Some(def) if def.kind == Kind::Fixed => def
                .defaults()
                .iter()
                .map(|text| fixed_label(text, mac))
                .collect(),
            _ => self
                .chords(id)
                .iter()
                .map(|chord| chord::display(*chord, mac))
                .collect(),
        }
    }

    /// Effective chords of `id` split into key caps, one list per chord.
    #[must_use]
    pub fn label_parts(&self, id: &str) -> Vec<Vec<String>> {
        let mac = cfg!(target_os = "macos");
        if table::is_hold_action(id) {
            return self
                .hold
                .iter()
                .map(|chord| hold_key::display_parts(*chord, mac))
                .collect();
        }
        match action(id) {
            Some(def) if def.kind == Kind::Fixed => def
                .defaults()
                .iter()
                .map(|text| match chord::parse(text) {
                    Ok(parsed) => chord::display_parts(parsed, mac),
                    Err(_) => vec![(*text).to_owned()],
                })
                .collect(),
            _ => self
                .chords(id)
                .iter()
                .map(|chord| chord::display_parts(*chord, mac))
                .collect(),
        }
    }

    /// First chord of `id` as shown to the user, `""` when unbound.
    #[must_use]
    pub fn label(&self, id: &str) -> String {
        self.labels(id).into_iter().next().unwrap_or_default()
    }

    /// The user changed `id` from its defaults.
    #[must_use]
    pub fn is_modified(&self, id: &str) -> bool {
        if table::is_hold_action(id) {
            return self.hold_override.is_some();
        }
        self.overrides.contains_key(id)
    }

    #[must_use]
    pub fn any_modified(&self) -> bool {
        !self.overrides.is_empty() || self.hold_override.is_some()
    }

    /// The bindable action a pressed chord fires.
    pub(crate) fn resolve(&self, pressed: Chord) -> Option<Resolved> {
        self.resolve_where(pressed, |_| true)
    }

    /// The bindable action a pressed chord fires among the actions whose scope `active` accepts:
    /// two rows may share a chord when their scopes never overlap (Copy context in the editor,
    /// Copy file path in the explorer).
    pub(crate) fn resolve_where(
        &self,
        pressed: Chord,
        active: impl Fn(Scope) -> bool,
    ) -> Option<Resolved> {
        let pressed = chord::normalize(pressed);
        ACTIONS.iter().enumerate().find_map(|(i, def)| {
            if def.kind != Kind::Bindable || !active(def.scope) {
                return None;
            }
            self.effective[i]
                .iter()
                .any(|binding| chord::matches(*binding, pressed, def.digits))
                .then(|| Resolved {
                    def,
                    digit: match pressed.key {
                        ChordKey::Char(c) if def.digits => {
                            c.to_digit(10).and_then(|d| u8::try_from(d).ok())
                        }
                        _ => None,
                    },
                })
        })
    }

    /// A default chord of a bindable action that no action uses now: the key does nothing
    /// instead of falling back to the host's built-in meaning.
    pub(crate) fn is_vacated_default(&self, pressed: Chord) -> bool {
        let pressed = chord::normalize(pressed);
        ACTIONS.iter().any(|def| {
            def.kind == Kind::Bindable
                && !table::is_hold_action(def.id)
                && def
                    .defaults()
                    .iter()
                    .filter_map(|text| chord::parse(text).ok())
                    .any(|binding| chord::matches(binding, pressed, def.digits))
        }) && self.resolve(pressed).is_none()
    }

    /// The action that already owns `chord` for `id`, or `None` when the chord is free.
    #[must_use]
    pub fn conflicting_def(&self, id: &str, chord: Chord) -> Option<&'static ActionDef> {
        let def = action(id)?;
        let chord = chord::normalize(chord);
        let mac = cfg!(target_os = "macos");
        for (i, other) in ACTIONS.iter().enumerate() {
            if other.id == id || !table::defs_overlap(def, other) {
                continue;
            }
            let taken = if other.kind == Kind::Fixed {
                parse_all(other.defaults())
                    .iter()
                    .any(|c| overlap((chord, def.digits), (*c, other.digits)))
            } else {
                self.effective[i]
                    .iter()
                    .any(|c| overlap((chord, def.digits), (*c, other.digits)))
            };
            if taken {
                return Some(other);
            }
        }
        let hold_def = action(table::HOLD_ACTION)?;
        if self
            .hold
            .iter()
            .any(|h| hold_key::overlaps_chord(*h, chord, mac))
        {
            return Some(hold_def);
        }
        None
    }

    /// Why `chord` cannot go on `id`, or `None` when it can.
    #[must_use]
    pub fn conflict_for(&self, id: &str, chord: Chord) -> Option<String> {
        let other = self.conflicting_def(id, chord)?;
        let mac = cfg!(target_os = "macos");
        Some(crate::i18n::tr_with(
            "korean.msg.is_already_used_by",
            &[
                ("a1", &(chord::display(chord::normalize(chord), mac))),
                ("a2", &other.title),
            ],
        ))
    }

    /// Put `chord` on slot `slot` of `id` and take it from the bindable actions that own it.
    /// With `swap`, they receive the chord the slot held before.
    ///
    /// # Errors
    /// The action cannot be rebound, or the chord belongs to a fixed or hold action.
    pub fn bind_taking(
        &mut self,
        id: &str,
        slot: usize,
        chord: Chord,
        swap: bool,
    ) -> Result<(), String> {
        let def = action(id)
            .ok_or_else(|| crate::i18n::tr_with("korean.msg.unknown_action", &[("id", &id)]))?;
        if def.kind == Kind::Fixed {
            return Err(crate::i18n::tr_with(
                "korean.msg.cannot_be_rebound",
                &[("a1", &def.title)],
            ));
        }
        let chord = chord::normalize(chord);
        let previous = self.chords(id).get(slot).copied();
        for (i, other) in ACTIONS.iter().enumerate() {
            if other.id == id || !table::defs_overlap(def, other) {
                continue;
            }
            let owns = |c: &Chord| overlap((chord, def.digits), (*c, other.digits));
            if other.kind == Kind::Fixed || table::is_hold_action(other.id) {
                let taken = if other.kind == Kind::Fixed {
                    parse_all(other.defaults()).iter().any(owns)
                } else {
                    false
                };
                if taken {
                    return Err(crate::i18n::tr_with(
                        "korean.msg.is_already_used_by",
                        &[
                            ("a1", &(chord::display(chord, cfg!(target_os = "macos")))),
                            ("a2", &other.title),
                        ],
                    ));
                }
                continue;
            }
            if !self.effective[i].iter().any(owns) {
                continue;
            }
            let mut next: Vec<Chord> = self.effective[i]
                .iter()
                .copied()
                .filter(|c| !owns(c))
                .collect();
            if swap
                && let Some(old) = previous
                && !next.contains(&old)
            {
                next.push(old);
            }
            self.set_override(other.id, next);
        }
        let mut list = self.current_list(id);
        if slot >= list.len() {
            list.push(chord);
        } else {
            list[slot] = chord;
        }
        list.dedup();
        self.set_override(id, list);
        Ok(())
    }

    /// Titles of the actions that share a chord with `id` (empty when it has no clash).
    #[must_use]
    pub fn clash_titles(&self, id: &str) -> Vec<&'static str> {
        let Some(def) = action(id) else {
            return Vec::new();
        };
        let Some(index) = ACTIONS.iter().position(|a| a.id == id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (j, other) in ACTIONS.iter().enumerate() {
            if j == index || table::is_hold_action(other.id) || !table::defs_overlap(def, other) {
                continue;
            }
            let clash = self.effective[index].iter().any(|x| {
                self.effective[j]
                    .iter()
                    .any(|y| overlap((*x, def.digits), (*y, other.digits)))
            });
            if clash {
                out.push(other.title);
            }
        }
        out
    }

    fn current_list(&self, id: &str) -> Vec<Chord> {
        self.chords(id).to_vec()
    }

    /// Put `chord` in slot `slot` of `id` (`slot == len` appends).
    ///
    /// # Errors
    /// The action cannot be rebound, or the chord is taken.
    pub fn bind(&mut self, id: &str, slot: usize, chord: Chord) -> Result<(), String> {
        let def = action(id)
            .ok_or_else(|| crate::i18n::tr_with("korean.msg.unknown_action", &[("id", &id)]))?;
        if def.kind == Kind::Fixed {
            return Err(crate::i18n::tr_with(
                "korean.msg.cannot_be_rebound",
                &[("a1", &def.title)],
            ));
        }
        if table::is_hold_action(id) {
            return Err(crate::i18n::tr_with(
                "korean.msg.takes_a_hold_key_combination",
                &[("a1", &def.title)],
            ));
        }
        let chord = chord::normalize(chord);
        if let Some(problem) = self.conflict_for(id, chord) {
            return Err(problem);
        }
        let mut list = self.current_list(id);
        if slot >= list.len() {
            list.push(chord);
        } else {
            list[slot] = chord;
        }
        list.dedup();
        self.set_override(id, list);
        Ok(())
    }

    /// Why `chord` cannot go on the hold action, or `None` when it can.
    #[must_use]
    pub fn conflict_for_hold(&self, chord: HoldChord) -> Option<String> {
        let mac = cfg!(target_os = "macos");
        let chord = hold_key::normalize(chord);
        for (i, other) in ACTIONS.iter().enumerate() {
            if table::is_hold_action(other.id) || !table::scopes_overlap(Scope::Global, other.scope)
            {
                continue;
            }
            let taken = if other.kind == Kind::Fixed {
                parse_all(other.defaults())
                    .iter()
                    .any(|c| hold_key::overlaps_chord(chord, *c, mac))
            } else {
                self.effective[i]
                    .iter()
                    .any(|c| hold_key::overlaps_chord(chord, *c, mac))
            };
            if taken {
                return Some(crate::i18n::tr_with(
                    "korean.msg.is_already_used_by",
                    &[
                        ("a1", &(hold_key::display(chord, mac))),
                        ("a2", &other.title),
                    ],
                ));
            }
        }
        None
    }

    /// Put hold combination `chord` in slot `slot` of the hold action.
    ///
    /// # Errors
    /// The action cannot be rebound, or the combination is taken.
    pub fn bind_hold(&mut self, id: &str, slot: usize, chord: HoldChord) -> Result<(), String> {
        let def = action(id)
            .ok_or_else(|| crate::i18n::tr_with("korean.msg.unknown_action", &[("id", &id)]))?;
        if def.kind == Kind::Fixed || !table::is_hold_action(id) {
            return Err(crate::i18n::tr_with(
                "korean.msg.does_not_take_a_hold_key_combination",
                &[("a1", &def.title)],
            ));
        }
        let chord = hold_key::normalize(chord);
        if let Some(problem) = self.conflict_for_hold(chord) {
            return Err(problem);
        }
        let mut list = self.hold.clone();
        if slot >= list.len() {
            list.push(chord);
        } else {
            list[slot] = chord;
        }
        list.dedup();
        self.set_hold_override(list);
        Ok(())
    }

    /// Remove slot `slot` of `id` (the last one leaves the action unbound).
    pub fn unbind(&mut self, id: &str, slot: usize) {
        if action(id).is_none_or(|def| def.kind == Kind::Fixed) {
            return;
        }
        if table::is_hold_action(id) {
            let mut list = self.hold.clone();
            if slot < list.len() {
                list.remove(slot);
                self.set_hold_override(list);
            }
            return;
        }
        let mut list = self.current_list(id);
        if slot < list.len() {
            list.remove(slot);
            self.set_override(id, list);
        }
    }

    /// Replace the hold binding list (no conflict check: the list was bound before).
    pub(crate) fn set_hold_chords(&mut self, id: &str, list: Vec<HoldChord>) {
        if !table::is_hold_action(id) {
            return;
        }
        self.set_hold_override(list);
    }

    /// Drop the override of `id`.
    pub fn reset(&mut self, id: &str) {
        if table::is_hold_action(id) {
            if self.hold_override.take().is_some() {
                self.rebuild();
            }
            return;
        }
        if self.overrides.remove(id).is_some() {
            self.rebuild();
        }
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
        self.hold_override = None;
        self.rebuild();
    }

    fn set_override(&mut self, id: &str, list: Vec<Chord>) {
        let defaults = action(id)
            .map(|def| parse_all(def.defaults()))
            .unwrap_or_default();
        if list == defaults {
            self.overrides.remove(id);
        } else {
            self.overrides.insert(id.to_owned(), list);
        }
        self.rebuild();
    }

    fn set_hold_override(&mut self, list: Vec<HoldChord>) {
        let defaults = default_hold_chords();
        if list == defaults {
            self.hold_override = None;
        } else {
            self.hold_override = Some(list);
        }
        self.rebuild();
    }

    /// Write the overrides; a map equal to the defaults removes the file.
    ///
    /// # Errors
    /// The file system error text.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        file::write(
            &data_dir.join(KEYBINDINGS_FILE),
            &self.overrides,
            self.hold_override.as_deref(),
        )
    }

    /// The bindings file for `data_dir`.
    #[must_use]
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(KEYBINDINGS_FILE)
    }
}

/// A fixed row's default, shown the way a bindable chord is: parsed chords get glyphs, plain
/// keys (`Enter`, `Esc`) stay as written.
fn fixed_label(text: &str, mac: bool) -> String {
    chord::parse(text)
        .map(|c| chord::display(c, mac))
        .unwrap_or_else(|_| text.to_owned())
}

/// Keyboard-side state kept on `State`.
#[derive(Debug)]
pub(crate) struct KeyState {
    pub(crate) map: Keymap,
    /// Tabs closed this run, newest last (`Mod+Shift+T` reopens).
    pub(crate) closed_tabs: Vec<TabKind>,
    /// The action and slot a pressed chord will be recorded for.
    pub(crate) recording: Option<(String, usize)>,
    /// Why the last recorded chord was refused, with the action it belongs to.
    pub(crate) error: Option<(String, String)>,
    /// A captured chord another bindable action owns, waiting for Swap, Reassign or Cancel.
    pub(crate) conflict: Option<PendingConflict>,
    /// A key pressed while recording that carries no modifier (the action it was meant for).
    pub(crate) needs_modifier: Option<String>,
    /// Reset all was asked for and waits for its confirmation.
    pub(crate) confirm_reset_all: bool,
    /// UI zoom factor (1.0 = native).
    pub(crate) zoom: f32,
}

/// A captured chord that another action owns.
#[derive(Clone, Debug)]
pub(crate) struct PendingConflict {
    pub(crate) action: String,
    pub(crate) slot: usize,
    pub(crate) chord: Chord,
    pub(crate) other: &'static ActionDef,
}

impl KeyState {
    pub(crate) fn load(data_dir: &Path) -> Self {
        Self {
            map: Keymap::load(data_dir),
            closed_tabs: Vec::new(),
            recording: None,
            error: None,
            conflict: None,
            needs_modifier: None,
            confirm_reset_all: false,
            zoom: 1.0,
        }
    }

    /// Forget the last refused or pending chord.
    pub(crate) fn clear_issue(&mut self) {
        self.error = None;
        self.conflict = None;
        self.needs_modifier = None;
    }
}
