//! Bundled fonts and the single process-wide [`FontSystem`].
//!
//! Measuring and rendering must shape with identical fonts, and building a
//! `FontSystem` (system font scan + per-weight face matching) is the most
//! expensive step of a cold start, so there is exactly one, shared by
//! [`crate::text`] and the [`crate::Renderer`]. Two things keep that start cheap
//! without changing which face is ever picked:
//!
//! * the system scan is reloaded from [`scan_cache`] when no font file changed;
//! * every system face's data is mapped once up front, on up to eight threads when the
//!   scan comes from the cache ([`share_face_data`]; [`warm_face_data`] on one thread
//!   otherwise; a cold start measured 117 -> 14 ms in `font_build_bench`, release).
//!   cosmic-text decides each face's eligibility for a requested weight by
//!   opening the face's file (`FontMatchKey::new`), once per face and distinct
//!   weight, unless the file is already mapped; with ~1,000 faces that is
//!   ~200 ms per weight.

mod scan_cache;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};

use glyphon::fontdb::{Database, FaceInfo, Source, Weight};
use glyphon::{Family, FontSystem};

const GEIST_REGULAR: &[u8] = include_bytes!("../../../../assets/fonts/Geist-Regular.ttf");
const GEIST_MEDIUM: &[u8] = include_bytes!("../../../../assets/fonts/Geist-Medium.ttf");
const GEIST_SEMIBOLD: &[u8] = include_bytes!("../../../../assets/fonts/Geist-SemiBold.ttf");
const GEIST_BOLD: &[u8] = include_bytes!("../../../../assets/fonts/Geist-Bold.ttf");
/// Hangul face: a subset of Pretendard 1.3.9, renamed as the OFL requires of a modified
/// version. `scripts/ci/subset_font.py` builds it.
const LUMEN_SANS_KR: &[u8] = include_bytes!("../../../../assets/fonts/LumenSansKR-Variable.ttf");
/// Noto Sans SC subset (OFL): the CJK ideographs the shipped overlays use plus GB 2312 level 1.
/// The last-resort Han face when no system CJK font exists (gate renders, bare Linux images).
const HAN_SUBSET: &[u8] = include_bytes!("../../../../assets/fonts/NotoSansSC-HanSubset.otf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf");

#[cfg(target_os = "macos")]
const PLATFORM_MONO_FAMILY: &str = "Menlo";
#[cfg(not(target_os = "macos"))]
const PLATFORM_MONO_FAMILY: &str = "JetBrains Mono";
const BUNDLED_MONO_FAMILY: &str = "JetBrains Mono";

const SANS_FAMILY: &str = "Geist";

/// True when only the bundled fonts may be used: the `bundled-fonts-only` cargo feature
/// (test builds) or `LUMEN_FONTS=bundled` in the environment (the regression gate). The
/// system fonts are not scanned, so text measures identically on every machine and OS.
fn bundled_only() -> bool {
    static BUNDLED_ONLY: OnceLock<bool> = OnceLock::new();
    *BUNDLED_ONLY.get_or_init(|| {
        // The renderer's own unit tests exercise system fonts (fallback, bidi), so the
        // feature, which the app enables for its tests, does not apply to them.
        #[expect(
            clippy::disallowed_methods,
            reason = "a renderer switch, not a login variable"
        )]
        let bundled = std::env::var_os("LUMEN_FONTS").is_some_and(|value| value == "bundled");
        (cfg!(feature = "bundled-fonts-only") && !cfg!(test)) || bundled
    })
}

fn mono_family() -> &'static str {
    if bundled_only() {
        BUNDLED_MONO_FAMILY
    } else {
        PLATFORM_MONO_FAMILY
    }
}

/// Installed interface faces of each platform, best first.
const SYSTEM_UI_FAMILIES: [&str; 7] = [
    ".SF NS",
    "Helvetica Neue",
    "Segoe UI",
    "Cantarell",
    "Ubuntu",
    "Noto Sans",
    "DejaVu Sans",
];
static SYSTEM_UI: AtomicBool = AtomicBool::new(false);

/// Draw proportional interface text in the platform's own face instead of Geist.
pub fn set_system_ui_font(on: bool) {
    SYSTEM_UI.store(on, Ordering::Relaxed);
}

