//! Host services the app logic needs but must not link a backend for: the OS clipboard and
//! text measurement. The host (`lumen_framework::run`, `lumen_framework::install_host_services`) installs the real
//! ones; with none installed the clipboard reports failure and measurement uses a fixed-ratio
//! estimate, so logic crates stay deterministic in unit tests.
//!
//! Text measurement has one process-wide cache per thread, shared by layout, paint, hit testing
//! and accessibility. The renderer and the app's layout both enter through
//! [`measure_text_cached_with`], so a string shaped for layout is not shaped again for paint.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

/// Write access to the OS clipboard.
pub trait Clipboard: Send + Sync {
    /// Replace the clipboard text. Returns false when the clipboard is unavailable.
    fn set_text(&self, text: &str) -> bool;

    /// The clipboard's text, if it holds any. Hosts that cannot read return `None`.
    fn text(&self) -> Option<String> {
        None
    }
}

/// Text-width measurement with the host's fonts and shaping.
pub trait TextMeasure: Send + Sync {
    /// Width in logical pixels of `text` at `size`, monospace or proportional, regular or bold.
    fn width(&self, text: &str, size: f32, mono: bool, bold: bool) -> f32;

    /// Width at an exact font weight. The default maps regular/bold only.
    fn width_weight(&self, text: &str, size: f32, mono: bool, weight: u16) -> f32 {
        self.width(text, size, mono, weight >= 600)
    }

    /// Width in a named font family at an exact weight. Hosts that cannot
    /// resolve the family fall back to the default ``mono`` / proportional face.
    fn width_family(&self, text: &str, size: f32, mono: bool, weight: u16, family: &str) -> f32 {
        let _ = family;
        self.width_weight(text, size, mono, weight)
    }
}

static CLIPBOARD: RwLock<Option<Arc<dyn Clipboard>>> = RwLock::new(None);
static MEASURE: RwLock<Option<Arc<dyn TextMeasure>>> = RwLock::new(None);
/// Bumped when fonts change: every thread's cache notices on its next call.
static MEASURE_EPOCH: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Per-thread `(scale bits, theme revision)` that measurement runs under.
    static MEASURE_CONTEXT: Cell<(u32, u64)> = const { Cell::new((1.0_f32.to_bits(), 0)) };
    /// True while an outer cache miss is calling the host measurer, which is
    /// the renderer and would otherwise re-enter the same cache.
    static MEASURING: Cell<bool> = const { Cell::new(false) };
    static CACHE: RefCell<MeasureCache> = RefCell::new(MeasureCache::new());
}

/// Entries per generation. Two generations keep one full frame and the one
/// before it alive; 20k distinct candidates fit in one.
pub const MEASURE_GENERATION_CAP: usize = 1 << 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MeasureKey {
    text: u64,
    len: usize,
    size: u32,
    mono: bool,
    weight: u16,
    /// FNV-1a of the family name, `0` for the default face.
    family: u64,
    scale: u32,
    theme: u64,
}

/// Cheap mixing hasher for cache keys made of small integers and already-hashed content
/// (SipHash is wasted on them). Not for keys an attacker can choose freely.
#[derive(Debug, Default)]
pub struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u8(byte);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.write_u64(u64::from(value));
    }

    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }
}

type KeyMap = HashMap<MeasureKey, f32, BuildHasherDefault<KeyHasher>>;

#[derive(Default)]
struct Generations {
    current: KeyMap,
    previous: KeyMap,
}

impl Generations {
    fn get(&mut self, key: &MeasureKey) -> Option<f32> {
        if let Some(width) = self.current.get(key) {
            return Some(*width);
        }
        let width = self.previous.remove(key)?;
        self.insert(*key, width);
        Some(width)
    }

    /// Insert; returns true when a generation was dropped to make room.
    fn insert(&mut self, key: MeasureKey, width: f32) -> bool {
        let rotated = self.current.len() >= MEASURE_GENERATION_CAP;
        if rotated {
            self.previous = std::mem::take(&mut self.current);
        }
        self.current.insert(key, width);
        rotated
    }

    fn len(&self) -> usize {
        self.current.len() + self.previous.len()
    }

