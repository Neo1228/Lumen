use super::*;

/// A file name for a session id that cannot leave the ledger folder.
pub(super) fn file_name(session: &str) -> String {
    let safe: String = session
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.jsonl")
}

pub(crate) fn ledger_path(data_dir: &Path, session: &str) -> PathBuf {
    data_dir.join(DIR).join(file_name(session))
}

/// A ledger's bytes, not its text: a line torn inside a character must cost only itself. Of a
/// file past twice the cap only the newest part is read.
pub(super) fn read_ledger(path: &Path) -> std::io::Result<Vec<u8>> {
    let cap = SESSION_MAX_BYTES * 2;
    let mut file = fs::File::open(path)?;
    let skipped = file.metadata()?.len().saturating_sub(cap);
    file.seek(SeekFrom::Start(skipped))?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes)?;
    if skipped > 0 {
        let first_break = bytes.iter().position(|byte| *byte == b'\n');
        bytes.drain(..first_break.map_or(bytes.len(), |at| at + 1));
    }
    Ok(bytes)
}

pub(super) fn ledger_lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}

/// The newest records of a ledger file; lines that do not parse are skipped.
pub(crate) fn read_records(path: &Path) -> Vec<(EvidenceRecord, u64)> {
    let bytes = read_ledger(path).unwrap_or_default();
    ledger_lines(&bytes)
        .filter_map(|line| {
            let record = serde_json::from_slice(line).ok()?;
            Some((record, line.len() as u64 + 1))
        })
        .collect()
}

pub(super) fn load_cache(path: &Path) -> SessionCache {
    let mut cache = SessionCache::default();
    for (record, bytes) in read_records(path) {
        cache.add(&record, bytes);
    }
    cache
}

/// Keep the newest three quarters of a full ledger.
pub(super) fn compact(path: &Path) -> std::io::Result<SessionCache> {
    // A ledger that cannot be read is left as it is, never written over.
    let text = read_ledger(path)?;
    let lines: Vec<&[u8]> = ledger_lines(&text).collect();
    let (byte_room, mut record_room) = (SESSION_MAX_BYTES / 4 * 3, SESSION_MAX_RECORDS / 4 * 3);
    let mut bytes = 0;
    let mut from = lines.len();
    while from > 0 && record_room > 0 {
        bytes += lines[from - 1].len() as u64 + 1;
        if bytes > byte_room {
            break;
        }
        record_room -= 1;
        from -= 1;
    }
    let mut kept = lines[from..].join(&b'\n');
    if !kept.is_empty() {
        kept.push(b'\n');
    }
    lumen_core::fsutil::write_private(path, kept)?;
    Ok(load_cache(path))
}

/// Remove the longest untouched ledgers until the folder is within its bounds.
pub(super) fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().ok(), meta.len(), entry.path()))
        })
        .collect();
    files.sort_by_key(|file| file.0);
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    let mut count = files.len();
    for (_, len, path) in files {
        if total <= TOTAL_MAX_BYTES && count <= MAX_FILES {
            break;
        }
        if path != keep && fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            count -= 1;
        }
    }
}

/// Remove the ledgers of deleted chats that can no longer be restored, and the restore copies
/// of their files.
pub(crate) fn purge_deleted(data_dir: &Path) {
    purge_trash(data_dir, &HashSet::new());
}

/// Whether the process that left `marker` may still undo its delete.
pub(super) fn undo_open(marker: &Path) -> bool {
    fs::metadata(marker)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| !at.elapsed().is_ok_and(|age| age >= TRASH_KEPT))
}

/// [`purge_deleted`], where `given_up` names the chats whose delete this process can no longer
/// undo. Any other delete keeps its files while another process may still take it back.
pub(super) fn purge_trash(data_dir: &Path, given_up: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(data_dir.join(DIR)) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|ext| ext == TRASH) {
            let marker = path.with_extension(UNDOABLE);
            if let Some(session) = path.file_stem().and_then(|stem| stem.to_str()) {
                if !given_up.contains(session) && undo_open(&marker) {
                    continue;
                }
                lumen_provider::record::purge_restore_points(data_dir, |name| name == session);
            }
            let _ = fs::remove_file(path);
            let _ = fs::remove_file(marker);
        }
    }
}

/// Whether the file's last line was cut off.
pub(super) fn ends_mid_line(file: &mut fs::File) -> std::io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8];
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

/// A stable digest of a reply's text (FNV-1a), to find its claims again.
pub(super) fn digest(text: &str) -> u64 {
    text.trim()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Redact, then bound.
pub(super) fn clean(text: &str, limit: usize) -> String {
    head_tail(&shareable_text(text), limit)
}

/// Whether a call's one-line description names a credential file. What such a call returned is
/// not recorded: redaction only knows the shapes of some keys.
pub(super) fn names_secret_file(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_whitespace() || "\"'`=<>|;&()".contains(c))
        .any(|word| lumen_common::secret_paths::is_secret_path(Path::new(word)))
}
