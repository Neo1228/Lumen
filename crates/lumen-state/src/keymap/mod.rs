//! Keymap: the effective chord bindings (table defaults plus the user's overrides), chord
//! resolution, conflict detection and the `keybindings.json` file.
//!
//! The table lives in `table.rs`; `chord.rs` reads and prints chords; `actions.rs` runs an
//! action on the `State`; `view.rs` shapes the Shortcuts pane and `/keys` rows.

mod actions;
pub(crate) mod chord;
mod disable;
mod file;
pub(crate) mod table;
mod view;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, ChordKey};

pub(crate) use self::chord::normalize as normalize_chord;
pub(crate) use self::table::action;
pub use self::table::{ACTIONS, ActionDef, Kind, Scope};
pub use self::view::{ShortcutGroup, ShortcutRow};

/// File name inside Lumen's data directory.
pub const KEYBINDINGS_FILE: &str = "keybindings.json";

/// UI zoom bounds and step (`Mod+=` / `Mod+-`).
pub(crate) const ZOOM_MIN: f32 = 0.5;
pub(crate) const ZOOM_MAX: f32 = 3.0;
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
    /// Problems found while reading the file or building the map.
    diagnostics: Vec<String>,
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
            diagnostics: Vec::new(),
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
                map.diagnostics = read.problems;
            }
            Err(problem) => map.diagnostics.push(problem),
        }
        map.rebuild();
        map
    }

    /// Recompute the effective chords. A default chord a user binding took over yields to it.
    fn rebuild(&mut self) {
        let user_claims: Vec<(Chord, bool, Scope)> = ACTIONS
            .iter()
            .filter_map(|def| self.overrides.get(def.id).map(|chords| (def, chords)))
            .flat_map(|(def, chords)| chords.iter().map(move |c| (*c, def.digits, def.scope)))
            .collect();
        self.effective = ACTIONS
            .iter()
            .map(|def| match self.overrides.get(def.id) {
                Some(chords) => chords.clone(),
                None => parse_all(def.defaults())
                    .into_iter()
                    .filter(|chord| {
                        !user_claims.iter().any(|(other, digits, scope)| {
                            table::scopes_overlap(*scope, def.scope)
                                && overlap((*chord, def.digits), (*other, *digits))
                        })
                    })
                    .collect(),
            })
            .collect();
        self.diagnostics
            .retain(|line| !line.starts_with("Conflict:"));
        let conflicts = self.conflicts();
        self.diagnostics.extend(conflicts);
    }

    /// `Conflict:` lines for chords two actions share in the effective map.
    fn conflicts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, a) in ACTIONS.iter().enumerate() {
            for (j, b) in ACTIONS.iter().enumerate().skip(i + 1) {
                if !table::scopes_overlap(a.scope, b.scope) {
                    continue;
                }
                for x in &self.effective[i] {
                    if self.effective[j]
                        .iter()
                        .any(|y| overlap((*x, a.digits), (*y, b.digits)))
                    {
                        out.push(format!(
                            "Conflict: {} is bound to both {} and {}",
                            chord::display(*x, cfg!(target_os = "macos")),
                            a.title,
                            b.title
                        ));
                    }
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

    /// Effective chords of `id`.
    #[must_use]
    pub fn chords(&self, id: &str) -> &[Chord] {
        Self::index(id)
            .and_then(|i| self.effective.get(i))
            .map_or(&[][..], Vec::as_slice)
    }

    /// Effective chords of `id` as shown to the user.
    #[must_use]
    pub fn labels(&self, id: &str) -> Vec<String> {
        let mac = cfg!(target_os = "macos");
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
        self.overrides.contains_key(id)
    }

    #[must_use]
    pub fn any_modified(&self) -> bool {
        !self.overrides.is_empty()
    }

    /// The bindable action a pressed chord fires.
    pub(crate) fn resolve(&self, pressed: Chord) -> Option<Resolved> {
        let pressed = chord::normalize(pressed);
        ACTIONS.iter().enumerate().find_map(|(i, def)| {
            if def.kind != Kind::Bindable {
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
                && def
                    .defaults()
                    .iter()
                    .filter_map(|text| chord::parse(text).ok())
                    .any(|binding| chord::matches(binding, pressed, def.digits))
        }) && self.resolve(pressed).is_none()
    }

    /// Why `chord` cannot go on `id`, or `None` when it can.
    #[must_use]
    pub fn conflict_for(&self, id: &str, chord: Chord) -> Option<String> {
        let def = action(id)?;
        let chord = chord::normalize(chord);
        let mac = cfg!(target_os = "macos");
        for (i, other) in ACTIONS.iter().enumerate() {
            if other.id == id || !table::scopes_overlap(def.scope, other.scope) {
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
                return Some(format!(
                    "{} is already used by {}",
                    chord::display(chord, mac),
                    other.title
                ));
            }
        }
        None
    }

    fn current_list(&self, id: &str) -> Vec<Chord> {
        self.chords(id).to_vec()
    }

    /// Put `chord` in slot `slot` of `id` (`slot == len` appends).
    ///
    /// # Errors
    /// The action cannot be rebound, or the chord is taken.
    pub fn bind(&mut self, id: &str, slot: usize, chord: Chord) -> Result<(), String> {
        let def = action(id).ok_or_else(|| format!("Unknown action {id}"))?;
        if def.kind == Kind::Fixed {
            return Err(format!("{} cannot be rebound", def.title));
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

    /// Remove slot `slot` of `id` (the last one leaves the action unbound).
    pub fn unbind(&mut self, id: &str, slot: usize) {
        if action(id).is_none_or(|def| def.kind == Kind::Fixed) {
            return;
        }
        let mut list = self.current_list(id);
        if slot < list.len() {
            list.remove(slot);
            self.set_override(id, list);
        }
    }

    /// Drop the override of `id`.
    pub fn reset(&mut self, id: &str) {
        if self.overrides.remove(id).is_some() {
            self.rebuild();
        }
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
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

    /// Write the overrides; a map equal to the defaults removes the file.
    ///
    /// # Errors
    /// The file system error text.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        file::write(&data_dir.join(KEYBINDINGS_FILE), &self.overrides)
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
    /// UI zoom factor (1.0 = native).
    pub(crate) zoom: f32,
}

impl KeyState {
    pub(crate) fn load(data_dir: &Path) -> Self {
        Self {
            map: Keymap::load(data_dir),
            closed_tabs: Vec::new(),
            recording: None,
            error: None,
            zoom: 1.0,
        }
    }
}