/// The system face that stands in for the default proportional font, when chosen and installed.
/// Measure and shape caches key on this name, so switching never reuses the other face.
pub(crate) fn ui_family_override() -> Option<&'static str> {
    static FOUND: OnceLock<Option<&'static str>> = OnceLock::new();
    if !SYSTEM_UI.load(Ordering::Relaxed) || bundled_only() {
        return None;
    }
    *FOUND.get_or_init(|| {
        let fonts = font_system();
        SYSTEM_UI_FAMILIES.into_iter().find(|wanted| {
            fonts
                .db()
                .faces()
                .any(|face| face.families.iter().any(|(known, _)| known == wanted))
        })
    })
}

/// The UI font family for proportional or monospaced text.
pub(crate) fn family(mono: bool) -> Family<'static> {
    Family::Name(if mono { mono_family() } else { SANS_FAMILY })
}

/// A named family when the font system knows it, else the default mono/proportional face.
pub(crate) fn family_for<'a>(fonts: &FontSystem, mono: bool, name: Option<&'a str>) -> Family<'a> {
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
        return family(mono);
    };
    if fonts
        .db()
        .faces()
        .any(|face| face.families.iter().any(|(known, _)| known == name))
    {
        Family::Name(name)
    } else {
        Family::Name(if mono { mono_family() } else { SANS_FAMILY })
    }
}

/// The CJK fallback locale of a language tag, spelled as cosmic-text matches it: Japanese Han
/// glyph variants, Hong Kong forms for `-HK`, Traditional Chinese for `zh-Hant`/`zh-TW`/
/// `zh-MO`, Simplified Chinese for `zh` and Korean for `ko`. `None` for every other language.
fn ui_fallback_locale(tag: &str) -> Option<String> {
    let lower = tag.trim().to_ascii_lowercase();
    if lower.starts_with("ja") {
        return Some("ja".to_owned());
    }
    if lower.starts_with("ko") {
        return Some("ko".to_owned());
    }
    if lower.starts_with("zh") {
        if lower.contains("-hk") {
            return Some("zh-HK".to_owned());
        }
        let traditional = lower.contains("hant") || lower.contains("-tw") || lower.contains("-mo");
        return Some(if traditional { "zh-TW" } else { "zh-CN" }.to_owned());
    }
    None
}

/// The fallback locale cosmic-text uses for Han unification and script fallback lists: the
/// interface language's, else the system's in the same spelling (`ko-KR` is `ko`).
pub(crate) fn effective_locale(system: &str, ui: Option<&str>) -> String {
    ui.map(str::to_owned)
        .or_else(|| ui_fallback_locale(system))
        .unwrap_or_else(|| system.to_owned())
}

static BASE_LOCALE: OnceLock<String> = OnceLock::new();
static UI_LOCALE: Mutex<Option<String>> = Mutex::new(None);

/// Follow the interface language for CJK font fallback selection.
///
/// The bundled fonts cover Latin, Korean and symbols plus a small Han subset; the full Han
/// glyph set comes from the system font scan. cosmic-text picks the Han variant from the `FontSystem` locale, so a Japanese or
/// Chinese interface switches the fallback locale (`ja`, `zh-CN`, `zh-TW`) even when the
/// operating system language is different. Changing it rebuilds the font system once, on the
/// next layout.
pub fn set_ui_locale(tag: &str) {
    let wanted = ui_fallback_locale(tag);
    if let Ok(mut guard) = UI_LOCALE.lock() {
        *guard = wanted;
    }
}

