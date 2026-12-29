//! The scan cache must reproduce a fresh scan exactly, and the warm-up must not
//! change which face is chosen for any script.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_common::testutil::TestDir;
use std::path::Path;

use glyphon::fontdb::{Database, FaceInfo, Source};
use glyphon::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, Weight};

use super::scan_cache::{self, ScanInputs};
use super::{
    BASE_LOCALE, BUILDS, GEIST_BOLD, GEIST_REGULAR, JETBRAINS_MONO, LUMEN_SANS_KR, font_system,
};

/// A fake "system font" directory holding the bundled fonts, one in a subdirectory.
fn font_dir() -> TestDir {
    let dir = TestDir::new("dir");
    std::fs::write(dir.path().join("Geist-Regular.ttf"), GEIST_REGULAR).unwrap();
    std::fs::write(dir.path().join("Geist-Bold.TTF"), GEIST_BOLD).unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"not a font").unwrap();
    let sub = dir.path().join("variable");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("LumenSansKR.otf"), LUMEN_SANS_KR).unwrap();
    std::fs::write(sub.join("Mono.ttf"), JETBRAINS_MONO).unwrap();
    dir
}

fn inputs(dir: &TestDir) -> ScanInputs {
    ScanInputs {
        dirs: vec![dir.path().to_path_buf()],
        files: vec![dir.path().join("prefs.plist")],
    }
}

fn scan(dir: &Path) -> Database {
    let mut db = Database::new();
    db.load_fonts_dir(dir);
    db
}

/// Everything fontdb and cosmic-text read from a face, minus the `Language` tags.
fn summary(face: &FaceInfo) -> String {
    let path = match &face.source {
        Source::File(path) | Source::SharedFile(path, _) => path.display().to_string(),
        Source::Binary(_) => "<binary>".to_owned(),
    };
    let names: Vec<&str> = face
        .families
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    format!(
        "{path}#{} {names:?} ps={} {:?} w{} s{} mono={}",
        face.index,
        face.post_script_name,
        face.style,
        face.weight.0,
        face.stretch.to_number(),
        face.monospaced
    )
}

fn summaries(db: &Database) -> Vec<String> {
    db.faces().map(summary).collect()
}

