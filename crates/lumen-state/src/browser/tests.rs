use lumen_integrations::browser::{
    BrowserStatus, ConsoleEntry, DownloadNotice, DownloadState, FindResult, LiveSnapshot,
    NetworkEntry, PageCursor,
};
use std::fs;

use super::apply::*;
use super::model::*;
use crate::State;
use lumen_integrations::browser::ops::screenshot_stamp;

#[test]
fn addresses_are_normalised_safely() {
    assert_eq!(
        normalize_address("https://app.invalid/a").as_deref(),
        Ok("https://app.invalid/a")
    );
    assert_eq!(
        normalize_address("app.invalid").as_deref(),
        Ok("https://app.invalid")
    );
    assert_eq!(
        normalize_address("localhost:3000/x").as_deref(),
        Ok("http://localhost:3000/x")
    );
    assert_eq!(
        normalize_address("127.0.0.1:8080").as_deref(),
        Ok("http://127.0.0.1:8080")
    );
    assert_eq!(
        normalize_address("about:blank").as_deref(),
        Ok("about:blank")
    );
    assert!(normalize_address("").is_err());
    assert!(normalize_address("javascript:alert(1)").is_err());
    assert!(normalize_address("ftp://app.invalid").is_err());
    assert!(normalize_address("http://").is_err());
    assert!(normalize_address("http://a b").is_err());
    assert!(normalize_address("hello").is_err());
}

#[test]
fn design_arguments_allow_selectors_with_spaces() {
    assert_eq!(
        parse_design_args("main > .hero -- make it taller"),
        ("main > .hero".to_owned(), "make it taller".to_owned())
    );
    assert_eq!(
        parse_design_args("\"div button.primary\" align left"),
        ("div button.primary".to_owned(), "align left".to_owned())
    );
    assert_eq!(
        parse_design_args("#hero"),
        ("#hero".to_owned(), String::new())
    );
    assert_eq!(
        parse_design_args("#hero tighter spacing"),
        ("#hero".to_owned(), "tighter spacing".to_owned())
    );
    assert_eq!(parse_design_args("   "), (String::new(), String::new()));
}

