//! Browser library drawers: bookmarks, history, downloads, New Tab page and tab reordering.

use std::fs;

use lumen_integrations::browser::append_visit;

use super::model::BrowserOverlay;
use crate::State;

fn temp_dir(name: &str) -> std::path::PathBuf {
    // These tests drive tab, drawer and toolbar state only: no real browser may start.
    super::actions::SUPPRESS_BROWSER_OPS.with(|flag| flag.set(true));
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-r27-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn bookmarks_toggle_remove_and_persist_across_sessions() {
    let dir = temp_dir("bookmarks");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.cwd = dir.clone();
    state.browser_ui.open = true;
    state.browser_ui.page.url = "https://docs.test/guide".into();
    state.browser_ui.page.title = "Docs guide".into();
    assert!(!state.browser().is_bookmarked("https://docs.test/guide"));
    state.browser_toggle_bookmark();
    assert!(state.browser().is_bookmarked("https://docs.test/guide"));
    assert_eq!(state.browser().bookmarks[0].title, "Docs guide");
    assert!(data.join("browser-bookmarks.json").is_file());
    // A fresh state loads the saved list when the drawer opens.
    let mut reloaded = State::new_with_data_dir(data.clone());
    reloaded.cwd = dir.clone();
    assert!(reloaded.browser().bookmarks.is_empty());
    reloaded.browser_bookmarks_open();
    assert_eq!(reloaded.browser().overlay, BrowserOverlay::Bookmarks);
    assert_eq!(reloaded.browser().bookmarks.len(), 1);
    assert_eq!(
        reloaded.browser().bookmarks[0].url,
        "https://docs.test/guide"
    );
    // Toggling again removes the bookmark and saves the empty list.
    reloaded.browser_ui.page.url = "https://docs.test/guide".into();
    reloaded.browser_toggle_bookmark();
    assert!(reloaded.browser().bookmarks.is_empty());
    let mut again = State::new_with_data_dir(data);
    again.cwd = dir.clone();
    again.browser_load_bookmarks();
    assert!(again.browser().bookmarks.is_empty());
    // Removing by row index also works.
    again
        .browser_ui
        .bookmarks
        .push(super::model::BrowserBookmark {
            url: "https://one.test".into(),
            title: "One".into(),
        });
    again
        .browser_ui
        .bookmarks
        .push(super::model::BrowserBookmark {
            url: "https://two.test".into(),
            title: "Two".into(),
        });
    again.browser_bookmark_remove(0);
    assert_eq!(again.browser().bookmarks.len(), 1);
    assert_eq!(again.browser().bookmarks[0].title, "Two");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn history_drawer_loads_workspace_visits_and_filters_them() {
    let dir = temp_dir("history");
    let data = dir.join("data");
    fs::create_dir_all(&data).ok();
    let mut state = State::new_with_data_dir(data.clone());
    state.cwd = dir.clone();
    append_visit(&dir, &data, "https://docs.test/guide", "Guide").expect("visit");
    append_visit(&dir, &data, "https://local.test:3000", "Local app").expect("visit");
    state.browser_history_open();
    assert_eq!(state.browser().overlay, BrowserOverlay::History);
    assert_eq!(state.browser().history.len(), 2);
    assert_eq!(state.browser().filtered_history().len(), 2);
    state.browser_history_set_query("local");
    let filtered = state.browser().filtered_history();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "Local app");
    state.browser_history_set_query("GUIDE");
    assert_eq!(state.browser().filtered_history().len(), 1);
    state.browser_history_set_query("missing");
    assert!(state.browser().filtered_history().is_empty());
    // Toggling the button closes the drawer; closing clears whichever overlay is open.
    state.browser_history_open();
    assert_eq!(state.browser().overlay, BrowserOverlay::None);
    state.browser_downloads_open();
    assert_eq!(state.browser().overlay, BrowserOverlay::Downloads);
    state.browser_close_overlay();
    assert_eq!(state.browser().overlay, BrowserOverlay::None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cookie_import_reads_a_fixture_file_into_the_private_store() {
    let dir = temp_dir("cookie-import");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    let file = dir.join("cookies.txt");
    fs::write(
        &file,
        "# Netscape HTTP Cookie File\n\
         .fixture.test\tTRUE\t/\tTRUE\t4102444800\tsid\tsecret-value\n\
         #HttpOnly_app.fixture.test\tFALSE\t/\tTRUE\t0\ttoken\tsecret-two\n\
         .gone.test\tTRUE\t/\tFALSE\t1000\told\t1\n",
    )
    .expect("write fixture");
    assert_eq!(state.browser_imported_cookie_count(), 0);
    state.browser_import_cookies(&file.to_string_lossy());
    assert_eq!(state.browser_imported_cookie_count(), 2);
    let note = state.status().to_owned();
    assert!(
        note.contains("2 cookies") && note.contains("1 entry skipped"),
        "{note}"
    );
    assert!(!note.contains("secret-value"));
    // A second import of the same cookies replaces instead of duplicating.
    state.browser_import_cookies(&file.to_string_lossy());
    assert_eq!(state.browser_imported_cookie_count(), 2);
    // Failures name the reason and leave the store alone.
    state.browser_import_cookies(&dir.join("missing.txt").to_string_lossy());
    assert!(
        state.status().starts_with("Cookie import failed"),
        "{}",
        state.status()
    );
    state.browser_import_cookies("   ");
    assert!(
        state.status().contains("Enter the path"),
        "{}",
        state.status()
    );
    assert_eq!(state.browser_imported_cookie_count(), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(lumen_integrations::browser::store_path(&data))
            .expect("store")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    state.browser_forget_imported_cookies();
    assert_eq!(state.browser_imported_cookie_count(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn browser_dialog_validation_keeps_invalid_input_open_with_feedback() {
    use crate::SettingsField;
    let dir = temp_dir("dialog-validation");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data);
    state.cwd = dir.clone();
    state.browser_dialog_open("profile");
    state.settings_set_text(SettingsField::BrowserProfileName, "   ");
    state.browser_profile_create();
    assert_eq!(state.pane_prefs().browser_dialog, "profile");
    assert!(!state.pane_prefs().browser_dialog_error.is_empty());
    state.settings_set_text(SettingsField::BrowserProfileName, "default");
    state.browser_profile_create();
    assert_eq!(state.pane_prefs().browser_dialog, "profile");
    state.settings_set_text(SettingsField::BrowserProfileName, "Work");
    state.browser_profile_create();
    assert_eq!(state.pane_prefs().browser_dialog, "");
    assert_eq!(state.pane_prefs().browser_profiles, vec!["Work".to_owned()]);
    state.browser_dialog_open("profile");
    state.settings_set_text(SettingsField::BrowserProfileName, "work");
    state.browser_profile_create();
    assert_eq!(state.pane_prefs().browser_dialog, "profile");
    assert!(state.pane_prefs().browser_dialog_error.contains("work"));
    state.browser_profile_remove("Work");
    assert!(state.pane_prefs().browser_profiles.is_empty());

    state.browser_dialog_open("permissions");
    for bad in ["", "not a host", "../escape", "nodot"] {
        state.settings_set_text(SettingsField::BrowserSiteOrigin, bad);
        state.browser_permission_add();
        assert_eq!(
            state.pane_prefs().browser_site_permissions.len(),
            0,
            "{bad}"
        );
        assert!(!state.pane_prefs().browser_dialog_error.is_empty());
    }
    state.settings_set_text(
        SettingsField::BrowserSiteOrigin,
        "https://Docs.Acme.Test/path",
    );
    state.browser_permission_add();
    assert!(state.pane_prefs().browser_dialog_error.is_empty());
    assert_eq!(
        state
            .pane_prefs()
            .browser_site_permissions
            .get("docs.acme.test")
            .map(String::as_str),
        Some("Allow")
    );
    let _ = fs::remove_dir_all(&dir);
}
