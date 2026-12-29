//! Unpacking a verified payload into the staging directory: a bounded `.tar.gz` reader and a
//! `.zip` reader. Entries that escape the destination (absolute paths, `..`, links pointing out)
//! are refused; sizes and entry counts are capped.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use flate2::read::{DeflateDecoder, GzDecoder};

use crate::error::{PlatformError, Result};

/// Total unpacked bytes allowed per payload.
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;
/// Entries allowed per payload.
const MAX_ENTRIES: usize = 50_000;

fn bad(message: &str) -> PlatformError {
    PlatformError::Verify(format!("archive: {message}"))
}

/// A relative path made only of normal components.
fn clean_relative(name: &str) -> Result<PathBuf> {
    let path = Path::new(name.trim_end_matches('/'));
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err(bad(&format!("unsafe entry path {name:?}"))),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(bad("empty entry path"));
    }
    Ok(out)
}

/// Refuse an entry whose path goes through (or replaces) a link already unpacked, so nothing is
/// ever written through one.
fn refuse_links_on_path(dest: &Path, relative: &Path) -> Result<()> {
    let mut path = dest.to_path_buf();
    for component in relative.components() {
        path.push(component);
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(bad(&format!("entry {relative:?} goes through a link")));
        }
    }
    Ok(())
}

/// A symlink target that stays inside `root` when resolved from `link_dir` (lexically).
/// `..` is allowed only before the first name: after a name it would climb from wherever that
/// name (possibly another link) really leads.
fn link_stays_inside(root: &Path, link_dir: &Path, target: &str) -> bool {
    let mut depth = link_dir
        .strip_prefix(root)
        .map_or(0, |rel| rel.components().count());
    let mut named = false;
    for component in Path::new(target).components() {
        match component {
            Component::Normal(_) => {
                named = true;
                depth += 1;
            }
            Component::ParentDir => {
                if named || depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

fn octal(field: &[u8]) -> u64 {
    let text: String = field
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| char::from(*byte))
        .collect();
    u64::from_str_radix(text.trim(), 8).unwrap_or(0)
}

fn cstr(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..field.iter().position(|b| *b == 0).unwrap_or(field.len())])
        .into_owned()
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777 | 0o600));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

fn read_pax_value(data: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    text.lines().find_map(|line| {
        let record = line.split_once(' ')?.1;
        record
            .strip_prefix(key)?
            .strip_prefix('=')
            .map(str::to_owned)
    })
}

/// Unpack a `.tar.gz` into `dest` (created if missing).
pub fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    let mut reader = GzDecoder::new(File::open(archive)?);
    let mut header = [0u8; 512];
    let mut total = 0u64;
    let mut entries = 0usize;
    let mut long_name: Option<String> = None;
    let mut long_link: Option<String> = None;
    loop {
        reader
            .read_exact(&mut header)
            .map_err(|_| bad("truncated (no end-of-archive marker)"))?;
        if header.iter().all(|b| *b == 0) {
            return Ok(());
        }
        entries += 1;
        if entries > MAX_ENTRIES {
            return Err(bad("too many entries"));
        }
        let size = octal(&header[124..136]);
        let flag = header[156];
        let mode = u32::try_from(octal(&header[100..108])).unwrap_or(0o644);
        let padded = size.div_ceil(512) * 512;
        if matches!(flag, b'x' | b'g' | b'L' | b'K') {
            if size > 1024 * 1024 {
                return Err(bad("oversized extended header"));
            }
            let mut data = vec![0u8; usize::try_from(padded).unwrap_or(0)];
            reader.read_exact(&mut data).map_err(|_| bad("truncated"))?;
            data.truncate(usize::try_from(size).unwrap_or(0));
            match flag {
                b'L' => long_name = Some(cstr(&data)),
                b'K' => long_link = Some(cstr(&data)),
                b'x' => {
                    if let Some(path) = read_pax_value(&data, "path") {
                        long_name = Some(path);
                    }
                    if let Some(link) = read_pax_value(&data, "linkpath") {
                        long_link = Some(link);
                    }
                }
                _ => {}
            }
            continue;
        }
        let prefix = cstr(&header[345..500]);
        let base = cstr(&header[..100]);
        let name = long_name.take().unwrap_or_else(|| {
            if prefix.is_empty() {
                base
            } else {
                format!("{prefix}/{base}")
            }
        });
        let link = long_link.take().unwrap_or_else(|| cstr(&header[157..257]));
        let relative = clean_relative(&name)?;
        refuse_links_on_path(dest, &relative)?;
        let out = dest.join(&relative);
        match flag {
            b'5' => {
                fs::create_dir_all(&out)?;
            }
            b'2' => {
                let parent = out.parent().unwrap_or(dest);
                if !link_stays_inside(dest, parent, &link) {
                    return Err(bad(&format!("link {name:?} points outside the archive")));
                }
                fs::create_dir_all(parent)?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(&link, &out)?;
                #[cfg(not(unix))]
                let _ = link;
            }
            b'0' | 0 | b'7' => {
                total += size;
                if total > MAX_TOTAL {
                    return Err(bad("payload too large"));
                }
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut file = File::create(&out)?;
                let mut remaining = size;
                let mut buf = vec![0u8; 64 * 1024];
                while remaining > 0 {
                    let want =
                        usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
                    reader
                        .read_exact(&mut buf[..want])
                        .map_err(|_| bad("truncated"))?;
                    file.write_all(&buf[..want])?;
                    remaining -= want as u64;
                }
                drop(file);
                set_mode(&out, mode);
                let mut pad = vec![0u8; usize::try_from(padded - size).unwrap_or(0)];
                reader.read_exact(&mut pad).map_err(|_| bad("truncated"))?;
                continue;
            }
            _ => {}
        }
        let mut skip = vec![0u8; usize::try_from(padded).unwrap_or(0)];
        reader.read_exact(&mut skip).map_err(|_| bad("truncated"))?;
    }
}