#[test]
fn invalid_shot_options_are_rejected_without_launching() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-shot-parse-{}-{}",
        std::process::id(),
        screenshot_stamp()
    ));
    let _ = fs::create_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.handle_browser_command("shot out.png extra");
    assert!(
        state.status.contains("Unknown shot option"),
        "{}",
        state.status
    );
    assert!(state.browser().screenshot_path.is_none());
    state.handle_browser_command("close");
    assert!(!state.browser().open);
    assert!(state.preview.browser_profile.is_none());
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn live_snapshot_updates_page_logs_downloads_and_notice_once() {
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-live-apply-{}-{}",
        std::process::id(),
        screenshot_stamp()
    ));
    let _ = fs::create_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.preview.browser_ui.open = true;
    let mut snapshot = LiveSnapshot {
        revision: 4,
        status: BrowserStatus::Connected { port: 9222 },
        url: "https://app.test/live".into(),
        title: "Live Page".into(),
        loading: true,
        progress: 0.7,
        can_back: true,
        can_forward: false,
        console: vec![ConsoleEntry {
            kind: "console".into(),
            level: "error".into(),
            text: "boom".into(),
            url: String::new(),
            line: None,
        }],
        network: vec![NetworkEntry {
            request_id: "r1".into(),
            method: "GET".into(),
            url: "https://app.test/live".into(),
            status: Some(500),
            mime: "text/html".into(),
            resource_type: "Document".into(),
            failed: None,
        }],
        downloads: vec![DownloadNotice {
            guid: "d1".into(),
            filename: "report.pdf".into(),
            state: DownloadState::Completed,
            received_bytes: 10,
            total_bytes: Some(10),
            path: None,
        }],
        cursor: PageCursor::Text,
        find: Some(FindResult {
            matches: 3,
            index: Some(1),
        }),
        notice: Some("Downloaded report.pdf".into()),
        device: Some("iphone-15".into()),
        dropped_frames: 2,
        preedit: "ㅎ".into(),
        ..LiveSnapshot::default()
    };
    assert!(apply_live_snapshot(&mut state, snapshot.clone()));
    assert_eq!(state.preview.browser_ui.page.url, "https://app.test/live");
    assert_eq!(state.preview.browser_ui.address, "https://app.test/live");
    assert_eq!(state.preview.browser_ui.page.title, "Live Page");
    assert!(state.preview.browser_ui.page.loading);
    assert_eq!(state.preview.browser_ui.load_progress, 0.7);
    assert_eq!(state.preview.browser_ui.console.len(), 1);
    assert_eq!(state.preview.browser_ui.network.len(), 1);
    assert_eq!(state.preview.browser_ui.cursor, PageCursor::Text);
    assert_eq!(state.preview.browser_ui.device, Some("iphone-15"));
    assert_eq!(state.preview.browser_ui.dropped_frames, 2);
    assert_eq!(state.preview.browser_ui.preedit, "ㅎ");
    assert_eq!(state.preview.browser_ui.find_result.matches, 3);
    assert_eq!(
        state
            .preview
            .browser_ui
            .download_notice()
            .map(|d| d.filename.as_str()),
        Some("report.pdf")
    );
    assert_eq!(
        state.preview.browser_ui.notice.as_deref(),
        Some("Downloaded report.pdf")
    );
    assert_eq!(
        state.preview.browser_profile.as_ref().map(|p| p.port),
        Some(9222)
    );
    assert!(!apply_live_snapshot(&mut state, snapshot.clone()));

    // A local notice survives later revisions that carry the same snapshot notice.
    state.preview.browser_ui.notice = Some("Screenshot saved".into());
    snapshot.revision = 5;
    snapshot.console.clear();
    assert!(apply_live_snapshot(&mut state, snapshot.clone()));
    assert_eq!(
        state.preview.browser_ui.notice.as_deref(),
        Some("Screenshot saved")
    );

    // A new snapshot notice replaces it.
    snapshot.revision = 6;
    snapshot.notice = Some("Find: 2 match(es)".into());
    assert!(apply_live_snapshot(&mut state, snapshot.clone()));
    assert_eq!(
        state.preview.browser_ui.notice.as_deref(),
        Some("Find: 2 match(es)")
    );

    // Typing in the address bar is not clobbered by a URL update.
    state.on_focus_key(Some("browser.address"));
    state.preview.browser_ui.address = "ht".into();
    snapshot.revision = 7;
    snapshot.url = "https://next.test/".into();
    assert!(apply_live_snapshot(&mut state, snapshot));
    assert_eq!(state.preview.browser_ui.address, "ht");
    assert_eq!(state.preview.browser_ui.page.url, "https://next.test/");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn page_input_routing_maps_pointer_keys_and_focus() {
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-input-route-{}-{}",
        std::process::id(),
        screenshot_stamp()
    ));
    let _ = fs::create_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.handle_resize(1440.0, 900.0);
    state.browser_show_panel();
    let (vx, vy, vw, vh) = state.browser_viewport_rect(1440.0, 900.0);
    assert!(vw > 0.0 && vh > 0.0);
    let inside_x = vx + 20.0;
    let inside_y = vy + 30.0;

    // Pointer move outside the page is ignored; inside it is consumed.
    assert_eq!(state.browser_pointer_move(vx - 5.0, vy), None);
    assert_eq!(state.browser_pointer_move(inside_x, inside_y), Some(false));
    assert_eq!(state.frame.pointer, (inside_x, inside_y));

    // Press inside the viewport consumes the click and focuses the page.
    assert!(state.browser_pointer_down(&lumen_input::PointerDown {
        x: inside_x,
        y: inside_y,
        key: Some("browser.viewport".into()),
        mods: lumen_input::ChordMods {
            shift: true,
            alt: false,
            cmd: false,
        },
        clicks: 2,
    }));
    assert!(state.preview.browser_ui.mouse_down);
    assert!(state.browser_page_focused());
    assert!(state.wants_text_input());
    // Release outside the page still goes to the page (clamped).
    assert!(state.browser_pointer_up(vx - 40.0, vy - 40.0));
    assert!(!state.preview.browser_ui.mouse_down);
    // A press outside the viewport is not consumed.
    assert!(!state.browser_pointer_down(&lumen_input::PointerDown {
        x: vx - 10.0,
        y: inside_y,
        key: None,
        mods: lumen_input::ChordMods::default(),
        clicks: 1,
    }));
    assert!(!state.browser_wheel(vx - 1.0, inside_y, 30.0));
    assert!(state.browser_wheel(inside_x, inside_y, 30.0));
    assert!(state.browser_context(inside_x, inside_y));

    // Keys and chords are consumed by the focused page; app shortcuts pass.
    assert!(state.browser_key(&lumen_input::KeyInput::Text("a".into())));
    assert!(state.browser_key(&lumen_input::KeyInput::Preedit("ㅎ".into())));
    assert_eq!(state.preview.browser_ui.preedit, "ㅎ");
    assert!(state.browser_key(&lumen_input::KeyInput::Text("한".into())));
    assert!(state.preview.browser_ui.preedit.is_empty());
    assert!(!state.browser_key(&lumen_input::KeyInput::CommandPalette));
    assert!(state.browser_chord(lumen_input::Chord {
        key: lumen_input::ChordKey::Char('a'),
        mods: lumen_input::ChordMods {
            shift: false,
            alt: false,
            cmd: true,
        },
    }));

    // Focus on an address field leaves keys to the app, then returns to the page.
    state.on_focus_key(Some("browser.address"));
    assert!(!state.browser_page_focused());
    assert!(!state.browser_key(&lumen_input::KeyInput::Text("x".into())));
    state.on_focus_key(Some("browser.viewport"));
    assert!(state.browser_page_focused());
    // Closing the panel drops focus and mouse state.
    state.browser_close_panel();
    assert!(!state.browser_page_focused());
    assert!(!state.preview.browser_ui.mouse_down);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn page_menu_rows_follow_what_the_probe_found() {
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-page-menu-{}-{}",
        std::process::id(),
        screenshot_stamp()
    ));
    let mut state = State::new_with_data_dir(dir.join("data"));
    let labels = |state: &State| -> Vec<String> {
        state
            .context_menu_entries(crate::browser::PAGE_MENU_KEY)
            .into_iter()
            .map(|row| row.label)
            .collect()
    };
    state.browser_open_page_menu(
        10.0,
        10.0,
        lumen_integrations::browser::PageProbe {
            seq: 1,
            link: Some("https://docs.invalid/a".into()),
            selection: "word".into(),
            ..Default::default()
        },
    );
    let rows = labels(&state);
    assert_eq!(rows[0], "Open Link in Lumen");
    assert!(rows.contains(&"Copy".to_owned()) && !rows.contains(&"Paste".to_owned()));
    state.browser_open_page_menu(
        10.0,
        10.0,
        lumen_integrations::browser::PageProbe {
            seq: 2,
            editable: true,
            ..Default::default()
        },
    );
    let rows = labels(&state);
    assert_eq!(&rows[..4], ["Cut", "Copy", "Paste", "Select All"]);
    let copy = state
        .context_menu_entries(crate::browser::PAGE_MENU_KEY)
        .into_iter()
        .find(|row| row.label == "Copy")
        .expect("copy row");
    assert!(!copy.enabled, "nothing is selected");
    let _ = fs::remove_dir_all(&dir);
}
