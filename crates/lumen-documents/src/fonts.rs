//! Lumen's own fonts for text inside SVG documents and diagrams.
//!
//! The host hands in the database it draws its interface with ([`set_font_source`]): the bundled
//! faces and the installed ones, already scanned. Without one, documents are drawn without text.
//!
//! A helper process opens no file, so it asks the app for each face it needs, as the renderers
//! of browsers do. The app looks faces up by the family names in the document, never by a path.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use fontdb::{Database, Family, ID, Query, Source, Stretch, Style, Weight};
use skrifa::MetadataProvider;
use usvg::{FontData, FontKey, FontResolver, FontStretch, FontStyle};

use crate::wire::Ask;
use crate::{Data, helper};

/// The proportional, monospaced and Korean faces Lumen ships, in fallback order.
pub(crate) const SANS: &str = "Geist";
const MONO: &str = "JetBrains Mono";
const FALLBACKS: [&str; 3] = ["Pretendard Variable", "Pretendard", "Noto Sans SC"];

static SOURCE: OnceLock<fn() -> Database> = OnceLock::new();
static FACES: OnceLock<Faces> = OnceLock::new();

/// Where the fonts come from; the first caller wins. `source` runs once, on the first document
/// that has text.
pub fn set_font_source(source: fn() -> Database) {
    let _ = SOURCE.set(source);
}

struct Faces {
    db: Database,
    ids: Vec<ID>,
}

fn faces() -> &'static Faces {
    FACES.get_or_init(|| {
        let db = SOURCE.get().map_or_else(Database::new, |source| source());
        let ids = db.faces().map(|face| face.id).collect();
        Faces { db, ids }
    })
}

impl Faces {
    fn number(&self, id: ID) -> Option<u64> {
        let at = self.ids.iter().position(|known| *known == id)?;
        u64::try_from(at).ok()
    }

    fn id(&self, number: u64) -> Option<ID> {
        self.ids.get(usize::try_from(number).ok()?).copied()
    }

    fn lend<T>(&self, number: u64, send: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
        self.db.with_face_data(self.id(number)?, send)
    }

    fn covers(&self, id: ID, c: char) -> bool {
        self.db
            .with_face_data(id, |data, index| {
                skrifa::FontRef::from_index(data, index)
                    .is_ok_and(|font| font.charmap().map(c).is_some())
            })
            .unwrap_or(false)
    }
}

/// The face that answers `ask`, here in the app.
pub(crate) fn find(ask: &Ask) -> Option<u64> {
    let faces = faces();
    match ask {
        Ask::Select {
            families,
            weight,
            stretch,
            style,
        } => {
            let families: Vec<_> = families.iter().map(|name| Family::Name(name)).collect();
            let id = faces.db.query(&Query {
                families: &families,
                weight: Weight(*weight),
                stretch: STRETCHES.get(usize::from(*stretch))?.1,
                style: STYLES.get(usize::from(*style))?.1,
            })?;
            faces.number(id)
        }
        Ask::Fallback { c, used } => {
            let named = FALLBACKS.iter().filter_map(|name| {
                faces.db.query(&Query {
                    families: &[Family::Name(name)],
                    ..Query::default()
                })
            });
            named.chain(faces.ids.iter().copied()).find_map(|id| {
                let number = faces.number(id)?;
                (!used.contains(&number) && faces.covers(id, *c)).then_some(number)
            })
        }
        Ask::Load { .. } => None,
    }
}

/// Hand the bytes of the face `number` and its place in its file to `send`, here in the app. A
/// font in a file is mapped and not copied: one can have 200 MB.
pub(crate) fn lend<T>(number: u64, send: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
    faces().lend(number, send)
}

/// The bytes of the face `number` and its place in its file, for a decode without a helper.
pub(crate) fn read(number: u64) -> Option<(Data, u32)> {
    let faces = faces();
    let face = faces.db.face(faces.id(number)?)?;
    let data: Data = match &face.source {
        Source::Binary(data) => Arc::clone(data),
        #[allow(
            unreachable_patterns,
            reason = "other crates turn on the sources in files"
        )]
        _ => Arc::new(faces.db.with_face_data(face.id, |data, _| data.to_vec())?),
    };
    Some((data, face.index))
}

/// [`find`], from wherever this runs. A helper keeps each answer, also that there is no face: a
/// diagram asks the same for every label, and looking through all installed faces takes long.
fn face(ask: &Ask) -> Option<u64> {
    static ANSWERS: Mutex<Option<HashMap<Ask, Option<u64>>>> = Mutex::new(None);
    if !helper::is_helper() {
        return find(ask);
    }
    let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let answers = answers.get_or_insert_default();
    if let Some(known) = answers.get(ask) {
        return *known;
    }
    let found = helper::ask_face(ask);
    answers.insert(ask.clone(), found);
    found
}

