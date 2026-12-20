//! A bot's home folder: `SOUL.md` (who it is), `MEMORY.md` (what it remembers), pointer files for
//! external agents, and folders for skills, chats and memory history.

use std::io;
use std::path::{Path, PathBuf};

use lumen_common::hash::sha256_hex;

/// File holding the bot's persona.
pub const SOUL_FILE: &str = "SOUL.md";
/// File holding the bot's facts.
pub const MEMORY_FILE: &str = "MEMORY.md";
/// File holding the bot's own MCP servers.
pub const MCP_FILE: &str = "mcp.json";
/// Largest soul or memory file the editor loads.
pub const MAX_FILE_BYTES: u64 = 256 * 1024;

/// What a new bot's soul says until the owner or the first chat replaces it.
#[must_use]
pub fn starter_soul(name: &str) -> String {
    format!(
        "# {name}\n\n\
         <!-- starter: replace this text. The bot rewrites it during its first chat. -->\n\n\
         I am {name}, a teammate who works in this folder.\n\n\
         ## How I work\n\n\
         - I keep answers short and say what I did.\n\
         - I ask before doing anything I cannot undo.\n\n\
         ## What I look after\n\n\
         - (Tell me what to watch and when to speak up.)\n"
    )
}

/// Whether `text` is still the untouched starter soul (so the first chat should set one up).
#[must_use]
pub fn is_starter_soul(text: &str) -> bool {
    text.trim().is_empty() || text.contains("<!-- starter:")
}

/// The first lines of a soul as a one-line description for lists.
#[must_use]
pub fn soul_description(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !line.starts_with("<!--")
                && !line.starts_with('-')
        })
        .unwrap_or_default()
        .chars()
        .take(140)
        .collect()
}

/// The pointer text written to `AGENTS.md` and `CLAUDE.md` so external CLI agents read the soul
/// and memory when launched in the folder.
#[must_use]
pub fn pointer_text(name: &str) -> String {
    format!(
        "# {name}\n\nYou are {name}. Read `{SOUL_FILE}` for who you are and `{MEMORY_FILE}` for what you \
         remember before you answer. Keep new facts in `{MEMORY_FILE}`, one bullet per fact.\n"
    )
}

/// Content hash used to notice that a file changed on disk.
#[must_use]
pub fn content_hash(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

/// A save found the file changed on disk since it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// What is on disk now.
    pub on_disk: String,
}

/// Why a home file operation failed.
#[derive(Debug)]
pub enum HomeError {
    Io(io::Error),
    Conflict(Conflict),
    TooLarge,
}

impl std::fmt::Display for HomeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Conflict(_) => f.write_str("the file changed on disk"),
            Self::TooLarge => f.write_str("the file is too large"),
        }
    }
}

impl std::error::Error for HomeError {}

impl From<io::Error> for HomeError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Read `path` as text (empty when missing), refusing files over [`MAX_FILE_BYTES`].
///
/// # Errors
/// Fails on I/O errors other than a missing file, and on oversized files.
pub fn read_text(path: &Path) -> Result<String, HomeError> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_FILE_BYTES => return Err(HomeError::TooLarge),
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(err) => return Err(err.into()),
    }
    Ok(std::fs::read_to_string(path)?)
}

/// Write `text` unless the file changed since `expected_hash` (the hash of what the editor
/// loaded); `None` skips the check. Returns the new content hash.
///
/// # Errors
/// [`HomeError::Conflict`] carries what is on disk; other failures are I/O errors.
pub fn write_checked(
    path: &Path,
    text: &str,
    expected_hash: Option<&str>,
) -> Result<String, HomeError> {
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(HomeError::TooLarge);
    }
    if let Some(expected) = expected_hash {
        let on_disk = read_text(path)?;
        if content_hash(&on_disk) != expected {
            return Err(HomeError::Conflict(Conflict { on_disk }));
        }
    }
    lumen_core::fsutil::write_atomic(path, text)?;
    Ok(content_hash(text))
}

/// Create the folder tree and the starter files that do not exist yet.
///
/// # Errors
/// Fails when a directory or file cannot be created.
pub fn init(dir: &Path, name: &str) -> io::Result<()> {
    for sub in ["memory", "skills", "chats"] {
        std::fs::create_dir_all(dir.join(sub))?;
    }
    let seed = |file: &str, text: String| -> io::Result<()> {
        let path = dir.join(file);
        if !path.exists() {
            lumen_core::fsutil::write_atomic(&path, text)?;
        }
        Ok(())
    };
    seed(SOUL_FILE, starter_soul(name))?;
    seed(MEMORY_FILE, "# Memory\n\n".to_owned())?;
    seed("AGENTS.md", pointer_text(name))?;
    seed("CLAUDE.md", pointer_text(name))
}

/// Largest avatar image accepted, in bytes.
pub const MAX_AVATAR_BYTES: usize = 2 * 1024 * 1024;

