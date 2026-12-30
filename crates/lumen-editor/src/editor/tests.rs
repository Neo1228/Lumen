//! Editor buffer, path sandboxing and atomic save tests.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use lumen_common::testutil::TestDir;
static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    fs::write(path, content).map_err(|err| err.to_string())
}

fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| err.to_string())
}

#[test]
fn load_insert_save_persists_and_clears_dirty() -> Result<(), String> {
    let dir = TestDir::new("editor");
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
    let dir = TestDir::new("editor");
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
    let dir = TestDir::new("editor");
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
    let dir = TestDir::new("editor");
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

    let dir = TestDir::new("editor");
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
    let dir = TestDir::new("editor");
    write_file(&dir.path().join("binary.dat"), b"abc\0def")?;
    assert!(load(dir.path(), "binary.dat", 1024).is_err());

    write_file(&dir.path().join("big.txt"), b"12345")?;
    assert!(load(dir.path(), "big.txt", 4).is_err());
    let exact = load(dir.path(), "big.txt", 5)?;
    assert_eq!(exact.text, "12345");
    Ok(())
}

#[test]
fn crlf_bom_and_utf16_files_are_written_back_the_way_they_were_read() -> Result<(), String> {
    let dir = TestDir::new("editor");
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
    let dir = TestDir::new("editor");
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
fn a_detached_save_keeps_text_typed_after_the_snapshot_dirty() -> Result<(), String> {
    let dir = TestDir::new("editor");
    write_file(&dir.path().join("a.txt"), b"one")?;
    let mut editor = load(dir.path(), "a.txt", 1024)?;
    editor.insert_str("x");
    let request = editor.save_request(dir.path(), false)?;
    editor.insert_str("y");
    let receipt = request.run()?;
    editor.apply_save(receipt);
    assert_eq!(read_file(&dir.path().join("a.txt"))?, "xone");
    assert!(editor.dirty, "the later keystroke is not on disk");
    assert_eq!(editor.original_text, "xone");
    editor.save(dir.path())?;
    assert!(!editor.dirty);
    assert_eq!(read_file(&dir.path().join("a.txt"))?, "xyone");
    Ok(())
}

#[test]
fn a_detached_save_refuses_a_file_that_changed_since_the_read() -> Result<(), String> {
    let dir = TestDir::new("editor");
    write_file(&dir.path().join("a.txt"), b"one")?;
    let mut editor = load(dir.path(), "a.txt", 1024)?;
    editor.insert_str("x");
    let request = editor.save_request(dir.path(), false)?;
    write_file(&dir.path().join("a.txt"), b"other")?;
    assert_eq!(request.run().err().as_deref(), Some(DISK_CHANGED));
    assert_eq!(read_file(&dir.path().join("a.txt"))?, "other");
    let forced = editor.save_request(dir.path(), true)?.run()?;
    editor.apply_save(forced);
    assert_eq!(read_file(&dir.path().join("a.txt"))?, "xone");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_read_only_file_is_replaced_only_when_the_user_insists() -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TestDir::new("editor-readonly");
    let path = dir.path().join("a.txt");
    write_file(&path, b"old")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).map_err(|e| e.to_string())?;
    let mut editor = load(dir.path(), "a.txt", 1024)?;
    editor.insert_str("new ");
    assert_eq!(editor.save(dir.path()), Err(READ_ONLY.to_owned()));
    assert_eq!(read_file(&path)?, "old");
    editor.force_save(dir.path())?;
    assert_eq!(read_file(&path)?, "new old");
    let mode = fs::metadata(&path)
        .map_err(|e| e.to_string())?
        .permissions();
    assert_eq!(mode.mode() & 0o777, 0o444);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_save_keeps_hard_links_and_extended_attributes() -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let dir = TestDir::new("editor-metadata");
    let (path, link) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    write_file(&path, b"a longer old text")?;
    fs::hard_link(&path, &link).map_err(|e| e.to_string())?;
    let tagged = cfg!(target_os = "macos")
        && lumen_common::proc::command("/usr/bin/xattr")
            .args(["-w", "user.lumen", "kept"])
            .arg(&path)
            .status()
            .is_ok_and(|status| status.success());
    let inode = fs::metadata(&path).map_err(|e| e.to_string())?.ino();
    let mut editor = load(dir.path(), "a.txt", 1024)?;
    editor.text = "new".to_owned();
    editor.save(dir.path())?;
    assert_eq!(read_file(&link)?, "new");
    assert_eq!(fs::metadata(&path).map_err(|e| e.to_string())?.ino(), inode);
    if tagged {
        let out = lumen_common::proc::command("/usr/bin/xattr")
            .args(["-p", "user.lumen"])
            .arg(&path)
            .output()
            .map_err(|e| e.to_string())?;
        assert_eq!(out.stdout, b"kept\n");
    }
    // Only the file and its link: the safety copy is gone.
    assert_eq!(
        fs::read_dir(dir.path()).map_err(|e| e.to_string())?.count(),
        2
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_cut_off_save_offers_the_old_text_and_a_whole_one_does_not() -> Result<(), String> {
    let dir = TestDir::new("editor-cut-off");
    let target = dir.path().join(".env");
    write_file(&target, b"KEY=old\n")?;
    let kept = safety::Kept {
        root: dir.path().to_path_buf(),
        path: ".env".to_owned(),
    };
    let copy = safety::keep(&kept, b"KEY=old\n", b"KEY=new\n").map_err(|e| e.to_string())?;
    let folder = copy
        .path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    // Nothing of the safety copy is in the project.
    assert!(!folder.starts_with(dir.path()));
    assert!(matches!(interrupted_save(&folder), Some(None)));
    write_file(&target, b"KE")?;
    let cut = interrupted_save(&folder).flatten().ok_or("not offered")?;
    assert_eq!(
        (cut.path.as_str(), cut.old_text.as_str()),
        (".env", "KEY=old\n")
    );
    copy.remove();
    assert!(!folder.exists());
    Ok(())
}