    fn clear(&mut self) {
        self.current.clear();
        self.previous.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CacheStats {
    hits: u64,
    misses: u64,
    evictions: u64,
}

struct MeasureCache {
    generations: Generations,
    stats: CacheStats,
    epoch: u64,
    context: (u32, u64),
}

impl MeasureCache {
    fn new() -> Self {
        Self {
            generations: Generations::default(),
            stats: CacheStats::default(),
            epoch: text_measure_epoch(),
            context: MEASURE_CONTEXT.with(Cell::get),
        }
    }

    /// Drop entries when the font epoch or the scale/theme context changed.
    fn sync_context(&mut self) {
        let epoch = text_measure_epoch();
        let context = MEASURE_CONTEXT.with(Cell::get);
        if self.epoch != epoch || self.context != context {
            self.generations.clear();
            self.epoch = epoch;
            self.context = context;
        }
    }

    fn get(&mut self, key: &MeasureKey) -> Option<f32> {
        self.sync_context();
        match self.generations.get(key) {
            Some(width) => {
                self.stats.hits += 1;
                Some(width)
            }
            None => {
                self.stats.misses += 1;
                None
            }
        }
    }

    fn insert(&mut self, key: MeasureKey, width: f32) {
        if self.generations.insert(key, width) {
            self.stats.evictions += 1;
        }
    }
}

/// Invalidate every thread's text-measure cache (font change).
pub fn invalidate_text_measure() {
    MEASURE_EPOCH.fetch_add(1, Ordering::Release);
}

/// Current invalidation epoch.
pub fn text_measure_epoch() -> u64 {
    MEASURE_EPOCH.load(Ordering::Acquire)
}

/// Set the scale/theme revision measurement runs under. Layout and the
/// renderer must use the same context so their widths share entries.
pub fn set_text_measure_context(scale: f32, theme_revision: u64) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    MEASURE_CONTEXT.with(|context| context.set((scale.to_bits(), theme_revision)));
}

fn fnv(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The process-wide text-measurement cache of the calling thread.
///
/// Layout, the renderer, hit testing and accessibility all share this cache:
/// measuring a string through one path makes every later measurement of the
/// same string a hit, whatever the caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextMeasureCache;

impl TextMeasureCache {
    /// `(hits, misses, entries)` of this thread's cache.
    #[must_use]
    pub fn stats() -> (u64, u64, usize) {
        CACHE.with(|cache| {
            let cache = cache.borrow();
            (
                cache.stats.hits,
                cache.stats.misses,
                cache.generations.len(),
            )
        })
    }

    /// Drop every cached width of this thread (the epoch also clears it lazily).
    pub fn clear() {
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.generations.clear();
        });
    }

    /// Reset this thread's counters; the entries stay.
    pub fn reset_stats() {
        CACHE.with(|cache| cache.borrow_mut().stats = CacheStats::default());
    }

    /// Times this thread's cache dropped a generation to stay bounded.
    #[must_use]
    pub fn evictions() -> u64 {
        CACHE.with(|cache| cache.borrow().stats.evictions)
    }
}

/// Resets the re-entrancy guard even when shaping panics.
struct MeasuringGuard;

impl MeasuringGuard {
    fn enter() -> Self {
        MEASURING.with(|flag| flag.set(true));
        Self
    }
}

impl Drop for MeasuringGuard {
    fn drop(&mut self) {
        MEASURING.with(|flag| flag.set(false));
    }
}

/// Measure through the shared cache. `shape` must produce the width for a
/// miss and is called at most once per distinct key and context.
///
/// The `shape` closure runs with the re-entrancy guard set: the host's
/// measurer is the renderer, which calls this same function, and it must shape
/// directly instead of recursing into the cache.
pub fn measure_text_cached_with(
    text: &str,
    size: f32,
    mono: bool,
    weight: u16,
    shape: impl FnOnce() -> f32,
) -> f32 {
    measure_text_cached_with_family(text, size, mono, weight, None, shape)
}

/// Like [`measure_text_cached_with`] in a named font family. `None` or an empty
/// name uses the default face and hashes to the same key as the family-less call.
pub fn measure_text_cached_with_family(
    text: &str,
    size: f32,
    mono: bool,
    weight: u16,
    family: Option<&str>,
    shape: impl FnOnce() -> f32,
) -> f32 {
    if MEASURING.with(Cell::get) {
        return shape();
    }
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        1.0
    };
    let (scale, theme) = MEASURE_CONTEXT.with(Cell::get);
    let family = family.filter(|name| !name.is_empty()).map_or(0, fnv);
    let key = MeasureKey {
        text: fnv(text),
        len: text.len(),
        size: size.to_bits(),
        mono,
        weight,
        family,
        scale,
        theme,
    };
    if let Some(width) = CACHE.with(|cache| cache.borrow_mut().get(&key)) {
        return width;
    }
    let width = {
        let _guard = MeasuringGuard::enter();
        shape()
    };
    CACHE.with(|cache| cache.borrow_mut().insert(key, width));
    width
}

