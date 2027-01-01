//! The app side of format-2 plugins: runtime lifecycle, consent, install actions, contributed
//! commands, status items, live panels and pages, and the effects plugins ask for.
//!
//! Plugin processes never touch `State`. They call the host API on their own threads; reads are
//! answered from snapshots published here each second, and actions come back as queued
//! [`Effect`]s that [`State::plugin_host_tick`] performs on the UI thread.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::{Lines, TextField};
use lumen_workspace::plugins::Plugin;
use lumen_workspace::plugins::v2::audit::{Audit, AuditEntry};
use lumen_workspace::plugins::v2::bridge::{Effect, SharedBridge};
use lumen_workspace::plugins::v2::consent;
use lumen_workspace::plugins::v2::contrib::{Action, Setting, SettingType, normalize_chord};
use lumen_workspace::plugins::v2::host::{NetClient, NetRequest, NetResponse};
use lumen_workspace::plugins::v2::install::{self, Source, SystemGit, UpdateStatus};
use lumen_workspace::plugins::v2::registry::{self, ConsentSummary, PluginV2, summarize};
use lumen_workspace::plugins::v2::runtime::{PluginRuntime, RuntimeStatus};
use lumen_workspace::plugins::v2::semver::Version;
use lumen_workspace::plugins::v2::store::PluginStore;
use lumen_workspace::plugins::v2::ui_tree::{FieldKind, UiNode};
use serde_json::{Value, json};

use crate::State;
use crate::palette::PaletteCommand;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

fn lumen_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| Version::new(0, 0, 0))
}

/// Leak-free-enough interning for palette ids and labels, which the palette types as `&'static str`.
/// The set is bounded by the distinct commands plugins ever declared.
fn intern(text: String) -> &'static str {
    static SET: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut guard = SET
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let set = guard.get_or_insert_with(HashSet::new);
    if let Some(found) = set.get(text.as_str()) {
        return found;
    }
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    set.insert(leaked);
    leaked
}

/// The program of a contributed terminal profile or agent: `./x` inside the plugin folder, or a
/// name looked up on `PATH`. `None` when `./x` escapes the folder or does not exist.
pub(crate) fn plugin_program(plugin: &PluginV2, program: &str) -> Option<String> {
    if program.starts_with("./") {
        return plugin_file(plugin, program).map(|path| path.to_string_lossy().into_owned());
    }
    Some(program.to_owned())
}

/// A file inside the plugin folder, symlinks resolved; `None` when missing or outside.
fn plugin_file(plugin: &PluginV2, relative: &str) -> Option<PathBuf> {
    let dir = lumen_common::paths::canonicalize(&plugin.dir).ok()?;
    let path = lumen_common::paths::canonicalize(dir.join(relative)).ok()?;
    path.starts_with(&dir).then_some(path)
}

fn v2_of<'a>(plugins: &'a [Plugin], id: &str) -> Option<&'a Arc<PluginV2>> {
    plugins
        .iter()
        .find(|plugin| plugin.id == id)
        .and_then(|plugin| plugin.v2.as_ref())
}

fn form_field_is_number(tree: &UiNode, key: &str) -> bool {
    match tree {
        UiNode::Stack { children, .. } => children
            .iter()
            .any(|child| form_field_is_number(child, key)),
        UiNode::Form { fields, .. } => fields
            .iter()
            .any(|field| field.key == key && matches!(field.kind, FieldKind::Number)),
        _ => false,
    }
}

/// Does a normalised plugin chord (`mod+shift+k`) equal the pressed chord?
fn chord_matches(key: &str, pressed: lumen_input::Chord) -> bool {
    use lumen_input::ChordKey;
    let Some(normal) = normalize_chord(key) else {
        return false;
    };
    let parts: Vec<&str> = normal.split('+').collect();
    let Some((last, mods)) = parts.split_last() else {
        return false;
    };
    let wants = |name: &str| mods.contains(&name);
    let cmd = wants("mod") || wants("cmd") || wants("ctrl");
    let chord_key = match *last {
        "left" => ChordKey::Left,
        "right" => ChordKey::Right,
        "up" => ChordKey::Up,
        "down" => ChordKey::Down,
        "home" => ChordKey::Home,
        "end" => ChordKey::End,
        "pageup" => ChordKey::PageUp,
        "pagedown" => ChordKey::PageDown,
        "backspace" => ChordKey::Backspace,
        "delete" => ChordKey::Delete,
        "enter" => ChordKey::Enter,
        "comma" => ChordKey::Char(','),
        "period" => ChordKey::Char('.'),
        "slash" => ChordKey::Char('/'),
        "backquote" => ChordKey::Char('`'),
        name if name.starts_with('f') && name.len() > 1 => match name[1..].parse::<u8>() {
            Ok(n) => ChordKey::F(n),
            Err(_) => return false,
        },
        name if name.chars().count() == 1 => ChordKey::Char(name.chars().next().unwrap_or(' ')),
        _ => return false,
    };
    pressed.key == chord_key
        && pressed.mods.cmd == cmd
        && pressed.mods.shift == wants("shift")
        && pressed.mods.alt == wants("alt")
}

mod manage;
mod model;
mod net;
mod notices;
mod programs;
mod state;
mod text;
mod themes;
mod views;
use model::{Call, MAX_PALETTE_ENTRIES, PUBLISH_EVERY, SYNC_EVERY, TERMINAL_PREFIX};
pub use model::{
    DetailCapability, DetailSetting, DetailSettingKind, DockPanel, PluginDetail, PluginStatusItem,
    Surface, SurfaceView,
};
pub(crate) use model::{Editing, PALETTE_PREFIX, PluginHost};
pub use net::{UreqNet, install_plugin_net};
pub(crate) use text::{cap_desc, cap_title, profile_line};
use text::{contribution_labels, gate_detail, gate_row, localized_warnings};
use themes::sync_theme_files;

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_input::{Chord, ChordKey, ChordMods};

    fn chord(key: ChordKey, shift: bool, alt: bool, cmd: bool) -> Chord {
        Chord {
            key,
            mods: ChordMods { shift, alt, cmd },
        }
    }

    #[test]
    fn plugin_chords_match_exactly() {
        assert!(chord_matches(
            "Mod+Shift+K",
            chord(ChordKey::Char('k'), true, false, true)
        ));
        assert!(!chord_matches(
            "Mod+Shift+K",
            chord(ChordKey::Char('k'), false, false, true)
        ));
        assert!(!chord_matches(
            "Mod+K",
            chord(ChordKey::Char('k'), false, true, true)
        ));
        assert!(chord_matches(
            "Alt+F5",
            chord(ChordKey::F(5), false, true, false)
        ));
        assert!(chord_matches(
            "Ctrl+Enter",
            chord(ChordKey::Enter, false, false, true)
        ));
        assert!(
            !chord_matches("K", chord(ChordKey::Char('k'), false, false, false)),
            "a chord needs a modifier"
        );
        assert!(!chord_matches(
            "Mod+Hyper+K",
            chord(ChordKey::Char('k'), false, false, true)
        ));
    }
}