/// A `FontSystem` with the system fonts only: reloaded from the scan cache when it
/// is current, else scanned (and cached for the next start).
fn system_fonts(target: Option<&str>) -> FontSystem {
    if bundled_only() {
        let base = "en-US";
        let _ = BASE_LOCALE.set(base.to_owned());
        let locale = effective_locale(base, target);
        return FontSystem::new_with_locale_and_db(locale, Database::new());
    }
    let inputs = scan_cache::ScanInputs::system(scan_cache::home_dir().as_deref());
    let Some(path) = scan_cache::cache_file().filter(|_| !inputs.is_empty()) else {
        let fonts = FontSystem::new();
        let base = fonts.locale().to_owned();
        let _ = BASE_LOCALE.set(base.clone());
        let locale = effective_locale(&base, target);
        if locale == base {
            return fonts;
        }
        let (_, db) = fonts.into_locale_and_db();
        return FontSystem::new_with_locale_and_db(locale, db);
    };
    // Fingerprint first: a font installed during the scan then invalidates the
    // cache written below instead of being missed by it.
    let fingerprint = scan_cache::fingerprint(&inputs);
    if let Some(scan) = scan_cache::load(&path, fingerprint) {
        let _ = BASE_LOCALE.set(scan.locale.clone());
        let locale = effective_locale(&scan.locale, target);
        return from_scan(scan, locale);
    }
    let fonts = FontSystem::new();
    let base = fonts.locale().to_owned();
    scan_cache::store(&path, fingerprint, &base, fonts.db());
    let _ = BASE_LOCALE.set(base.clone());
    let locale = effective_locale(&base, target);
    if locale == base {
        return fonts;
    }
    let (_, db) = fonts.into_locale_and_db();
    FontSystem::new_with_locale_and_db(locale, db)
}

/// `FontSystem::new()` without the scan: same generic-family defaults, same
/// platform fallback, locale captured when the scan was cached.
fn from_scan(scan: scan_cache::CachedScan, locale: String) -> FontSystem {
    let mut faces = scan.faces;
    share_face_data(&mut faces, &locale);
    let mut db = Database::new();
    for face in faces {
        db.push_face_info(face);
    }
    // The generic family names `FontSystem::new()` installs before it builds the system.
    db.set_monospace_family("Noto Sans Mono");
    db.set_sans_serif_family("Open Sans");
    db.set_serif_family("DejaVu Serif");
    FontSystem::new_with_locale_and_db(locale, db)
}

