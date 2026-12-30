#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod common;

use common::write_file;
use lumen_agent_history::{PREFS_FILE, load_prefs, prefs_path, save_prefs};
use lumen_agent_history::{Source, SourcePrefs};
use lumen_common::testutil::TestDir;

#[test]
fn missing_or_damaged_prefs_mean_every_source_off() {
    let temp = TestDir::new("prefs");
    let prefs = load_prefs(temp.path());
    assert!(prefs.enabled.is_empty());
    assert!(!prefs.rate_limit_polling);
    assert!(prefs.local_only);
    assert_eq!(prefs_path(temp.path()), temp.path().join(PREFS_FILE));
    write_file(temp.path(), PREFS_FILE, b"{broken");
    assert!(load_prefs(temp.path()).enabled.is_empty());
}

#[test]
fn prefs_round_trip_and_owner_only_mode() {
    let temp = TestDir::new("prefs-save");
    let mut prefs = SourcePrefs::default();
    prefs.set_enabled(Source::Claude, true);
    prefs.set_enabled(Source::Gemini, true);
    prefs.set_enabled(Source::Claude, true);
    prefs.rate_limit_polling = true;
    save_prefs(temp.path(), &prefs).expect("prefs save");
    let loaded = load_prefs(temp.path());
    assert_eq!(loaded, prefs);
    assert_eq!(loaded.enabled, vec![Source::Claude, Source::Gemini]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(prefs_path(temp.path()))
            .expect("meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}