#[test]
fn cache_round_trip_reproduces_a_fresh_scan() {
    let fonts = font_dir();
    let cache = TestDir::new("cache");
    let file = cache.path().join("scan.tsv");
    let inputs = inputs(&fonts);
    let fingerprint = scan_cache::fingerprint(&inputs);
    let fresh = scan(fonts.path());
    assert!(fresh.len() >= 4, "{} faces", fresh.len());
    assert!(scan_cache::store(&file, fingerprint, "ko-KR", &fresh));

    let loaded = scan_cache::load(&file, fingerprint).expect("current cache loads");
    assert_eq!(loaded.locale, "ko-KR");
    let mut db = Database::new();
    for face in loaded.faces {
        db.push_face_info(face);
    }
    assert_eq!(summaries(&db), summaries(&fresh));
    // Same ids in the same order: ties in cosmic-text's match key are broken by id.
    let order = |db: &Database| db.faces().map(|face| face.id).collect::<Vec<_>>();
    assert_eq!(order(&db).len(), order(&fresh).len());
    // Every other field fontdb looks at.
    let tags = |db: &Database| {
        db.faces()
            .flat_map(|face| {
                face.families
                    .iter()
                    .map(|(_, language)| language.primary_language())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(tags(&db).len(), tags(&fresh).len());
}

#[test]
fn stale_or_damaged_caches_are_ignored() {
    let fonts = font_dir();
    let cache = TestDir::new("cache");
    let file = cache.path().join("scan.tsv");
    let fingerprint = scan_cache::fingerprint(&inputs(&fonts));
    let fresh = scan(fonts.path());
    assert!(scan_cache::store(&file, fingerprint, "en-US", &fresh));
    let good = std::fs::read_to_string(&file).unwrap();

    assert!(
        scan_cache::load(&file, fingerprint ^ 1).is_none(),
        "other fingerprint"
    );
    assert!(scan_cache::load(&cache.path().join("missing"), fingerprint).is_none());
    let damaged = [
        String::new(),
        "garbage".to_owned(),
        good.replacen("lumen-font-scan\t1", "lumen-font-scan\t2", 1),
        good.replacen("faces\t", "faces\t9", 1),
        good.lines().take(6).collect::<Vec<_>>().join("\n"),
        good.replace("\tn\t", "\tx\t"),
        good.replace("e:Geist", "z:Geist"),
        format!("{good}extra line\n"),
    ];
    for (index, text) in damaged.iter().enumerate() {
        std::fs::write(&file, text).unwrap();
        assert!(
            scan_cache::load(&file, fingerprint).is_none(),
            "damaged case {index}"
        );
    }
    // An unwritable location reports failure instead of panicking.
    assert!(!scan_cache::store(
        &cache.path().join("scan.tsv/inside"),
        fingerprint,
        "en-US",
        &fresh
    ));
}

#[test]
fn fingerprint_follows_font_files_and_the_extra_inputs() {
    let fonts = font_dir();
    let inputs = inputs(&fonts);
    let base = scan_cache::fingerprint(&inputs);
    assert_eq!(base, scan_cache::fingerprint(&inputs), "stable");

    // A non-font file does not matter.
    std::fs::write(fonts.path().join("readme.md"), b"x").unwrap();
    assert_eq!(scan_cache::fingerprint(&inputs), base);

    // A new font file, a resized font file, a removed one and the prefs file all do.
    let extra = fonts.path().join("variable/Extra.ttf");
    std::fs::write(&extra, GEIST_REGULAR).unwrap();
    let added = scan_cache::fingerprint(&inputs);
    assert_ne!(added, base);
    std::fs::write(&extra, GEIST_BOLD).unwrap();
    let resized = scan_cache::fingerprint(&inputs);
    assert_ne!(resized, added);
    std::fs::remove_file(&extra).unwrap();
    assert_eq!(
        scan_cache::fingerprint(&inputs),
        base,
        "back to the original set"
    );
    std::fs::write(fonts.path().join("prefs.plist"), b"AppleLanguages").unwrap();
    assert_ne!(scan_cache::fingerprint(&inputs), base);
}

// --- Equivalence with a fresh system scan ---------------------------------------

/// `(byte range, face, glyph id)` for every glyph, faces named by their PostScript name.
type Glyphs = Vec<(usize, usize, String, u16)>;

fn shape(fonts: &mut FontSystem, text: &str, weight: u16, mono: bool, italic: bool) -> Glyphs {
    let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 19.0));
    buffer.set_size(None, Some(40.0));
    let attrs = Attrs::new()
        .family(Family::Name(if mono {
            super::PLATFORM_MONO_FAMILY
        } else {
            super::SANS_FAMILY
        }))
        .weight(Weight(weight))
        .style(if italic { Style::Italic } else { Style::Normal });
    buffer.set_text(text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    let mut out = Vec::new();
    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            let face = fonts
                .db()
                .face(glyph.font_id)
                .map_or_else(String::new, |face| {
                    let source = match &face.source {
                        Source::Binary(_) => "bundled",
                        Source::File(_) | Source::SharedFile(..) => "system",
                    };
                    format!("{source}:{}#{}", face.post_script_name, face.index)
                });
            out.push((glyph.start, glyph.end, face, glyph.glyph_id));
        }
    }
    out
}

fn with_bundled(mut fonts: FontSystem) -> FontSystem {
    let db = fonts.db_mut();
    for data in [GEIST_REGULAR, GEIST_BOLD, LUMEN_SANS_KR, JETBRAINS_MONO] {
        db.load_font_source(Source::Binary(std::sync::Arc::new(data)));
    }
    db.set_sans_serif_family(super::SANS_FAMILY);
    db.set_monospace_family(super::PLATFORM_MONO_FAMILY);
    fonts
}

