//! Persistent cache of the system font scan.
//!
//! `FontSystem::new()` opens and parses the name tables of every installed font
//! file (~500 files, ~1,000 faces on a stock macOS: 150-250 ms). The result only
//! changes when fonts are installed or removed, so it is stored as a small text
//! file keyed by a fingerprint of the font directories (every font file's path,
//! size and modification time) and reloaded with [`Database::push_face_info`].
//! The reloaded database has the same faces, in the same order, with the same
//! names, style, weight, stretch and monospace flag as a fresh scan, so every
//! font-matching decision downstream is identical.
//!
//! The only field not preserved exactly is the `Language` tag of a family name
//! (kept as English (US) or `Unknown`): neither fontdb nor cosmic-text reads it
//! after the scan.
//!
//! Anything unexpected (missing file, wrong version, malformed line, stale
//! fingerprint, unwritable directory) means "no cache": the caller scans.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use glyphon::fontdb::{Database, FaceInfo, ID, Language, Source, Stretch, Style, Weight};

use crate::hash::{fnv_bytes, fnv_mix, fnv_start};

const MAGIC: &str = "lumen-font-scan";
/// Bump when the line format or what is stored changes.
const FORMAT: u32 = 1;
/// Symlink and directory nesting limit of the fingerprint walk.
const MAX_WALK_DEPTH: usize = 16;

/// A reloaded scan: the faces (system fonts only, in scan order) and the locale
/// the font system derived from the OS when it was captured.
pub(crate) struct CachedScan {
    pub(crate) locale: String,
    pub(crate) faces: Vec<FaceInfo>,
}

/// Directories `fontdb::Database::load_system_fonts` scans on this platform,
/// and files whose change should also invalidate the cache.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScanInputs {
    pub(crate) dirs: Vec<PathBuf>,
    /// Single files folded into the fingerprint (the OS preferences that choose the locale).
    pub(crate) files: Vec<PathBuf>,
}

impl ScanInputs {
    /// The macOS font directories fontdb scans (`/Library/Fonts`,
    /// `/System/Library/Fonts`, downloadable `AssetsV2` font assets,
    /// `/Network/Library/Fonts`, `~/Library/Fonts`) and the global preferences file.
    /// Empty elsewhere: other platforms resolve fonts through fontconfig or the
    /// registry, which this cache does not model, so they always scan.
    pub(crate) fn system(home: Option<&Path>) -> Self {
        if !cfg!(target_os = "macos") {
            return Self::default();
        }
        let mut dirs = vec![
            PathBuf::from("/Library/Fonts"),
            PathBuf::from("/System/Library/Fonts"),
        ];
        if let Ok(assets) = fs::read_dir("/System/Library/AssetsV2") {
            let mut fonts: Vec<PathBuf> = assets
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("com_apple_MobileAsset_Font")
                })
                .map(|entry| entry.path())
                .collect();
            fonts.sort();
            dirs.extend(fonts);
        }
        dirs.push(PathBuf::from("/Network/Library/Fonts"));
        let mut files = Vec::new();
        if let Some(home) = home {
            dirs.push(home.join("Library/Fonts"));
            files.push(home.join("Library/Preferences/.GlobalPreferences.plist"));
        }
        Self { dirs, files }
    }

    /// Whether a cache can be used at all (a platform we know the scan inputs of).
    pub(crate) fn is_empty(&self) -> bool {
        self.dirs.is_empty()
    }
}