fn le16(bytes: &[u8], at: usize) -> u64 {
    u64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn le32(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([
        bytes[at],
        bytes[at + 1],
        bytes[at + 2],
        bytes[at + 3],
    ]))
}

/// Unpack a `.zip` (stored or deflate entries, no zip64) into `dest`.
pub fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    let mut file = File::open(archive)?;
    let len = file.metadata()?.len();
    let tail_len = len.min(65_557);
    file.seek(SeekFrom::Start(len - tail_len))?;
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap_or(0)];
    file.read_exact(&mut tail)?;
    let eocd = tail
        .windows(4)
        .rposition(|window| window == [0x50, 0x4b, 0x05, 0x06])
        .filter(|at| at + 22 <= tail.len())
        .ok_or_else(|| bad("not a zip file"))?;
    let count = le16(&tail, eocd + 10);
    let dir_size = le32(&tail, eocd + 12);
    let dir_offset = le32(&tail, eocd + 16);
    if dir_offset == 0xffff_ffff || count > MAX_ENTRIES as u64 || dir_offset + dir_size > len {
        return Err(bad("unsupported or damaged central directory"));
    }
    file.seek(SeekFrom::Start(dir_offset))?;
    let mut directory = vec![0u8; usize::try_from(dir_size).unwrap_or(0)];
    file.read_exact(&mut directory)?;
    let mut at = 0usize;
    let mut total = 0u64;
    for _ in 0..count {
        if at + 46 > directory.len() || directory[at..at + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(bad("damaged central directory"));
        }
        let method = le16(&directory, at + 10);
        let compressed = le32(&directory, at + 20);
        let size = le32(&directory, at + 24);
        let name_len = usize::try_from(le16(&directory, at + 28)).unwrap_or(0);
        let extra_len = usize::try_from(le16(&directory, at + 30)).unwrap_or(0);
        let comment_len = usize::try_from(le16(&directory, at + 32)).unwrap_or(0);
        let attrs = le32(&directory, at + 38);
        let local = le32(&directory, at + 42);
        let name_end = at + 46 + name_len;
        if name_end > directory.len() {
            return Err(bad("damaged central directory"));
        }
        let name = String::from_utf8_lossy(&directory[at + 46..name_end]).into_owned();
        at = name_end + extra_len + comment_len;
        if compressed == 0xffff_ffff || size == 0xffff_ffff {
            return Err(bad("zip64 is not supported"));
        }
        let relative = clean_relative(&name)?;
        let out = dest.join(&relative);
        if name.ends_with('/') {
            fs::create_dir_all(&out)?;
            continue;
        }
        total += size;
        if total > MAX_TOTAL {
            return Err(bad("payload too large"));
        }
        file.seek(SeekFrom::Start(local))?;
        let mut local_header = [0u8; 30];
        file.read_exact(&mut local_header)?;
        if local_header[..4] != [0x50, 0x4b, 0x03, 0x04] {
            return Err(bad("damaged local header"));
        }
        let skip = le16(&local_header, 26) + le16(&local_header, 28);
        file.seek(SeekFrom::Current(i64::try_from(skip).unwrap_or(0)))?;
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = File::create(&out)?;
        let limited = (&mut file).take(compressed);
        let written = match method {
            0 => {
                let mut limited = limited;
                std::io::copy(&mut limited, &mut out_file)?
            }
            8 => {
                let mut decoder = DeflateDecoder::new(limited).take(size + 1);
                std::io::copy(&mut decoder, &mut out_file)?
            }
            _ => return Err(bad("unsupported compression method")),
        };
        if written != size {
            return Err(bad("entry size mismatch"));
        }
        drop(out_file);
        set_mode(&out, u32::try_from(attrs >> 16).unwrap_or(0o644));
    }
    Ok(())
}

/// Find the first directory named `*.app` directly inside `dir`.
#[must_use]
pub fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.is_dir() && path.extension().is_some_and(|ext| ext == "app"))
}