/// Replace the process-wide clipboard service.
pub fn install_clipboard(clipboard: Arc<dyn Clipboard>) {
    *CLIPBOARD.write().unwrap_or_else(PoisonError::into_inner) = Some(clipboard);
}

/// Replace the process-wide text-measure service.
pub fn install_text_measure(measure: Arc<dyn TextMeasure>) {
    *MEASURE.write().unwrap_or_else(PoisonError::into_inner) = Some(measure);
    // A different measurement implementation may shape differently.
    invalidate_text_measure();
}

/// Copy `text` to the OS clipboard. False when no clipboard is installed or it is unavailable.
pub fn set_clipboard(text: &str) -> bool {
    let installed = CLIPBOARD
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(Arc::clone);
    installed.is_some_and(|clipboard| clipboard.set_text(text))
}

/// The OS clipboard's text through the installed service. `None` when there is
/// no clipboard, it is unavailable or holds no text.
pub fn clipboard_text() -> Option<String> {
    let installed = CLIPBOARD
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(Arc::clone);
    installed.and_then(|clipboard| clipboard.text())
}

/// Whether a font engine answers measurements (otherwise they are estimates).
#[must_use]
pub fn has_text_measure() -> bool {
    MEASURE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

fn measure_direct(text: &str, size: f32, mono: bool, weight: u16) -> f32 {
    let installed = MEASURE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(Arc::clone);
    match installed {
        Some(measure) => measure.width_weight(text, size, mono, weight),
        None => {
            let bold = weight >= 600;
            let ratio = if mono { 0.6 } else { 0.5 } + if bold { 0.05 } else { 0.0 };
            text.chars().count() as f32 * size * ratio
        }
    }
}

fn measure_direct_family(
    text: &str,
    size: f32,
    mono: bool,
    weight: u16,
    family: Option<&str>,
) -> f32 {
    match family.filter(|name| !name.is_empty()) {
        Some(name) => {
            let installed = MEASURE
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .map(Arc::clone);
            match installed {
                Some(measure) => measure.width_family(text, size, mono, weight, name),
                None => measure_direct(text, size, mono, weight),
            }
        }
        None => measure_direct(text, size, mono, weight),
    }
}

/// Width of `text` through the shared cache and the installed measure; without
/// a host, the deterministic estimate.
#[must_use]
pub fn measure_text(text: &str, size: f32, mono: bool, bold: bool) -> f32 {
    let weight = if bold { 700 } else { 400 };
    measure_text_cached_with(text, size, mono, weight, || {
        measure_direct(text, size, mono, weight)
    })
}

/// Width at an exact font weight through the shared cache.
#[must_use]
pub fn measure_text_weight(text: &str, size: f32, mono: bool, weight: u16) -> f32 {
    measure_text_cached_with(text, size, mono, weight, || {
        measure_direct(text, size, mono, weight)
    })
}

/// Width at an exact font weight in a named family (or the default face when empty).
#[must_use]
pub fn measure_text_family(text: &str, size: f32, mono: bool, weight: u16, family: &str) -> f32 {
    let family = (!family.is_empty()).then_some(family);
    measure_text_cached_with_family(text, size, mono, weight, family, || {
        measure_direct_family(text, size, mono, weight, family)
    })
}

#[cfg(test)]
static TEST_SERVICE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Fixed(f32);
    impl TextMeasure for Fixed {
        fn width(&self, _: &str, _: f32, _: bool, _: bool) -> f32 {
            self.0
        }

        fn width_family(&self, _: &str, _: f32, _: bool, _: u16, family: &str) -> f32 {
            match family {
                "Mono A" => 20.0,
                "Mono B" => 30.0,
                _ => self.0,
            }
        }
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);
    impl Clipboard for Recorder {
        fn set_text(&self, text: &str) -> bool {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text.to_owned());
            true
        }

        fn text(&self) -> Option<String> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .last()
                .cloned()
        }
    }

    // One test: the services are process-wide, parallel tests would race on them.
    #[test]
    fn unset_services_degrade_and_installed_ones_are_used() {
        let _guard = TEST_SERVICE_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Sibling tests in a shared process leave their services installed: start unset.
        *CLIPBOARD.write().unwrap_or_else(PoisonError::into_inner) = None;
        *MEASURE.write().unwrap_or_else(PoisonError::into_inner) = None;
        invalidate_text_measure();
        assert!(!set_clipboard("x"));
        assert_eq!(clipboard_text(), None);
        let estimate = measure_text("abcd", 10.0, false, false);
        assert!((estimate - 20.0).abs() < f32::EPSILON);
        assert!(measure_text("abcd", 10.0, true, true) > estimate);

        let recorder = Arc::new(Recorder::default());
        let service: Arc<dyn Clipboard> = Arc::clone(&recorder) as Arc<dyn Clipboard>;
        install_clipboard(service);
        assert!(set_clipboard("copied"));
        assert_eq!(
            clipboard_text().as_deref(),
            Some("copied"),
            "a copy can be pasted back"
        );
        assert_eq!(
            *recorder.0.lock().unwrap_or_else(PoisonError::into_inner),
            vec!["copied".to_owned()]
        );

        install_text_measure(Arc::new(Fixed(42.0)));
        assert!((measure_text("anything", 12.0, false, false) - 42.0).abs() < f32::EPSILON);
    }

    #[test]
    fn family_measurement_has_its_own_cache_key_and_empty_falls_back() {
        let _guard = TEST_SERVICE_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        TextMeasureCache::clear();
        TextMeasureCache::reset_stats();
        install_text_measure(Arc::new(Fixed(40.0)));
        assert_eq!(measure_text_family("wide", 13.0, true, 400, "Mono A"), 20.0);
        assert_eq!(measure_text_family("wide", 13.0, true, 400, "Mono B"), 30.0);
        assert_eq!(measure_text_family("wide", 13.0, true, 400, "Mono A"), 20.0);
        // An empty family name uses the default face and its key.
        let default = measure_text_weight("wide", 13.0, true, 400);
        assert_eq!(measure_text_family("wide", 13.0, true, 400, ""), default);
        let (hits, misses, _) = TextMeasureCache::stats();
        assert_eq!(misses, 3, "one shape per family plus the default face");
        assert_eq!(
            hits, 2,
            "repeated family and empty-family calls hit the cache"
        );
    }

    #[test]
    fn the_shared_cache_measures_once_for_every_caller() {
        let _guard = TEST_SERVICE_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        TextMeasureCache::clear();
        TextMeasureCache::reset_stats();
        set_text_measure_context(1.0, 0);
        let mut shapes = 0;
        for _ in 0..3 {
            let width = measure_text_cached_with("same line", 13.0, false, 400, || {
                shapes += 1;
                88.0
            });
            assert_eq!(width, 88.0);
        }
        assert_eq!(shapes, 1);
        let (hits, misses, entries) = TextMeasureCache::stats();
        assert_eq!((hits, misses, entries), (2, 1, 1));

        // A font epoch invalidates without a process restart.
        invalidate_text_measure();
        let _ = measure_text_cached_with("same line", 13.0, false, 400, || {
            shapes += 1;
            88.0
        });
        assert_eq!(shapes, 2);
        // Scale and theme are part of the context too.
        set_text_measure_context(2.0, 0);
        let _ = measure_text_cached_with("same line", 13.0, false, 400, || {
            shapes += 1;
            88.0
        });
        assert_eq!(shapes, 3);
        set_text_measure_context(1.0, 0);
    }
}
#[cfg(test)]
mod shared_cache_tests {
    use super::*;