/// Where the cache lives: `$LUMEN_FONT_CACHE_DIR`, else the platform cache
/// directory (`~/Library/Caches/lumen` on macOS). `LUMEN_FONT_CACHE=off`
/// disables the cache. `None` when no usable location exists.
#[expect(
    clippy::disallowed_methods,
    reason = "the renderer's own folders: nothing the login shell adds"
)]
pub(crate) fn cache_file() -> Option<PathBuf> {
    if std::env::var_os("LUMEN_FONT_CACHE").is_some_and(|value| value == "off" || value == "0") {
        return None;
    }
    let dir = if let Some(dir) = std::env::var_os("LUMEN_FONT_CACHE_DIR") {
        PathBuf::from(dir)
    } else {
        let home = home_dir()?;
        if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA")
                .map(|dir| PathBuf::from(dir).join("lumen"))
                .unwrap_or_else(|| home.join("AppData/Local/lumen"))
        } else if cfg!(target_os = "macos") {
            home.join("Library/Caches/lumen")
        } else {
            std::env::var_os("XDG_CACHE_HOME")
                .map(|dir| PathBuf::from(dir).join("lumen"))
                .unwrap_or_else(|| home.join(".cache/lumen"))
        }
    };
    Some(dir.join("font-scan-v1.tsv"))
}

/// Home directory used for per-user font directories.
#[expect(
    clippy::disallowed_methods,
    reason = "the renderer's own folders: nothing the login shell adds"
)]
pub(crate) fn home_dir() -> Option<PathBuf> {
    // This crate's own tests scan the system fonts, never the user's or their cache.
    if cfg!(test) {
        return None;
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Hash of every font file (path, size, mtime), every directory that contains one
/// (path) and every extra file under `inputs`. Directory mtimes are left out: a
/// `.DS_Store` or any other non-font file changing them must not drop the cache,
/// and adding or removing a font file already changes the set of paths.
/// Directories that cannot be read contribute a fixed marker, like fontdb
/// (which skips them).
pub(crate) fn fingerprint(inputs: &ScanInputs) -> u64 {
    let mut hash = fnv_mix(fnv_start(), u64::from(FORMAT));
    for dir in &inputs.dirs {
        hash = hash_path(hash, dir);
        hash = walk(dir, hash, 0);
    }
    for file in &inputs.files {
        hash = hash_path(hash, file);
        hash = hash_stat(hash, fs::metadata(file).ok().as_ref());
    }
    hash
}

fn hash_path(hash: u64, path: &Path) -> u64 {
    let hash = fnv_mix(hash, path.as_os_str().len() as u64);
    fnv_mix(hash, fnv_bytes(path.as_os_str().as_encoded_bytes()))
}

fn hash_stat(hash: u64, metadata: Option<&fs::Metadata>) -> u64 {
    let Some(metadata) = metadata else {
        return fnv_mix(hash, 0);
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos() as u64);
    fnv_mix(fnv_mix(fnv_mix(hash, 1), metadata.len()), modified)
}

fn is_font_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("ttf" | "ttc" | "otf" | "otc" | "TTF" | "TTC" | "OTF" | "OTC")
    )
}

/// Depth-first walk in sorted order (the hash must not depend on `read_dir` order).
fn walk(dir: &Path, mut hash: u64, depth: usize) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return fnv_mix(hash, 2);
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        // `metadata` follows symlinks, like fontdb does for the files it loads.
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            if depth < MAX_WALK_DEPTH {
                hash = hash_path(hash, &path);
                hash = walk(&path, hash, depth + 1);
            }
        } else if metadata.is_file() && is_font_file(&path) {
            hash = hash_path(hash, &path);
            hash = hash_stat(hash, Some(&metadata));
        }
    }
    hash
}

/// Load the cache at `path` if it exists, parses and carries `fingerprint`.
pub(crate) fn load(path: &Path, fingerprint: u64) -> Option<CachedScan> {
    let text = fs::read_to_string(path).ok()?;
    parse(&text, fingerprint)
}

fn parse(text: &str, fingerprint: u64) -> Option<CachedScan> {
    let mut lines = text.lines();
    let mut head = lines.next()?.split('\t');
    if head.next()? != MAGIC || head.next()?.parse::<u32>().ok()? != FORMAT || head.next().is_some()
    {
        return None;
    }
    let stored = u64::from_str_radix(field(lines.next()?, "fingerprint")?, 16).ok()?;
    if stored != fingerprint {
        return None;
    }
    let locale = unescape(field(lines.next()?, "locale")?)?;
    let count: usize = field(lines.next()?, "faces")?.parse().ok()?;
    let mut faces = Vec::with_capacity(count);
    for line in lines {
        faces.push(parse_face(line)?);
    }
    (faces.len() == count).then_some(CachedScan { locale, faces })
}

fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.strip_prefix(name)?.strip_prefix('\t')
}

fn parse_face(line: &str) -> Option<FaceInfo> {
    let mut parts = line.split('\t');
    let path = PathBuf::from(unescape(parts.next()?)?);
    let index = parts.next()?.parse().ok()?;
    let style = match parts.next()? {
        "n" => Style::Normal,
        "i" => Style::Italic,
        "o" => Style::Oblique,
        _ => return None,
    };
    let weight = Weight(parts.next()?.parse().ok()?);
    let stretch = stretch_from_number(parts.next()?.parse().ok()?)?;
    let monospaced = match parts.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let post_script_name = unescape(parts.next()?)?;
    let mut families = Vec::new();
    for pair in parts {
        let (flag, name) = pair.split_once(':')?;
        let language = match flag {
            "e" => Language::English_UnitedStates,
            "u" => Language::Unknown,
            _ => return None,
        };
        families.push((unescape(name)?, language));
    }
    Some(FaceInfo {
        id: ID::dummy(),
        source: Source::File(path),
        index,
        families,
        post_script_name,
        style,
        weight,
        stretch,
        monospaced,
    })
}

/// Write `faces` (file-backed system faces only) with `fingerprint` and `locale`.
/// Atomic (temp file + rename); returns whether the cache was written.
pub(crate) fn store(path: &Path, fingerprint: u64, locale: &str, db: &Database) -> bool {
    let Some(text) = render(fingerprint, locale, db) else {
        return false;
    };
    let Some(dir) = path.parent() else {
        return false;
    };
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let temp = path.with_extension(format!("tmp{}", std::process::id()));
    let written = fs::File::create(&temp)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.is_ok()
}

/// `None` when a face cannot be represented (not file-backed, non-UTF-8 path).
fn render(fingerprint: u64, locale: &str, db: &Database) -> Option<String> {
    let mut out = String::new();
    let _ = writeln!(out, "{MAGIC}\t{FORMAT}");
    let _ = writeln!(out, "fingerprint\t{fingerprint:016x}");
    let _ = writeln!(out, "locale\t{}", escape(locale));
    let _ = writeln!(out, "faces\t{}", db.len());
    for face in db.faces() {
        let (Source::File(path) | Source::SharedFile(path, _)) = &face.source else {
            return None;
        };
        let style = match face.style {
            Style::Normal => "n",
            Style::Italic => "i",
            Style::Oblique => "o",
        };
        let _ = write!(
            out,
            "{}\t{}\t{style}\t{}\t{}\t{}\t{}",
            escape(path.to_str()?),
            face.index,
            face.weight.0,
            face.stretch.to_number(),
            u8::from(face.monospaced),
            escape(&face.post_script_name),
        );
        for (name, language) in &face.families {
            let flag = if *language == Language::English_UnitedStates {
                'e'
            } else {
                'u'
            };
            let _ = write!(out, "\t{flag}:{}", escape(name));
        }
        out.push('\n');
    }
    Some(out)
}

fn stretch_from_number(number: u16) -> Option<Stretch> {
    [
        Stretch::UltraCondensed,
        Stretch::ExtraCondensed,
        Stretch::Condensed,
        Stretch::SemiCondensed,
        Stretch::Normal,
        Stretch::SemiExpanded,
        Stretch::Expanded,
        Stretch::ExtraExpanded,
        Stretch::UltraExpanded,
    ]
    .into_iter()
    .find(|stretch| stretch.to_number() == number)
}

/// Escape tab, newline, carriage return and backslash so a value is one TSV cell.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape(value: &str) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        out.push(match chars.next()? {
            '\\' => '\\',
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            _ => return None,
        });
    }
    Some(out)
}
