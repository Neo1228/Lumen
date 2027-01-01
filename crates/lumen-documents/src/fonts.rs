//! Lumen's own fonts for text inside SVG documents and diagrams.
//!
//! The host hands in the database it draws its interface with ([`set_font_source`]): the bundled
//! faces and the installed ones, already scanned. Without one, documents are drawn without text.

use std::sync::{Arc, OnceLock};

use fontdb::{Database, Family, ID, Query, Source, Stretch, Style, Weight};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use usvg::{FontData, FontKey, FontResolver, FontStretch, FontStyle};

use crate::Data;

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
    fn key(&self, id: ID) -> Option<FontKey> {
        let at = self.ids.iter().position(|known| *known == id)?;
        u64::try_from(at).ok().map(FontKey)
    }

    fn id(&self, key: FontKey) -> Option<ID> {
        self.ids.get(usize::try_from(key.0).ok()?).copied()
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

/// The bytes and collection index of the first face that has `c`, Lumen's own first.
pub(crate) fn face_with(c: char) -> Option<(Data, u32)> {
    let resolver = LumenFonts;
    let key = resolver.fallback_key(c, &[])?;
    let font = resolver.load(key)?;
    Some((font.data, font.index))
}

/// Width of `text` in Lumen's own faces at `size`, for layouts made before anything is drawn.
pub(crate) fn line_width(text: &str, size: f64) -> Option<f64> {
    static FACES: OnceLock<Vec<(Data, u32)>> = OnceLock::new();
    let faces = FACES.get_or_init(|| {
        ['a', '\u{d55c}']
            .into_iter()
            .filter_map(face_with)
            .collect()
    });
    let fonts: Vec<_> = faces
        .iter()
        .filter_map(|(data, index)| skrifa::FontRef::from_index((**data).as_ref(), *index).ok())
        .collect();
    if fonts.is_empty() {
        return None;
    }
    let width = text
        .chars()
        .map(|c| {
            fonts
                .iter()
                .find_map(|font| {
                    let glyph = font.charmap().map(c)?;
                    let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
                    let units = font.metrics(Size::unscaled(), LocationRef::default());
                    let advance = metrics.advance_width(glyph)?;
                    Some(f64::from(advance) / f64::from(units.units_per_em.max(1)))
                })
                // No face of Lumen's has it; a full square keeps the label inside its box.
                .unwrap_or(1.0)
        })
        .sum::<f64>();
    Some(width * size)
}

pub(crate) struct LumenFonts;

impl LumenFonts {
    fn fallback_key(&self, c: char, used: &[FontKey]) -> Option<FontKey> {
        let faces = faces();
        let named = FALLBACKS.iter().filter_map(|name| {
            faces.db.query(&Query {
                families: &[Family::Name(name)],
                ..Query::default()
            })
        });
        named.chain(faces.ids.iter().copied()).find_map(|id| {
            let key = faces.key(id)?;
            (!used.contains(&key) && faces.covers(id, c)).then_some(key)
        })
    }
}

impl FontResolver for LumenFonts {
    fn select_font(&self, font: &usvg::Font) -> Option<FontKey> {
        let faces = faces();
        let mut families: Vec<Family<'_>> = font
            .families()
            .iter()
            .map(|family| match family {
                usvg::FontFamily::Named(name) => Family::Name(name),
                usvg::FontFamily::Monospace => Family::Name(MONO),
                _ => Family::Name(SANS),
            })
            .collect();
        families.push(Family::Name(SANS));
        families.extend(FALLBACKS.map(Family::Name));
        let query = Query {
            families: &families,
            weight: Weight(font.weight()),
            stretch: match font.stretch() {
                FontStretch::UltraCondensed => Stretch::UltraCondensed,
                FontStretch::ExtraCondensed => Stretch::ExtraCondensed,
                FontStretch::Condensed => Stretch::Condensed,
                FontStretch::SemiCondensed => Stretch::SemiCondensed,
                FontStretch::Normal => Stretch::Normal,
                FontStretch::SemiExpanded => Stretch::SemiExpanded,
                FontStretch::Expanded => Stretch::Expanded,
                FontStretch::ExtraExpanded => Stretch::ExtraExpanded,
                FontStretch::UltraExpanded => Stretch::UltraExpanded,
            },
            style: match font.style() {
                FontStyle::Normal => Style::Normal,
                FontStyle::Italic => Style::Italic,
                FontStyle::Oblique => Style::Oblique,
            },
        };
        faces.db.query(&query).and_then(|id| faces.key(id))
    }

    fn select_fallback(&self, c: char, _: &usvg::Font, used: &[FontKey]) -> Option<FontKey> {
        self.fallback_key(c, used)
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let faces = faces();
        let face = faces.db.face(faces.id(key)?)?;
        let data: Data = match &face.source {
            Source::Binary(data) => Arc::clone(data),
            _ => Arc::new(faces.db.with_face_data(face.id, |data, _| data.to_vec())?),
        };
        Some(FontData {
            data,
            index: face.index,
        })
    }
}
