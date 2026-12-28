//! The stored level: `command-sandbox.json` in the data folder.

use std::io::{ErrorKind, Write as _};
use std::path::Path;

use super::Level;

const FILE: &str = "command-sandbox.json";

/// The level chosen for `data_dir`. No file means [`Level::Off`]; a file that cannot be read
/// or understood means [`Level::Offline`], so damage never removes the sandbox.
#[must_use]
pub fn load_level(data_dir: &Path) -> Level {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(level) = scoped::current() {
        return level;
    }
    match std::fs::read_to_string(data_dir.join(FILE)) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|value| value["level"].as_str().and_then(Level::parse))
            .unwrap_or(Level::Offline),
        Err(err) if err.kind() == ErrorKind::NotFound => Level::Off,
        Err(_) => Level::Offline,
    }
}

/// Store `level` for `data_dir`, replacing the file in one step.
///
/// # Errors
///
/// The file cannot be written.
pub fn save_level(data_dir: &Path, level: Level) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        let staged = data_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        let mut file = std::fs::File::create(&staged)?;
        file.write_all(format!("{{\"level\":\"{}\"}}\n", level.id()).as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&staged, data_dir.join(FILE))
    };
    write().map_err(|err| format!("cannot save the command sandbox level: {err}"))
}

#[cfg(any(test, feature = "test-support"))]
mod scoped {
    use std::cell::Cell;

    use super::Level;

    thread_local! {
        static LEVEL: Cell<Option<Level>> = const { Cell::new(None) };
    }

    pub(super) fn current() -> Option<Level> {
        LEVEL.get()
    }

    /// Restores the previous level of this thread when dropped.
    #[must_use = "the level applies only while the guard lives"]
    #[derive(Debug)]
    pub struct ScopedLevel(Option<Level>);

    /// Make [`super::load_level`] return `level` on this thread.
    pub fn scoped_level(level: Level) -> ScopedLevel {
        ScopedLevel(LEVEL.replace(Some(level)))
    }

    impl Drop for ScopedLevel {
        fn drop(&mut self) {
            LEVEL.set(self.0);
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use scoped::{ScopedLevel, scoped_level};
