//! Where a polling connector left off: one small file per bot holding its offset or cursor.

use std::path::PathBuf;
use std::str::FromStr;

use super::ConnectorEnv;

/// `<state dir>/<service>-<bot>.<extension>`; `None` when the position is kept in memory only.
pub(super) fn state_path(env: &ConnectorEnv, service: &str, extension: &str) -> Option<PathBuf> {
    env.state_dir
        .as_ref()
        .map(|dir| dir.join(format!("{service}-{}.{extension}", env.bot_id)))
}

/// The saved number; `None` when nothing readable is stored.
pub(super) fn load<T: FromStr>(path: Option<PathBuf>) -> Option<T> {
    let text = std::fs::read_to_string(path?).ok()?;
    text.trim().parse().ok()
}

/// Replace the saved state atomically. Best effort: a failed save repeats work after a restart.
pub(super) fn save(path: Option<PathBuf>, text: &str) {
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = lumen_core::fsutil::write_atomic(&path, text);
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;

    use super::*;

    #[test]
    fn a_saved_number_reads_back_and_creates_its_folder() {
        let dir = TestDir::new("bot-resume");
        let path = dir.join("state").join("telegram-b.offset");
        assert_eq!(load::<i64>(Some(path.clone())), None);
        save(Some(path.clone()), "42");
        assert_eq!(load::<i64>(Some(path.clone())), Some(42));
        std::fs::write(&path, "not a number").unwrap();
        assert_eq!(load::<i64>(Some(path)), None);
        assert_eq!(load::<i64>(None), None);
        save(None, "1");
    }
}
