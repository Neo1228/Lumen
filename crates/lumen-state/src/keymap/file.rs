//! `keybindings.json`: `{ "bindings": { "<action id>": ["Mod+Shift+T"] } }`. An empty list turns
//! the action off; an absent id keeps its defaults.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read as _};
use std::path::Path;

use lumen_input::Chord;
use serde::{Deserialize, Serialize};

use super::chord;
use super::table::{Kind, action};

/// A user keybindings file larger than this is refused instead of read into memory.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Default, Deserialize, Serialize)]
struct Document {
    #[serde(default)]
    bindings: BTreeMap<String, Vec<String>>,
}

pub(super) struct Read {
    pub(super) overrides: BTreeMap<String, Vec<Chord>>,
    pub(super) problems: Vec<String>,
}

/// The overrides in `path`. A missing file is no overrides.
///
/// # Errors
/// A description of a file that exists but cannot be read or parsed.
pub(super) fn read(path: &Path) -> Result<Read, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(Read {
                overrides: BTreeMap::new(),
                problems: Vec::new(),
            });
        }
        Err(err) => return Err(format!("keybindings.json: {err}")),
    };
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|err| format!("keybindings.json: {err}"))?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(format!(
            "keybindings.json is larger than {MAX_FILE_BYTES} bytes"
        ));
    }
    let document: Document =
        serde_json::from_str(&text).map_err(|err| format!("keybindings.json: {err}"))?;
    let mut overrides = BTreeMap::new();
    let mut problems = Vec::new();
    for (id, texts) in document.bindings {
        let Some(def) = action(&id) else {
            problems.push(format!("keybindings.json: unknown action `{id}`"));
            continue;
        };
        if def.kind == Kind::Fixed {
            problems.push(format!("keybindings.json: `{id}` cannot be rebound"));
            continue;
        }
        let mut chords = Vec::new();
        for text in texts {
            match chord::parse(&text) {
                Ok(parsed) => {
                    if !chords.contains(&parsed) {
                        chords.push(parsed);
                    }
                }
                Err(why) => problems.push(format!("keybindings.json: `{id}` `{text}`: {why}")),
            }
        }
        overrides.insert(id, chords);
    }
    Ok(Read {
        overrides,
        problems,
    })
}

/// Write `overrides`; none removes the file.
///
/// # Errors
/// The file system error text.
pub(super) fn write(path: &Path, overrides: &BTreeMap<String, Vec<Chord>>) -> Result<(), String> {
    if overrides.is_empty() {
        return match fs::remove_file(path) {
            Err(err) if err.kind() != ErrorKind::NotFound => Err(err.to_string()),
            _ => Ok(()),
        };
    }
    let document = Document {
        bindings: overrides
            .iter()
            .map(|(id, chords)| {
                (
                    id.clone(),
                    chords.iter().map(|c| chord::to_text(*c)).collect(),
                )
            })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&document).map_err(|err| err.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    lumen_core::fsutil::write_private(path, text + "\n").map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_input::{ChordKey, ChordMods};

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-keymap-file-{tag}-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn oversized_file_is_refused_without_reading_it_all() {
        let dir = temp("oversized");
        let path = dir.join("keybindings.json");
        let huge = " ".repeat((MAX_FILE_BYTES + 1024) as usize);
        fs::write(&path, huge).expect("write");
        let err = read(&path).err().unwrap_or_default();
        assert!(err.contains("larger than"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_replaces_atomically_and_leaves_no_temp_file() {
        let dir = temp("atomic");
        let path = dir.join("keybindings.json");
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "tab.close".to_owned(),
            vec![Chord {
                key: ChordKey::Char('w'),
                mods: ChordMods {
                    cmd: true,
                    ..ChordMods::default()
                },
            }],
        );
        write(&path, &overrides).expect("write");
        let first = read(&path).expect("read");
        assert_eq!(first.overrides, overrides);
        let names: Vec<_> = fs::read_dir(&dir)
            .expect("read_dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["keybindings.json"], "{names:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