/// Find a file called `name` within two directory levels of `dir`.
#[must_use]
pub fn find_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    fs::read_dir(dir)
        .ok()?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path().join(name))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Entry, tar_gz, zip};

    fn dir(label: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::temp_dir(label)
    }

    #[test]
    fn tar_gz_unpacks_bundles_with_modes_and_links() {
        let work = dir("stage-tar");
        let archive = work.join("a.tar.gz");
        let bytes = tar_gz(&[
            Entry("Lumen.app/", b"", b'5', 0o755),
            Entry("Lumen.app/Contents/MacOS/lumen", b"binary", b'0', 0o755),
            Entry("Lumen.app/Contents/Info.plist", b"<plist/>", b'0', 0o644),
            Entry("Lumen.app/Current", b"Contents", b'2', 0o777),
        ]);
        fs::write(&archive, bytes).expect("write");
        let out = work.join("out");
        extract_tar_gz(&archive, &out).expect("extract");
        let bundle = find_app_bundle(&out).expect("bundle");
        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/lumen")).expect("bin"),
            b"binary"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(bundle.join("Contents/MacOS/lumen"))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
            assert!(
                fs::symlink_metadata(bundle.join("Current"))
                    .expect("link")
                    .file_type()
                    .is_symlink()
            );
        }
    }

    #[test]
    fn tar_gz_refuses_escaping_entries_and_links() {
        let work = dir("stage-tar-bad");
        for (index, entry) in [
            Entry("../evil", b"x", b'0', 0o644),
            Entry("/abs", b"x", b'0', 0o644),
            Entry("a/../../evil", b"x", b'0', 0o644),
            Entry("link", b"../../etc", b'2', 0o777),
            Entry("link2", b"/etc/passwd", b'2', 0o777),
        ]
        .into_iter()
        .enumerate()
        {
            let archive = work.join(format!("{index}.tar.gz"));
            fs::write(&archive, tar_gz(&[entry])).expect("write");
            let out = work.join(format!("out{index}"));
            assert!(extract_tar_gz(&archive, &out).is_err(), "case {index}");
        }
        assert!(!work.join("evil").exists());
    }

    #[test]
    fn tar_gz_truncation_is_an_error_not_a_hang() {
        let work = dir("stage-tar-trunc");
        let mut bytes = tar_gz(&[Entry("f", &[7u8; 4000], b'0', 0o644)]);
        bytes.truncate(bytes.len() / 3);
        let archive = work.join("t.tar.gz");
        fs::write(&archive, bytes).expect("write");
        assert!(extract_tar_gz(&archive, &work.join("o")).is_err());
    }

    #[test]
    fn zip_unpacks_stored_and_deflated_entries_and_refuses_traversal() {
        let work = dir("stage-zip");
        let archive = work.join("a.zip");
        let body = vec![b'x'; 5000];
        fs::write(
            &archive,
            zip(&[
                ("Lumen/lumen.exe", &body, true),
                ("Lumen/readme.txt", b"hi", false),
                ("Lumen/sub/", b"", false),
            ]),
        )
        .expect("write");
        let out = work.join("out");
        extract_zip(&archive, &out).expect("extract");
        assert_eq!(fs::read(out.join("Lumen/lumen.exe")).expect("exe"), body);
        assert_eq!(fs::read(out.join("Lumen/readme.txt")).expect("txt"), b"hi");
        assert_eq!(
            find_binary(&out, "lumen.exe"),
            None.or(Some(out.join("Lumen/lumen.exe")))
        );
        let evil = work.join("evil.zip");
        fs::write(&evil, zip(&[("../evil", b"x", false)])).expect("write");
        assert!(extract_zip(&evil, &work.join("o2")).is_err());
        fs::write(work.join("junk.zip"), b"not a zip at all").expect("write");
        assert!(extract_zip(&work.join("junk.zip"), &work.join("o3")).is_err());
    }

    #[test]
    fn tar_gz_refuses_chained_links_and_writes_through_links() {
        let work = dir("stage-tar-chain");
        for (index, entries) in [
            vec![
                Entry("a", b".", b'2', 0o777),
                Entry("b", b"a/..", b'2', 0o777),
                Entry("b/evil", b"x", b'0', 0o644),
            ],
            vec![
                Entry("b", b"a/..", b'2', 0o777),
                Entry("a", b".", b'2', 0o777),
            ],
            vec![
                Entry("d/", b"", b'5', 0o755),
                Entry("a", b"d", b'2', 0o777),
                Entry("a/file", b"x", b'0', 0o644),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            // The last archive is only unsafe where links are created at all.
            if cfg!(not(unix)) && index == 2 {
                continue;
            }
            let archive = work.join(format!("{index}.tar.gz"));
            fs::write(&archive, tar_gz(&entries)).expect("write");
            let out = work.join(format!("out{index}"));
            assert!(extract_tar_gz(&archive, &out).is_err(), "case {index}");
        }
        assert!(!work.join("evil").exists());
    }
}
