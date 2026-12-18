//! Editor buffer, path sandboxing and atomic save tests.

use super::*;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(lumen_core::testutil::TestDir);

impl TempDir {
    fn new() -> Result<Self, String> {
        Ok(Self(lumen_core::testutil::TestDir::with_prefix(
            "lumen-editor",
            "test",
        )))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    fs::write(path, content).map_err(|err| err.to_string())
}

fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| err.to_string())
}

#[test]
fn load_insert_save_persists_and_clears_dirty() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("notes.txt"), b"hello")?;
    let mut editor = load(dir.path(), "notes.txt", 1024)?;
    assert_eq!(editor.path, "notes.txt");
    assert_eq!(editor.text, "hello");
    assert_eq!(editor.original_hash, content_hash("hello"));
    assert!(!editor.dirty);
    assert!(!editor.conflict);

    editor.insert_str("Hi ");
    editor.insert_newline();
    editor.insert_char('!');
    assert!(editor.dirty);
    editor.save(dir.path())?;

    assert!(!editor.dirty);
    assert!(!editor.conflict);
    assert_eq!(editor.original_text, editor.text);
    assert_eq!(editor.original_hash, content_hash(&editor.text));
    let persisted = read_file(&dir.path().join("notes.txt"))?;
    assert_eq!(persisted, "Hi \n!hello");
    Ok(())
}

#[test]
fn save_detects_external_change_then_force_save_overwrites() -> Result<(), String> {
    let dir = TempDir::new()?;
    let disk = dir.path().join("file.txt");
    write_file(&disk, b"base")?;
    let mut editor = load(dir.path(), "file.txt", 1024)?;
    editor.insert_str("X");
    write_file(&disk, b"external")?;

    let saved = editor.save(dir.path());
    assert!(matches!(&saved, Err(message) if message == "disk changed"));
    assert!(editor.conflict);
    assert!(editor.dirty);
    assert_eq!(read_file(&disk)?, "external");

    editor.force_save(dir.path())?;
    assert!(!editor.conflict);
    assert!(!editor.dirty);
    assert_eq!(read_file(&disk)?, "Xbase");
    assert_eq!(editor.original_hash, content_hash("Xbase"));
    Ok(())
}

#[test]
fn reload_reads_disk_and_resets_state() -> Result<(), String> {
    let dir = TempDir::new()?;
    let disk = dir.path().join("reload.txt");
    write_file(&disk, b"old text")?;
    let mut editor = load(dir.path(), "reload.txt", 1024)?;
    editor.insert_str("modified ");
    editor.conflict = true;
    editor.cursor = editor.text.len();

    write_file(&disk, "é\nnew".as_bytes())?;
    editor.reload(dir.path())?;

    assert_eq!(editor.text, "é\nnew");
    assert_eq!(editor.original_text, "é\nnew");
    assert_eq!(editor.original_hash, content_hash("é\nnew"));
    assert!(!editor.dirty);
    assert!(!editor.conflict);
    assert!(editor.cursor <= editor.text.len());
    assert!(editor.text.is_char_boundary(editor.cursor));
    Ok(())
}

#[test]
fn traversal_and_outside_absolute_paths_are_rejected() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("inside.txt"), b"ok")?;
    let parent_traversal = load(dir.path(), "../outside.txt", 1024);
    assert!(parent_traversal.is_err());

    let outside_name = format!(
        "lumen-editor-outside-{}-{}.txt",
        std::process::id(),
        TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let outside = std::env::temp_dir().join(outside_name);
    write_file(&outside, b"secret")?;
    let outside_str = outside
        .to_str()
        .ok_or_else(|| "outside path is not UTF-8".to_owned())?;
    let absolute_outside = load(dir.path(), outside_str, 1024);
    assert!(absolute_outside.is_err());
    let _ = fs::remove_file(&outside);

    let absolute_inside = dir
        .path()
        .join("inside.txt")
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "inside path is not UTF-8".to_owned())?;
    let editor = load(dir.path(), &absolute_inside, 1024)?;
    assert_eq!(editor.path, "inside.txt");
    assert_eq!(editor.text, "ok");
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_outside_cwd_is_rejected() -> Result<(), String> {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new()?;
    let outside_name = format!(
        "lumen-editor-link-target-{}-{}.txt",
        std::process::id(),
        TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let outside = std::env::temp_dir().join(outside_name);
    write_file(&outside, b"secret")?;
    let link = dir.path().join("link.txt");
    symlink(&outside, &link).map_err(|err| err.to_string())?;

    let loaded = load(dir.path(), "link.txt", 1024);
    assert!(loaded.is_err());
    let _ = fs::remove_file(&outside);
    Ok(())
}

#[test]
fn binary_nul_and_oversized_files_are_rejected() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("binary.dat"), b"abc\0def")?;
    assert!(load(dir.path(), "binary.dat", 1024).is_err());

    write_file(&dir.path().join("big.txt"), b"12345")?;
    assert!(load(dir.path(), "big.txt", 4).is_err());
    let exact = load(dir.path(), "big.txt", 5)?;
    assert_eq!(exact.text, "12345");
    Ok(())
}

