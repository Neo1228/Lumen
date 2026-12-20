//! Browser library drawers: bookmarks, history, downloads, New Tab page and tab reordering.

use std::fs;

use lumen_input::{ChordMods, PointerDown};
use lumen_integrations::browser::{DownloadNotice, DownloadState, PageTarget, append_visit};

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

fn seeded_tabs() -> Vec<PageTarget> {
    ["Alpha", "Beta", "Gamma"]
        .iter()
        .enumerate()
        .map(|(index, name)| PageTarget {
            id: format!("T{index}"),
            url: format!("https://{}.test/", name.to_lowercase()),
            title: (*name).to_owned(),
            ws_url: format!("ws://127.0.0.1:9222/devtools/page/T{index}"),
        })
        .collect()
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
fn downloads_drawer_keeps_progress_and_dismiss_clears_it() {
    let dir = temp_dir("downloads");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = dir.clone();
    state.browser_downloads_open();
    assert_eq!(state.browser().overlay, BrowserOverlay::Downloads);
    assert!(state.browser().downloads.is_empty());
    state.browser_ui.downloads.push(DownloadNotice {
        guid: "d1".into(),
        filename: "report.pdf".into(),
        state: DownloadState::InProgress,
        received_bytes: 42,
        total_bytes: Some(100),
    });
    assert!(state.browser().downloads[0].label().contains("42%"));
    state.browser_dismiss_downloads();
    assert!(state.browser().downloads.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn new_tab_page_and_tab_reordering() {
    let dir = temp_dir("tabs");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = dir.clone();
    state.browser_ui.open = true;
    state.browser_ui.tabs = seeded_tabs();
    state.browser_ui.active_tab = Some("T1".into());
    state.browser_ui.page.url = "https://beta.test/".into();
    state.browser_new_tab();
    assert!(state.browser().new_tab);
    assert!(state.browser().address.is_empty());
    assert_eq!(state.browser().overlay, BrowserOverlay::None);
    // Selecting a real tab leaves the New Tab page.
    state.browser_select_tab("T0");
    assert!(!state.browser().new_tab);
    // Direct reorder keeps the active tab id.
    state.browser_ui.active_tab = Some("T1".into());
    assert!(state.browser_reorder_tab(0, 2));
    let order: Vec<&str> = state
        .browser()
        .tabs
        .iter()
        .map(|tab| tab.id.as_str())
        .collect();
    assert_eq!(order, ["T1", "T2", "T0"]);
    assert_eq!(state.browser().active_tab.as_deref(), Some("T1"));
    assert!(state.browser_tab_move("T0", -1));
    let order: Vec<&str> = state
        .browser()
        .tabs
        .iter()
        .map(|tab| tab.id.as_str())
        .collect();
    assert_eq!(order, ["T1", "T0", "T2"]);
    assert!(!state.browser_tab_move("T0", 0));
    assert!(!state.browser_reorder_tab(0, 9));
    // Dragging a tab row onto another row reorders on release.
    state.viewport = (1200.0, 800.0);
    state.browser_ui.tabs = seeded_tabs();
    let (vx, vy, _, _) = state.browser_viewport_rect(1200.0, 800.0);
    let start_y = vy + 32.0 + 10.0;
    let end_y = vy + 32.0 + 44.0 + 10.0;
    let down = PointerDown {
        x: 40.0,
        y: start_y,
        key: Some("browser.tab.0".into()),
        mods: ChordMods::default(),
        clicks: 1,
    };
    assert!(
        !state.browser_pointer_down(&down),
        "tab press stays a click"
    );
    assert!(state.browser().tab_drag.is_some());
    let _ = state.browser_pointer_move(vx + 60.0, end_y);
    let _ = state.browser_pointer_up(vx + 60.0, end_y);
    let order: Vec<&str> = state
        .browser()
        .tabs
        .iter()
        .map(|tab| tab.id.as_str())
        .collect();
    assert_eq!(order, ["T1", "T0", "T2"]);
    assert!(state.browser().tab_drag.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn toolbar_menu_and_zoom_controls_update_ui_state() {
    let dir = temp_dir("menu");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = dir.clone();
    assert!(!state.browser().menu_open);
    assert_eq!(state.browser().zoom, 100);
    state.browser_toggle_menu();
    assert!(state.browser().menu_open);
    state.browser_zoom_step(-10);
    assert_eq!(state.browser().zoom, 90);
    assert!(state.browser().menu_open, "zoom keeps the menu open");
    state.browser_zoom_step(10);
    assert_eq!(state.browser().zoom, 100);
    state.browser_zoom_step(0);
    assert_eq!(state.browser().zoom, 100);
    state.browser_close_menu();
    assert!(!state.browser().menu_open);
    // The zoom clamps at both ends.
    for _ in 0..40 {
        state.browser_zoom_step(-10);
    }
    assert_eq!(state.browser().zoom, 50);
    for _ in 0..40 {
        state.browser_zoom_step(10);
    }
    assert_eq!(state.browser().zoom, 300);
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