/// Map every font file once, spread over a few threads, and point each face at the
/// shared mapping. This is [`warm_face_data`] for a face list that is not a
/// `FontSystem` yet: the ~500 files are opened and parsed on all cores instead of
/// one, and the real `FontSystem` is then built from faces that already own their
/// data, so its own scan of the monospace faces reads memory only. Each worker
/// maps whole files (every face of a file in one shard), so no file is mapped twice.
/// Faces and their order are unchanged; only `source` differs.
fn share_face_data(faces: &mut [FaceInfo], locale: &str) {
    let mut by_path: HashMap<PathBuf, usize> = HashMap::new();
    let mut shards: Vec<Database> = Vec::new();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 8);
    shards.resize_with(workers, Database::new);
    for face in faces.iter() {
        let (Source::File(path) | Source::SharedFile(path, _)) = &face.source else {
            continue;
        };
        if by_path.contains_key(path) {
            continue;
        }
        let shard = by_path.len() % workers;
        by_path.insert(path.clone(), shard);
        if let Some(db) = shards.get_mut(shard) {
            db.push_face_info(face.clone());
        }
    }
    let mapped: HashMap<PathBuf, Source> = std::thread::scope(|scope| {
        let handles: Vec<_> = shards
            .into_iter()
            .map(|db| {
                scope.spawn(move || {
                    let mut fonts = FontSystem::new_with_locale_and_db(locale.to_owned(), db);
                    warm_face_data(&mut fonts);
                    fonts
                        .db()
                        .faces()
                        .filter_map(|face| match &face.source {
                            Source::SharedFile(path, _) => {
                                Some((path.clone(), face.source.clone()))
                            }
                            Source::File(_) | Source::Binary(_) => None,
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .flatten()
            .collect()
    });
    for face in faces {
        if let Source::File(path) = &face.source
            && let Some(source) = mapped.get(path)
        {
            face.source = source.clone();
        }
    }
}

/// Map every font file that is not mapped yet (via the first face of each file).
/// `get_font` swaps a face's `Source::File` for a shared mapping, after which
/// cosmic-text's per-weight eligibility check reads it from memory instead of
/// opening the file. Faces already `Source::SharedFile` (mapped by
/// [`share_face_data`] when the scan came from the cache) are skipped: calling
/// `get_font` on them would parse the face again and throw the `Font` away.
fn warm_face_data(fonts: &mut FontSystem) {
    let mut seen = HashSet::new();
    let first_per_file: Vec<_> = fonts
        .db()
        .faces()
        .filter_map(|face| match &face.source {
            Source::File(path) => seen.insert(path.clone()).then_some(face.id),
            Source::SharedFile(..) | Source::Binary(_) => None,
        })
        .collect();
    for id in first_per_file {
        let _ = fonts.get_font(id, Weight::NORMAL);
    }
}

/// Whether the scanned system fonts already include a family with Han glyphs.
fn has_system_han(db: &Database) -> bool {
    const HAN_FAMILIES: &[&str] = &[
        "pingfang",
        "hiragino",
        "heiti",
        "songti",
        "stheiti",
        "yu gothic",
        "yu mincho",
        "meiryo",
        "ms gothic",
        "microsoft yahei",
        "microsoft jhenghei",
        "simsun",
        "simhei",
        "malgun",
        "noto sans cjk",
        "noto serif cjk",
        "noto sans sc",
        "noto sans tc",
        "noto sans jp",
        "source han",
        "wenquanyi",
        "droid sans fallback",
        "unifont",
        "apple sd gothic",
    ];
    db.faces().any(|face| {
        face.families.iter().any(|(name, _)| {
            let lower = name.to_lowercase();
            HAN_FAMILIES.iter().any(|known| lower.contains(known))
        })
    })
}

/// Font systems built by this process.
#[cfg(test)]
static BUILDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn build(target: Option<&str>) -> FontSystem {
    #[cfg(test)]
    BUILDS.fetch_add(1, Ordering::Relaxed);
    let mut fonts = system_fonts(target);
    let db = fonts.db_mut();
    for data in [
        GEIST_REGULAR,
        GEIST_MEDIUM,
        GEIST_SEMIBOLD,
        GEIST_BOLD,
        LUMEN_SANS_KR,
        JETBRAINS_MONO,
    ] {
        db.load_font_source(Source::Binary(Arc::new(data)));
    }
    if bundled_only() || !has_system_han(db) {
        db.load_font_source(Source::Binary(Arc::new(HAN_SUBSET)));
    }
    db.set_sans_serif_family(SANS_FAMILY);
    db.set_monospace_family(mono_family());
    warm_face_data(&mut fonts);
    fonts
}

/// The fallback locale the interface language asks for, if it differs from the system's.
fn ui_locale() -> Option<String> {
    UI_LOCALE.lock().ok().and_then(|guard| guard.clone())
}

fn shared() -> &'static Mutex<FontSystem> {
    static FONTS: OnceLock<Mutex<FontSystem>> = OnceLock::new();
    FONTS.get_or_init(|| Mutex::new(build(ui_locale().as_deref())))
}

/// Lock the shared font system. Never hold the guard across a call that may
/// lock it again (`measure_text*`). A panic while holding the lock poisons
/// the mutex; the font system is a cache of immutable facts, so it keeps serving.
///
/// When the interface language changed the CJK fallback locale, the font system is rebuilt
/// once from the cached scan so Han glyph variants follow the interface language.
pub(crate) fn font_system() -> MutexGuard<'static, FontSystem> {
    // The first build is what learns the system locale: compare only after it, or a system
    // that is not `en-US` builds the whole font system three times at start-up.
    let mut guard = shared().lock().unwrap_or_else(PoisonError::into_inner);
    let base = BASE_LOCALE.get().map_or("en-US", String::as_str);
    let desired = effective_locale(base, ui_locale().as_deref());
    if guard.locale() != desired {
        *guard = build(Some(&desired));
    }
    guard
}

/// Start building the font system on a background thread. Hosts call this first
/// thing so the scan overlaps window and GPU setup; the first `font_system()`
/// caller then waits only for what is left. Repeat calls do not spawn more threads.
pub fn prewarm_fonts() {
    static PREWARM: Once = Once::new();
    PREWARM.call_once(|| {
        #[cfg(test)]
        PREWARM_SPAWNS.fetch_add(1, Ordering::Relaxed);
        let _ = std::thread::Builder::new()
            .name("lumen-fonts".into())
            .spawn(|| drop(font_system()));
    });
}

#[cfg(test)]
static PREWARM_SPAWNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(test)]
mod tests;