#[test]
fn unicode_cursor_moves_and_edits_are_safe() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("unicode.txt"), "aé😀b".as_bytes())?;
    let mut editor = load(dir.path(), "unicode.txt", 1024)?;

    editor.move_right();
    assert_eq!(editor.cursor, 1);
    editor.move_right();
    assert_eq!(editor.cursor, 3);
    assert!(editor.text.is_char_boundary(editor.cursor));

    editor.backspace();
    assert_eq!(editor.text, "a😀b");
    assert_eq!(editor.cursor, 1);
    assert!(editor.text.is_char_boundary(editor.cursor));

    editor.delete_forward();
    assert_eq!(editor.text, "ab");
    assert_eq!(editor.cursor, 1);

    editor.move_right();
    assert_eq!(editor.cursor, 2);
    editor.move_left();
    assert_eq!(editor.cursor, 1);
    editor.insert_char('é');
    assert_eq!(editor.text, "aéb");
    assert_eq!(editor.cursor, 3);
    editor.move_left();
    assert_eq!(editor.cursor, 1);
    assert!(editor.text.is_char_boundary(editor.cursor));
    Ok(())
}

#[test]
fn vertical_moves_preserve_approximate_column() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("lines.txt"), b"abc\nde\nfghi")?;
    let mut editor = load(dir.path(), "lines.txt", 1024)?;
    editor.move_down();
    assert_eq!(editor.cursor, 4);
    editor.move_right();
    editor.move_right();
    editor.move_down();
    assert_eq!(editor.cursor, 9);
    editor.move_down();
    assert_eq!(editor.cursor, 9);
    editor.move_up();
    assert_eq!(editor.cursor, 6);
    editor.move_up();
    assert_eq!(editor.cursor, 2);
    editor.move_up();
    assert_eq!(editor.cursor, 2);
    Ok(())
}

#[cfg(unix)]
#[test]
fn save_preserves_executable_permissions() -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new()?;
    let disk = dir.path().join("script.sh");
    write_file(&disk, b"#!/bin/sh\necho hi\n")?;
    fs::set_permissions(&disk, fs::Permissions::from_mode(0o755)).map_err(|err| err.to_string())?;
    let mut editor = load(dir.path(), "script.sh", 1024)?;
    editor.insert_str("# edit\n");
    editor.save(dir.path())?;
    let mode = fs::metadata(&disk)
        .map_err(|err| err.to_string())?
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o755);
    Ok(())
}

#[test]
fn grapheme_cluster_edits_do_not_split_zwj_emoji() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("emoji.txt"), "a👨‍👩‍👧b".as_bytes())?;
    let mut editor = load(dir.path(), "emoji.txt", 1024)?;
    editor.cursor = "a👨‍👩‍👧".len();
    editor.backspace();
    assert_eq!(editor.text, "ab");
    assert_eq!(editor.cursor, 1);
    editor.move_right();
    assert_eq!(editor.cursor, 2);
    editor.move_left();
    assert_eq!(editor.cursor, 1);
    editor.delete_forward();
    assert_eq!(editor.text, "a");
    assert_eq!(editor.cursor, 1);
    Ok(())
}

#[test]
fn crlf_bom_and_utf16_files_are_written_back_the_way_they_were_read() -> Result<(), String> {
    let dir = TempDir::new()?;
    let cases: [(&str, &[u8], &str, &[u8]); 3] = [
        ("crlf.txt", b"a\r\nb\r\n", "a\nb\nc\n", b"a\r\nb\r\nc\r\n"),
        (
            "bom.txt",
            b"\xEF\xBB\xBFhi\n",
            "hi\nthere\n",
            b"\xEF\xBB\xBFhi\nthere\n",
        ),
        (
            "wide.txt",
            b"\xFF\xFEh\x00i\x00\n\x00",
            "hi\n\u{1F600}\n",
            b"\xFF\xFEh\x00i\x00\n\x00=\xD8\x00\xDE\n\x00",
        ),
    ];
    for (name, original, new_text, expected) in cases {
        write_file(&dir.path().join(name), original)?;
        let mut editor = load(dir.path(), name, 1 << 20)?;
        editor.text = new_text.to_owned();
        editor.dirty = true;
        editor.save(dir.path())?;
        let written = fs::read(dir.path().join(name)).map_err(|e| e.to_string())?;
        assert_eq!(written, expected, "{name}");
        assert!(!editor.dirty && !editor.conflict);
    }
    Ok(())
}

#[test]
fn a_save_leaves_no_temporary_file_and_keeps_symlink_targets() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("real.txt"), b"one\n")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt"))
        .map_err(|e| e.to_string())?;
    let name = if cfg!(unix) { "link.txt" } else { "real.txt" };
    let mut editor = load(dir.path(), name, 1 << 20)?;
    editor.text = "two\n".into();
    editor.save(dir.path())?;
    assert_eq!(read_file(&dir.path().join("real.txt"))?, "two\n");
    #[cfg(unix)]
    assert!(
        fs::symlink_metadata(dir.path().join("link.txt"))
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
    );
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains(".lumen-edit-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temp files left behind: {leftovers:?}"
    );
    Ok(())
}

#[test]
fn changed_on_disk_notices_edits_made_by_other_programs_but_not_touches() -> Result<(), String> {
    let dir = TempDir::new()?;
    write_file(&dir.path().join("a.txt"), b"one\n")?;
    let editor = load(dir.path(), "a.txt", 1 << 20)?;
    assert!(!editor.changed_on_disk(dir.path()));
    write_file(&dir.path().join("a.txt"), b"two\n")?;
    assert!(editor.changed_on_disk(dir.path()));
    fs::remove_file(dir.path().join("a.txt")).map_err(|e| e.to_string())?;
    assert!(
        editor.changed_on_disk(dir.path()),
        "a deleted file counts as changed"
    );
    Ok(())
}