/// [`read`], from wherever this runs. A helper keeps what it was sent.
fn load(number: u64) -> Option<(Data, u32)> {
    static SENT: Mutex<Option<HashMap<u64, (Data, u32)>>> = Mutex::new(None);
    if !helper::is_helper() {
        return read(number);
    }
    let mut sent = SENT.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = sent.get_or_insert_default();
    if let Some((data, index)) = sent.get(&number) {
        return Some((Arc::clone(data), *index));
    }
    let (bytes, index) = helper::ask_font(number)?;
    let data: Data = Arc::new(bytes);
    sent.insert(number, (Arc::clone(&data), index));
    Some((data, index))
}

/// The bytes and collection index of the first face that has `c`, Lumen's own first.
pub(crate) fn face_with(c: char) -> Option<(Data, u32)> {
    load(face(&Ask::Fallback {
        c,
        used: Vec::new(),
    })?)
}

const STRETCHES: [(FontStretch, Stretch); 9] = [
    (FontStretch::UltraCondensed, Stretch::UltraCondensed),
    (FontStretch::ExtraCondensed, Stretch::ExtraCondensed),
    (FontStretch::Condensed, Stretch::Condensed),
    (FontStretch::SemiCondensed, Stretch::SemiCondensed),
    (FontStretch::Normal, Stretch::Normal),
    (FontStretch::SemiExpanded, Stretch::SemiExpanded),
    (FontStretch::Expanded, Stretch::Expanded),
    (FontStretch::ExtraExpanded, Stretch::ExtraExpanded),
    (FontStretch::UltraExpanded, Stretch::UltraExpanded),
];
const STYLES: [(FontStyle, Style); 3] = [
    (FontStyle::Normal, Style::Normal),
    (FontStyle::Italic, Style::Italic),
    (FontStyle::Oblique, Style::Oblique),
];

/// Family names of one element that are looked up, and bytes of each.
const MAX_FAMILIES: usize = 16;
const MAX_NAME: usize = 128;
/// Faces tried for one character.
const MAX_TRIED: usize = 256;

pub(crate) struct LumenFonts;

impl FontResolver for LumenFonts {
    fn select_font(&self, font: &usvg::Font) -> Option<FontKey> {
        let mut families: Vec<String> = font
            .families()
            .iter()
            .map(|family| match family {
                usvg::FontFamily::Named(name) => name.as_str(),
                usvg::FontFamily::Monospace => MONO,
                _ => SANS,
            })
            .filter(|name| name.len() <= MAX_NAME && !name.contains(['\n', '\r']))
            .take(MAX_FAMILIES)
            .map(str::to_owned)
            .collect();
        families.push(SANS.to_owned());
        families.extend(FALLBACKS.map(str::to_owned));
        let stretch = STRETCHES.iter().position(|(s, _)| *s == font.stretch())?;
        let style = STYLES.iter().position(|(s, _)| *s == font.style())?;
        face(&Ask::Select {
            families,
            weight: font.weight(),
            stretch: u8::try_from(stretch).ok()?,
            style: u8::try_from(style).ok()?,
        })
        .map(FontKey)
    }

    fn select_fallback(&self, c: char, _: &usvg::Font, used: &[FontKey]) -> Option<FontKey> {
        if used.len() > MAX_TRIED {
            return None;
        }
        face(&Ask::Fallback {
            c,
            used: used.iter().map(|key| key.0).collect(),
        })
        .map(FontKey)
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let (data, index) = load(key.0)?;
        Some(FontData { data, index })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};

    use super::*;

    /// Takes the first bytes, then changes the end of the file they come from.
    struct ChangesTheFile {
        file: std::fs::File,
        taken: Vec<u8>,
    }

    impl Write for ChangesTheFile {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let now = bytes.len().min(4096);
            self.taken
                .extend_from_slice(bytes.get(..now).unwrap_or_default());
            self.file.seek(SeekFrom::End(-1))?;
            self.file.write_all(b"!")?;
            Ok(now)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A copy made beforehand would not have the change.
    #[test]
    fn a_font_in_a_file_goes_to_the_pipe_without_a_copy() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-fonts", "lend");
        let path = dir.join("font.ttf");
        let shipped = lumen_render::document_fonts();
        let id = shipped.faces().next().expect("a face").id;
        let mut bytes = shipped
            .with_face_data(id, |data, _| data.to_vec())
            .expect("bytes");
        bytes.extend(vec![0; 64 * 1024]);
        std::fs::write(&path, &bytes).expect("written");
        let mut db = Database::new();
        db.load_font_file(&path).expect("loaded");
        let ids = db.faces().map(|face| face.id).collect();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("file");
        let mut pipe = ChangesTheFile {
            file,
            taken: Vec::new(),
        };
        Faces { db, ids }
            .lend(0, |data, index| {
                crate::wire::put_font(&mut pipe, Some((data, index)))
            })
            .expect("found")
            .expect("sent");
        assert!(pipe.taken.len() > bytes.len());
        assert_eq!(pipe.taken.last(), Some(&b'!'));
    }
}
