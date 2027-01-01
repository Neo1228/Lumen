//! The filter of a repository runs in the sandbox to tell whether a file is changed.
#![cfg(unix)]

use super::*;

/// A filter that takes lines out, and would leave a mark wherever it can write.
#[test]
fn a_filter_tells_what_is_changed_and_writes_nothing() {
    if !available() {
        return;
    }
    let fx = fixture();
    let ws = &fx.workspace;
    crate::testutil::init_repo(ws);
    std::fs::write(ws.join(".gitattributes"), "*.env filter=strip\n").expect("attributes");
    for name in ["a.env", "b.env"] {
        std::fs::write(ws.join(name), "one\n").expect("file");
    }
    crate::testutil::git(ws, &["add", "-A"]);
    crate::testutil::git(ws, &["commit", "-qm", "a"]);
    let marks = [ws.join("mark"), ws.join(".git/mark"), fx.home.join("mark")];
    let touch = |mark: &PathBuf| format!("touch '{}' 2>/dev/null; ", mark.display());
    let touch: String = marks.iter().map(touch).collect();
    let clean = format!("{touch}sed '/LOCAL/d'");
    crate::testutil::git(ws, &["config", "filter.strip.clean", &clean]);
    std::fs::write(ws.join("a.env"), "one\nLOCAL\n").expect("file");
    std::fs::write(ws.join("b.env"), "one\nLOCAL\ntwo\n").expect("file");

    let ask = || unchanged_when_filtered(ws, &fx.data, &["a.env", "b.env"]);
    let unchanged = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(ask(), unchanged(&["a.env"]));
    assert!(marks.iter().all(|mark| !mark.exists()), "the filter wrote");
    // The same answer without asking, and a new one when a file changed.
    assert_eq!(ask(), unchanged(&["a.env"]));
    std::fs::write(ws.join("b.env"), "one\nLOCAL\nLOCAL\n").expect("file");
    assert_eq!(ask(), unchanged(&["a.env", "b.env"]));
    // One that fails or never ends leaves the files listed.
    crate::testutil::git(ws, &["config", "filter.strip.clean", "false"]);
    crate::testutil::git(ws, &["config", "filter.strip.required", "true"]);
    assert_eq!(ask(), unchanged(&[]));
    crate::testutil::git(ws, &["config", "filter.strip.clean", "sleep 600"]);
    assert_eq!(ask(), unchanged(&[]));
}
