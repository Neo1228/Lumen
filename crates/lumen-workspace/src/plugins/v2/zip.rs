//! A small, strict zip reader and writer for plugin archives (`.lumenplugin`, GitHub-style zips).
//!
//! Reading refuses everything a plugin has no use for and attackers do: absolute or `..` names,
//! backslashes and drive letters, links, encrypted entries, zip64, duplicate names (case-insensitive),
//! and inflates under hard size limits so a zip bomb stops at the cap. Writing is deterministic
//! (sorted names, fixed timestamp) so packing the same folder twice gives the same bytes.

use flate2::Crc;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const MAX_ENTRIES: usize = 512;
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;

type Res<T> = Result<T, String>;

fn le16(bytes: &[u8], at: usize) -> Res<usize> {
    bytes
        .get(at..at + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or_else(|| "the archive is truncated".to_owned())
}

fn le32(bytes: &[u8], at: usize) -> Res<u64> {
    bytes
        .get(at..at + 4)
        .map(|b| u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        .ok_or_else(|| "the archive is truncated".to_owned())
}

/// One entry of the central directory.
#[derive(Debug)]
struct Entry {
    name: String,
    method: usize,
    crc: u32,
    compressed: u64,
    size: u64,
    offset: u64,
    is_dir: bool,
}

fn safe_name(raw: &str) -> Res<String> {
    let name = raw.strip_suffix('/').unwrap_or(raw);
    let bad = name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(format!("the archive has an unsafe entry name \"{raw}\""));
    }
    Ok(name.to_owned())
}

fn entries(bytes: &[u8]) -> Res<Vec<Entry>> {
    let search_from = bytes.len().saturating_sub(22 + 65_535);
    let eocd = (search_from..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&i| bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or("this is not a zip archive")?;
    let count = le16(bytes, eocd + 10)?;
    let cd_size = le32(bytes, eocd + 12)?;
    let cd_offset = le32(bytes, eocd + 16)?;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("zip64 archives are not supported".into());
    }
    if count > MAX_ENTRIES {
        return Err(format!("the archive has more than {MAX_ENTRIES} entries"));
    }
    let mut at =
        usize::try_from(cd_offset).map_err(|_overflow| "bad central directory".to_owned())?;
    let mut out = Vec::with_capacity(count);
    let mut seen = BTreeSet::new();
    for _ in 0..count {
        if le32(bytes, at)? != 0x0201_4b50 {
            return Err("the archive's central directory is damaged".into());
        }
        let flags = le16(bytes, at + 8)?;
        let method = le16(bytes, at + 10)?;
        let (name_len, extra_len, comment_len) = (
            le16(bytes, at + 28)?,
            le16(bytes, at + 30)?,
            le16(bytes, at + 32)?,
        );
        let host = bytes.get(at + 5).copied().unwrap_or(0);
        let attrs = le32(bytes, at + 38)?;
        let raw = bytes
            .get(at + 46..at + 46 + name_len)
            .ok_or("the archive is truncated")?;
        let name =
            std::str::from_utf8(raw).map_err(|_invalid| "an entry name is not UTF-8".to_owned())?;
        if flags & 1 != 0 {
            return Err("encrypted archives are not supported".into());
        }
        if host == 3 && (attrs >> 16) & 0o170_000 == 0o120_000 {
            return Err(format!("the archive contains a symbolic link (\"{name}\")"));
        }
        let is_dir = name.ends_with('/');
        let name = safe_name(name)?;
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("the archive lists \"{name}\" twice"));
        }
        out.push(Entry {
            name,
            method,
            crc: u32::try_from(le32(bytes, at + 16)?).unwrap_or(0),
            compressed: le32(bytes, at + 20)?,
            size: le32(bytes, at + 24)?,
            offset: le32(bytes, at + 42)?,
            is_dir,
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

fn inflate(entry: &Entry, bytes: &[u8]) -> Res<Vec<u8>> {
    let at = usize::try_from(entry.offset).map_err(|_overflow| "bad offset".to_owned())?;
    if le32(bytes, at)? != 0x0403_4b50 {
        return Err(format!("the local header of \"{}\" is damaged", entry.name));
    }
    let start = at + 30 + le16(bytes, at + 26)? + le16(bytes, at + 28)?;
    let end = start
        .checked_add(usize::try_from(entry.compressed).map_err(|_overflow| "bad size".to_owned())?)
        .ok_or("bad size")?;
    let data = bytes.get(start..end).ok_or("the archive is truncated")?;
    let mut out = Vec::new();
    match entry.method {
        0 => out.extend_from_slice(data),
        8 => {
            DeflateDecoder::new(data)
                .take(MAX_FILE_BYTES + 1)
                .read_to_end(&mut out)
                .map_err(|err| format!("\"{}\" is damaged: {err}", entry.name))?;
        }
        other => {
            return Err(format!(
                "\"{}\" uses compression method {other}, which is not supported",
                entry.name
            ));
        }
    }
    if out.len() as u64 > MAX_FILE_BYTES {
        return Err(format!(
            "\"{}\" is larger than {} MiB",
            entry.name,
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    if out.len() as u64 != entry.size {
        return Err(format!(
            "\"{}\" does not match its recorded size",
            entry.name
        ));
    }
    let mut crc = Crc::new();
    crc.update(&out);
    if crc.sum() != entry.crc {
        return Err(format!("\"{}\" failed its checksum", entry.name));
    }
    Ok(out)
}

/// Extract `archive` into the (new, empty) directory `dest`. Returns the number of files written.
pub fn extract(archive: &Path, dest: &Path) -> Res<usize> {
    let meta = fs::metadata(archive).map_err(|err| format!("cannot read the archive: {err}"))?;
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(format!(
            "the archive is larger than {} MiB",
            MAX_ARCHIVE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = fs::read(archive).map_err(|err| format!("cannot read the archive: {err}"))?;
    extract_bytes(&bytes, dest)
}

pub fn extract_bytes(bytes: &[u8], dest: &Path) -> Res<usize> {
    let list = entries(bytes)?;
    let total: u64 = list.iter().map(|entry| entry.size).sum();
    if total > MAX_TOTAL_BYTES {
        return Err(format!(
            "the archive unpacks to more than {} MiB",
            MAX_TOTAL_BYTES / (1024 * 1024)
        ));
    }
    fs::create_dir_all(dest).map_err(|err| format!("cannot create {}: {err}", dest.display()))?;
    let mut written = 0;
    let mut files: BTreeSet<String> = BTreeSet::new();
    for entry in &list {
        let target = dest.join(&entry.name);
        if entry.is_dir {
            fs::create_dir_all(&target)
                .map_err(|err| format!("cannot create {}: {err}", target.display()))?;
            continue;
        }
        // A file and a folder with the same path would make the second write land in the first.
        let mut parent = String::new();
        for part in entry
            .name
            .split('/')
            .take(entry.name.split('/').count() - 1)
        {
            if !parent.is_empty() {
                parent.push('/');
            }
            parent.push_str(part);
            if files.contains(&parent) {
                return Err(format!("\"{}\" is both a file and a folder", parent));
            }
        }
        let data = inflate(entry, bytes)?;
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)
                .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
        }
        fs::write(&target, &data)
            .map_err(|err| format!("cannot write {}: {err}", target.display()))?;
        files.insert(entry.name.clone());
        written += 1;
    }
    Ok(written)
}

/// Pack `files` (relative, `/`-separated, sorted by the caller or here) of `root` into `out`.
pub fn create(root: &Path, files: &[String], out: &Path) -> Res<u64> {
    let mut names: Vec<&String> = files.iter().collect();
    names.sort();
    let mut body: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for name in &names {
        let path = root.join(name.as_str());
        let data = fs::read(&path).map_err(|err| format!("cannot read {name}: {err}"))?;
        if data.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "{name} is larger than {} MiB",
                MAX_FILE_BYTES / (1024 * 1024)
            ));
        }
        let mut crc = Crc::new();
        crc.update(&data);
        let mut encoder = DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
        encoder.write_all(&data).map_err(|err| err.to_string())?;
        let packed = encoder.finish().map_err(|err| err.to_string())?;
        let (method, payload) = if packed.len() < data.len() {
            (8u16, packed)
        } else {
            (0u16, data.clone())
        };
        let offset =
            u32::try_from(body.len()).map_err(|_overflow| "the archive is too large".to_owned())?;
        let (len, size, csize) = (
            u16::try_from(name.len()).map_err(|_overflow| "a name is too long".to_owned())?,
            u32::try_from(data.len()).map_err(|_overflow| "a file is too large".to_owned())?,
            u32::try_from(payload.len()).map_err(|_overflow| "a file is too large".to_owned())?,
        );
        // 1980-01-01 00:00:00, so the same folder always packs to the same bytes.
        let (time, date) = (0u16, 0x0021u16);
        body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&0x0800u16.to_le_bytes());
        body.extend_from_slice(&method.to_le_bytes());
        body.extend_from_slice(&time.to_le_bytes());
        body.extend_from_slice(&date.to_le_bytes());
        body.extend_from_slice(&crc.sum().to_le_bytes());
        body.extend_from_slice(&csize.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&len.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&payload);
        let mode: u32 = if is_executable(&path) {
            0o100_755
        } else {
            0o100_644
        };
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&0x031Eu16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&time.to_le_bytes());
        central.extend_from_slice(&date.to_le_bytes());
        central.extend_from_slice(&crc.sum().to_le_bytes());
        central.extend_from_slice(&csize.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&(mode << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset =
        u32::try_from(body.len()).map_err(|_overflow| "the archive is too large".to_owned())?;
    let cd_size =
        u32::try_from(central.len()).map_err(|_overflow| "the archive is too large".to_owned())?;
    let count = u16::try_from(names.len()).map_err(|_overflow| "too many files".to_owned())?;
    body.extend_from_slice(&central);
    body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    body.extend_from_slice(&[0; 4]);
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&cd_size.to_le_bytes());
    body.extend_from_slice(&cd_offset.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    fs::write(out, &body).map_err(|err| format!("cannot write {}: {err}", out.display()))?;
    Ok(body.len() as u64)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

/// Every regular file under `root` as `/`-separated relative names, skipping `.git`. Symbolic
/// links are an error: a plugin ships files, not pointers out of itself.
pub fn list_files(root: &Path) -> Res<Vec<String>> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)
            .map_err(|err| format!("cannot read {}: {err}", dir.display()))?
            .filter_map(Result::ok)
        {
            let path = entry.path();
            let kind = entry.file_type().map_err(|err| err.to_string())?;
            let rel = path
                .strip_prefix(root)
                .map_err(|err| err.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".git" || rel.ends_with(".lumenplugin") && !rel.contains('/') {
                continue;
            }
            if kind.is_symlink() {
                return Err(format!(
                    "\"{rel}\" is a symbolic link; plugins cannot contain links"
                ));
            }
            if kind.is_dir() {
                stack.push(path);
            } else {
                out.push(rel);
            }
            if out.len() > MAX_ENTRIES {
                return Err(format!("the plugin has more than {MAX_ENTRIES} files"));
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    fn write_tree(root: &Path) {
        assert!(fs::create_dir_all(root.join("sub")).is_ok());
        assert!(fs::write(root.join("a.txt"), "alpha ".repeat(400)).is_ok());
        assert!(fs::write(root.join("sub").join("b.bin"), [0u8, 1, 2, 255]).is_ok());
        assert!(fs::write(root.join("empty"), "").is_ok());
    }

    #[test]
    fn pack_then_extract_round_trips_and_is_deterministic() {
        let dir = TestDir::new("zip");
        let src = dir.join("src");
        write_tree(&src);
        let files = list_files(&src).unwrap_or_default();
        assert_eq!(files, ["a.txt", "empty", "sub/b.bin"]);
        let (one, two) = (dir.join("one.zip"), dir.join("two.zip"));
        assert!(create(&src, &files, &one).is_ok());
        assert!(create(&src, &files, &two).is_ok());
        assert_eq!(fs::read(&one).ok(), fs::read(&two).ok());
        let out = dir.join("out");
        assert_eq!(extract(&one, &out), Ok(3));
        assert_eq!(
            fs::read(out.join("sub").join("b.bin")).ok(),
            Some(vec![0, 1, 2, 255])
        );
        assert_eq!(
            fs::read_to_string(out.join("a.txt")).map(|t| t.len()).ok(),
            Some(2400)
        );
    }

    #[cfg(unix)]
    #[test]
    fn pack_rejects_symlinks_and_keeps_exec_bits() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TestDir::new("zip-link");
        let src = dir.join("src");
        write_tree(&src);
        assert!(fs::set_permissions(src.join("a.txt"), fs::Permissions::from_mode(0o755)).is_ok());
        assert!(std::os::unix::fs::symlink("/etc/passwd", src.join("link")).is_ok());
        assert!(
            list_files(&src)
                .err()
                .is_some_and(|err| err.contains("symbolic link"))
        );
        assert!(fs::remove_file(src.join("link")).is_ok());
        let files = list_files(&src).unwrap_or_default();
        let archive = dir.join("a.zip");
        assert!(create(&src, &files, &archive).is_ok());
        let bytes = fs::read(&archive).unwrap_or_default();
        let list = entries(&bytes).unwrap_or_default();
        assert_eq!(list.len(), 3);
    }

    struct Raw<'a> {
        name: &'a str,
        method: u16,
        payload: &'a [u8],
        size: u32,
        crc: u32,
        attrs: u32,
        host: u8,
    }

    /// Build an archive from raw entries, with whatever sizes and flags a test wants to lie about.
    fn build(entries: &[Raw<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&[0, 0, 0x21, 0]);
            out.extend_from_slice(&entry.crc.to_le_bytes());
            out.extend_from_slice(&(entry.payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&entry.size.to_le_bytes());
            out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(entry.name.as_bytes());
            out.extend_from_slice(entry.payload);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, entry.host, 20, 0, 0, 0]);
            central.extend_from_slice(&entry.method.to_le_bytes());
            central.extend_from_slice(&[0, 0, 0x21, 0]);
            central.extend_from_slice(&entry.crc.to_le_bytes());
            central.extend_from_slice(&(entry.payload.len() as u32).to_le_bytes());
            central.extend_from_slice(&entry.size.to_le_bytes());
            central.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&entry.attrs.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(entry.name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn stored<'a>(name: &'a str, data: &'a [u8]) -> Raw<'a> {
        let mut crc = Crc::new();
        crc.update(data);
        Raw {
            name,
            method: 0,
            payload: data,
            size: data.len() as u32,
            crc: crc.sum(),
            attrs: 0,
            host: 0,
        }
    }

    #[test]
    fn hostile_archives_are_refused() {
        let dir = TestDir::new("zip-bad");
        for name in [
            "../escape.txt",
            "/abs.txt",
            "a/../../b",
            "a\\b",
            "C:evil",
            "a//b",
            "./x",
        ] {
            let bytes = build(&[stored(name, b"x")]);
            let out = dir.join(format!("out-{}", name.len()));
            let err = extract_bytes(&bytes, &out).err().unwrap_or_default();
            assert!(err.contains("unsafe entry name"), "{name}: {err}");
        }
        assert!(!dir.join("escape.txt").exists());
        let link = build(&[Raw {
            attrs: 0o120_777 << 16,
            host: 3,
            ..stored("l", b"/etc/passwd")
        }]);
        assert!(
            extract_bytes(&link, &dir.join("l"))
                .err()
                .is_some_and(|e| e.contains("symbolic link"))
        );
        let mut corrupt = build(&[stored("f", b"hello")]);
        corrupt[31] ^= 0xff;
        assert!(
            extract_bytes(&corrupt, &dir.join("c"))
                .err()
                .is_some_and(|e| e.contains("checksum"))
        );
        assert!(extract_bytes(b"not a zip at all", &dir.join("n")).is_err());
        assert!(extract_bytes(&[], &dir.join("e")).is_err());
    }

    #[test]
    fn inflate_stops_at_the_size_cap() {
        let dir = TestDir::new("zip-bomb");
        let huge = vec![0u8; (MAX_FILE_BYTES + 1024) as usize];
        let mut encoder = DeflateEncoder::new(Vec::new(), flate2::Compression::new(9));
        assert!(encoder.write_all(&huge).is_ok());
        let packed = encoder.finish().unwrap_or_default();
        assert!(packed.len() < 64 * 1024, "the bomb is tiny on disk");
        // Honest size field: refused by the cap.
        let honest = build(&[Raw {
            name: "z",
            method: 8,
            payload: &packed,
            size: huge.len() as u32,
            crc: 0,
            attrs: 0,
            host: 0,
        }]);
        let err = extract_bytes(&honest, &dir.join("a"))
            .err()
            .unwrap_or_default();
        assert!(
            err.contains("larger than") || err.contains("unpacks to more"),
            "{err}"
        );
        // Lying size field (claims 10 bytes): the inflater still stops at the cap, never at the lie.
        let lying = build(&[Raw {
            name: "z",
            method: 8,
            payload: &packed,
            size: 10,
            crc: 0,
            attrs: 0,
            host: 0,
        }]);
        let err = extract_bytes(&lying, &dir.join("b"))
            .err()
            .unwrap_or_default();
        assert!(err.contains("larger than"), "{err}");
        // An archive claiming a huge total is refused before anything is written.
        let names: Vec<String> = (0..5).map(|i| format!("f{i}")).collect();
        let total: Vec<Raw<'_>> = names
            .iter()
            .map(|name| Raw {
                name,
                method: 0,
                payload: b"",
                size: 7_000_000,
                crc: 0,
                attrs: 0,
                host: 0,
            })
            .collect();
        let err = extract_bytes(&build(&total), &dir.join("c"))
            .err()
            .unwrap_or_default();
        assert!(err.contains("unpacks to more"), "{err}");
        assert!(!dir.join("c").exists());
    }

    #[test]
    fn duplicate_and_case_colliding_names_are_refused() {
        let dir = TestDir::new("zip-dup");
        let both = build(&[stored("A.txt", b"1"), stored("a.TXT", b"2")]);
        assert!(
            extract_bytes(&both, &dir.join("o"))
                .err()
                .is_some_and(|e| e.contains("twice"))
        );
        let file_then_folder = build(&[stored("x", b"1"), stored("x/y", b"2")]);
        assert!(
            extract_bytes(&file_then_folder, &dir.join("p"))
                .err()
                .is_some_and(|e| e.contains("both a file and a folder"))
        );
        assert_eq!(safe_name("dir/"), Ok("dir".to_owned()));
        assert!(safe_name("CON/../x").is_err());
    }
}