/// Recognised image type from its leading bytes: `png`, `jpg`, `gif` or `webp`.
#[must_use]
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Save an uploaded avatar (PNG, JPEG, GIF or WebP up to [`MAX_AVATAR_BYTES`]) into the bot home
/// as `avatar.<ext>` and remove any older `avatar.*` file. Returns the stored file name.
///
/// # Errors
/// The file is too large, is not a supported image, or cannot be written.
pub fn save_avatar(dir: &Path, bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return Err("the avatar must be an image up to 2 MB".to_owned());
    }
    let ext =
        image_extension(bytes).ok_or_else(|| "use a PNG, JPEG, GIF or WebP image".to_owned())?;
    std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let name = format!("avatar.{ext}");
    let path = dir.join(&name);
    lumen_core::fsutil::write_atomic(&path, bytes).map_err(|err| err.to_string())?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name != name
                && file_name.starts_with("avatar.")
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(name)
}

/// The stored avatar path of a bot, refusing anything that is not a plain `avatar.<ext>` file.
#[must_use]
pub fn avatar_path(dir: &Path, avatar: &str) -> Option<PathBuf> {
    if avatar.is_empty()
        || !avatar.starts_with("avatar.")
        || avatar.contains(['/', '\\'])
        || avatar.contains("..")
        || avatar.len() > 40
    {
        return None;
    }
    let path = dir.join(avatar);
    path.is_file().then_some(path)
}

/// Where chats of one conversation are logged inside the home folder.
#[must_use]
pub fn chat_log_path(dir: &Path, key: &str) -> PathBuf {
    let safe: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    dir.join("chats").join(format!("{safe}.jsonl"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn starter_soul_is_detected_until_edited() {
        let soul = starter_soul("Ada");
        assert!(is_starter_soul(&soul));
        assert!(!is_starter_soul("# Ada\nI review pull requests.\n"));
        assert_eq!(
            soul_description("# Ada\n\nI review pull requests.\n"),
            "I review pull requests."
        );
    }

    #[test]
    fn init_seeds_files_once_and_keeps_edits() {
        let dir = TestDir::new("home-init");
        let home = dir.join("ada");
        init(&home, "Ada").expect("init");
        std::fs::write(home.join(SOUL_FILE), "mine").expect("edit");
        init(&home, "Ada").expect("init again");
        assert_eq!(
            std::fs::read_to_string(home.join(SOUL_FILE)).expect("read"),
            "mine"
        );
        assert!(home.join("AGENTS.md").is_file() && home.join("CLAUDE.md").is_file());
        assert!(home.join("skills").is_dir() && home.join("memory").is_dir());
    }

    #[test]
    fn checked_write_detects_a_changed_file() {
        let dir = TestDir::new("home-check");
        let path = dir.join(SOUL_FILE);
        let first = write_checked(&path, "one", None).expect("write");
        let second = write_checked(&path, "two", Some(&first)).expect("write");
        std::fs::write(&path, "changed elsewhere").expect("external edit");
        match write_checked(&path, "three", Some(&second)) {
            Err(HomeError::Conflict(conflict)) => assert_eq!(conflict.on_disk, "changed elsewhere"),
            other => panic!("expected conflict, got {other:?}"),
        }
        assert_eq!(read_text(&path).expect("read"), "changed elsewhere");
    }

    #[test]
    fn oversized_files_are_refused() {
        let dir = TestDir::new("home-big");
        let path = dir.join("big.md");
        let big = "x".repeat(MAX_FILE_BYTES as usize + 1);
        assert!(matches!(
            write_checked(&path, &big, None),
            Err(HomeError::TooLarge)
        ));
    }

    #[test]
    fn chat_log_names_are_flat() {
        let path = chat_log_path(Path::new("/h"), "telegram/../x:1");
        assert_eq!(path, Path::new("/h/chats/telegram____x_1.jsonl"));
    }

    #[test]
    fn avatars_are_validated_replaced_and_confined_to_the_home() {
        let dir = TestDir::new("home-avatar");
        let png = b"\x89PNG\r\n\x1a\nrest";
        assert_eq!(save_avatar(&dir, png).unwrap(), "avatar.png");
        assert!(avatar_path(&dir, "avatar.png").is_some());
        assert!(avatar_path(&dir, "../avatar.png").is_none());
        assert!(avatar_path(&dir, "soul.md").is_none());
        // Replacing with a JPEG removes the old PNG.
        let jpg = b"\xff\xd8\xff\xe0rest";
        assert_eq!(save_avatar(&dir, jpg).unwrap(), "avatar.jpg");
        assert!(!dir.join("avatar.png").exists());
        assert!(avatar_path(&dir, "avatar.png").is_none());
        assert!(avatar_path(&dir, "avatar.jpg").is_some());
        // Bad bytes and oversized files are refused.
        assert!(save_avatar(&dir, b"not an image").is_err());
        assert!(save_avatar(&dir, &vec![0u8; MAX_AVATAR_BYTES + 1]).is_err());
        assert_eq!(image_extension(b"GIF89a..."), Some("gif"));
        assert_eq!(image_extension(b"RIFFxxxxWEBP..."), Some("webp"));
    }
}
