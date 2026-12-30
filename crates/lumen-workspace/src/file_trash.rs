//! Moving a path to the operating system's Trash instead of deleting it.
//!
//! macOS: `~/.Trash`. Linux: the XDG trash (`$XDG_DATA_HOME/Trash`, with the `.trashinfo` record
//! other file managers read to restore it). Elsewhere, or when the path is on another volume
//! (a rename cannot cross one), there is no trash for it and the caller asks before deleting for
//! good.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use lumen_common::host::home_dir;
use lumen_common::proc::powershell;

/// Why a path could not go to the Trash.
#[derive(Debug, PartialEq, Eq)]
pub enum TrashError {
    /// No trash on this system, or the path lives on a volume it does not cover.
    Unavailable,
    Failed(String),
}

/// A path that went to the Trash and where it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    pub original: PathBuf,
    pub in_trash: PathBuf,
}

/// The trash folder files are moved into on this system.
pub fn default_trash_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(recycle_bin());
    }
    if cfg!(target_os = "macos") {
        return home_dir().map(|home| home.join(".Trash"));
    }
    if cfg!(all(unix, not(target_os = "macos"))) {
        let data = lumen_common::host::dir_var(lumen_core::env::XDG_DATA_HOME)
            .filter(|path| path.is_absolute())
            .or_else(|| home_dir().map(|home| home.join(".local/share")))?;
        return Some(data.join("Trash/files"));
    }
    None
}

/// A name in `dir` that does not exist yet: `name`, `name 2`, `name 3`, ...
fn unique_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} {n}{ext}")))
        .find(|candidate| fs::symlink_metadata(candidate).is_err())
        .unwrap_or(first)
}

/// Move `path` into `trash` (created when missing) under a unique name.
pub fn move_to_trash(path: &Path, trash: &Path) -> Result<Trashed, TrashError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| TrashError::Failed("the path has no name".into()))?;
    if trash == recycle_bin() {
        return recycle(path);
    }
    fs::create_dir_all(trash).map_err(|err| TrashError::Failed(err.to_string()))?;
    let target = unique_name(trash, name);
    match fs::rename(path, &target) {
        Ok(()) => {
            write_trashinfo(trash, &target, path);
            Ok(Trashed {
                original: path.to_path_buf(),
                in_trash: target,
            })
        }
        // EXDEV (another volume) and permission problems both mean "not here".
        Err(err) if err.kind() == std::io::ErrorKind::CrossesDevices => {
            Err(TrashError::Unavailable)
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            Err(TrashError::Unavailable)
        }
        Err(err) => Err(TrashError::Failed(err.to_string())),
    }
}

/// Network paths and links are refused: the shell would delete them for good or follow them.
fn recycle(path: &Path) -> Result<Trashed, TrashError> {
    let meta = fs::symlink_metadata(path).map_err(|err| TrashError::Failed(err.to_string()))?;
    if meta.file_type().is_symlink() || path.to_string_lossy().starts_with(r"\\") {
        return Err(TrashError::Unavailable);
    }
    let output = recycle_command(path)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|err| TrashError::Failed(err.to_string()))?;
    if !output.status.success() || path.exists() {
        return Err(TrashError::Failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(Trashed {
        original: path.to_path_buf(),
        in_trash: recycle_bin(),
    })
}

/// The XDG spec's restore record, beside `files/` in `info/`.
fn write_trashinfo(trash_files: &Path, target: &Path, original: &Path) {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return;
    }
    let (Some(info_dir), Some(name)) = (
        trash_files.parent().map(|trash| trash.join("info")),
        target.file_name().and_then(|name| name.to_str()),
    ) else {
        return;
    };
    let _ = fs::create_dir_all(&info_dir);
    let record = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        original.display(),
        lumen_core::timeutil::now_secs()
    );
    let _ = lumen_core::fsutil::write_atomic(&info_dir.join(format!("{name}.trashinfo")), record);
}

/// Put a trashed path back where it came from. Refuses to overwrite.
pub fn restore(trashed: &Trashed) -> Result<(), String> {
    if trashed.in_trash == recycle_bin() {
        return Err(lumen_i18n::tr_with(
            "platform.files.restore_from_recycle_bin",
            &[("path", &trashed.original.display())],
        ));
    }
    if fs::symlink_metadata(&trashed.original).is_ok() {
        return Err(lumen_i18n::tr_with(
            "korean.msg.exists_again",
            &[("a1", &trashed.original.display())],
        ));
    }
    if let Some(parent) = trashed.original.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::rename(&trashed.in_trash, &trashed.original).map_err(|err| err.to_string())
}

/// Stands for the Windows Recycle Bin where a trash folder path is expected.
pub fn recycle_bin() -> PathBuf {
    PathBuf::from("::recycle-bin")
}

/// Send `path` to the Windows Recycle Bin.
pub fn recycle_command(path: &Path) -> Command {
    let mut command = powershell(
        "$ErrorActionPreference='Stop';Add-Type -AssemblyName Microsoft.VisualBasic;$p=$env:LUMEN_PATH;if([IO.Directory]::Exists($p)){[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p,'OnlyErrorDialogs','SendToRecycleBin')}else{[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p,'OnlyErrorDialogs','SendToRecycleBin')}",
    );
    command.env("LUMEN_PATH", path);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-trash", tag)
    }

    #[test]
    fn a_trashed_file_keeps_its_content_and_a_clashing_name_gets_a_number() {
        let dir = scratch("names");
        let trash = dir.join("Trash");
        for round in 0..3 {
            let file = dir.join("notes.txt");
            fs::write(&file, format!("v{round}")).unwrap();
            let trashed = move_to_trash(&file, &trash).unwrap();
            assert!(!file.exists());
            assert_eq!(
                fs::read_to_string(&trashed.in_trash).unwrap(),
                format!("v{round}")
            );
        }
        let mut names: Vec<String> = fs::read_dir(&trash)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["notes 2.txt", "notes 3.txt", "notes.txt"]);
    }

    #[test]
    fn a_folder_moves_whole_and_restores_where_it_was() {
        let dir = scratch("folder");
        let folder = dir.join("proj/src");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.rs"), "a").unwrap();
        let trashed = move_to_trash(&folder, &dir.join("Trash")).unwrap();
        assert!(!folder.exists());
        restore(&trashed).unwrap();
        assert_eq!(fs::read_to_string(folder.join("a.rs")).unwrap(), "a");
        // Nothing is overwritten on restore.
        let again = move_to_trash(&folder, &dir.join("Trash")).unwrap();
        fs::create_dir_all(&folder).unwrap();
        assert!(restore(&again).is_err());
    }

    #[test]
    fn a_link_is_trashed_as_a_link() {
        let dir = scratch("link");
        let target = dir.join("target.txt");
        fs::write(&target, "t").unwrap();
        #[cfg(unix)]
        {
            let link = dir.join("link");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            move_to_trash(&link, &dir.join("Trash")).unwrap();
            assert!(target.exists(), "the target stays");
        }
    }

    #[test]
    fn the_recycle_bin_command_never_splices_the_path_into_its_script() {
        let command = recycle_command(Path::new("C:\\it's"));
        assert!(
            !command
                .get_args()
                .any(|arg| arg.to_string_lossy().contains("it's"))
        );
    }
}