    #[test]
    fn no_duplicate_shaping_across_layout_render_hit_and_a11y_callers() {
        let _guard = TEST_SERVICE_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        TextMeasureCache::clear();
        TextMeasureCache::reset_stats();
        set_text_measure_context(1.0, 0);
        let mut shapes = 0;
        for _ in 0..4 {
            let width = measure_text_cached_with("one shared line", 13.0, false, 400, || {
                shapes += 1;
                71.0
            });
            assert_eq!(width, 71.0);
        }
        assert_eq!(shapes, 1, "one miss for layout, render, hit, a11y");
        let (hits, misses, entries) = TextMeasureCache::stats();
        assert_eq!((hits, misses), (3, 1));
        assert!(entries >= 1);

        // Font, scale and theme changes are all explicit invalidations.
        invalidate_text_measure();
        assert_ne!(TextMeasureCache::stats().1, 0);
        let _ = measure_text_cached_with("one shared line", 13.0, false, 400, || {
            shapes += 1;
            71.0
        });
        assert_eq!(shapes, 2, "font epoch re-shapes");
        set_text_measure_context(2.0, 0);
        let _ = measure_text_cached_with("one shared line", 13.0, false, 400, || {
            shapes += 1;
            71.0
        });
        assert_eq!(shapes, 3, "scale re-shapes");
        set_text_measure_context(2.0, 7);
        let _ = measure_text_cached_with("one shared line", 13.0, false, 400, || {
            shapes += 1;
            71.0
        });
        assert_eq!(shapes, 4, "theme revision re-shapes");
        set_text_measure_context(1.0, 0);
    }
}