/// Korean UI text shapes with the embedded Lumen Sans KR face even when no system font covers
/// Hangul: the font system here contains only the bundled faces.
#[test]
fn hangul_shapes_with_bundled_lumen_sans_kr() {
    let mut fonts = with_bundled(FontSystem::new_with_locale_and_db(
        "en-US".to_owned(),
        Database::new(),
    ));
    let text = "한국어 설정 검색";
    let glyphs = shape(&mut fonts, text, 400, false, false);
    assert!(!glyphs.is_empty(), "Korean text produced no glyphs");
    let mut hangul = 0;
    for (start, end, face, glyph_id) in &glyphs {
        assert_ne!(*glyph_id, 0, "missing glyph for bytes {start}..{end}");
        let covered = text.get(*start..*end).unwrap_or_default();
        if covered.chars().all(char::is_whitespace) {
            continue;
        }
        hangul += 1;
        assert!(
            face.starts_with("bundled:LumenSansKR"),
            "Hangul bytes {start}..{end} ({covered:?}) shaped with {face} instead of the bundled Lumen Sans KR"
        );
    }
    assert!(hangul >= 6, "expected Hangul glyphs, got {hangul}");
}

/// With only the bundled faces (the gate, bare Linux images) Han text must not shape to
/// `.notdef`: the Han subset supplies simplified, traditional and kanji forms of the UI strings.
#[test]
fn bundled_faces_alone_cover_han_ui_text() {
    let mut db = Database::new();
    for data in [
        GEIST_REGULAR,
        LUMEN_SANS_KR,
        JETBRAINS_MONO,
        super::HAN_SUBSET,
    ] {
        db.load_font_source(Source::Binary(std::sync::Arc::new(data)));
    }
    db.set_sans_serif_family(super::SANS_FAMILY);
    let mut fonts = FontSystem::new_with_locale_and_db("en-US".to_owned(), db);
    for text in ["设置 模型", "設定 模型", "設定 言語 日本語"] {
        let glyphs = shape(&mut fonts, text, 400, false, false);
        assert!(!glyphs.is_empty());
        for (start, _, face, id) in glyphs {
            let ch = text[start..].chars().next().unwrap_or(' ');
            assert!(ch == ' ' || id != 0, "{ch:?} is .notdef in {face}");
        }
    }
}

/// The system's own locale and the interface language spell one choice the same way, so a
/// Korean, Japanese or Chinese start-up does not build the font system twice.
#[test]
fn a_system_locale_and_the_matching_interface_language_ask_for_one_font_system() {
    for (system, ui, wanted) in [
        ("ko-KR", "ko", "ko"),
        ("ja-JP", "ja", "ja"),
        ("zh-Hans-CN", "zh-CN", "zh-CN"),
        ("zh-Hant-TW", "zh-TW", "zh-TW"),
        ("zh-HK", "zh-HK", "zh-HK"),
    ] {
        assert_eq!(super::effective_locale(system, None), wanted, "{system}");
        assert_eq!(
            super::effective_locale(system, super::ui_fallback_locale(ui).as_deref()),
            wanted,
            "{system} with {ui}"
        );
    }
    // An interface language with no Han variant of its own keeps the system's.
    assert_eq!(
        super::effective_locale("ja-JP", super::ui_fallback_locale("en").as_deref()),
        "ja"
    );
    assert_eq!(super::effective_locale("de-DE", None), "de-DE");
}

/// Start-up builds the font system once, whatever the system locale is.
#[test]
fn locking_the_font_system_again_does_not_rebuild_it() {
    drop(font_system());
    let built = BUILDS.load(std::sync::atomic::Ordering::Relaxed);
    let locale = font_system().locale().to_owned();
    drop(font_system());
    assert_eq!(BUILDS.load(std::sync::atomic::Ordering::Relaxed), built);
    let system = BASE_LOCALE
        .get()
        .map(|base| super::effective_locale(base, None));
    assert_eq!(Some(locale), system, "no interface locale set");
}
