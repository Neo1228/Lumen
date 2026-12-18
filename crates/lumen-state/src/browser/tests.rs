use lumen_integrations::browser::{
    BrowserStatus, ConsoleEntry, DownloadNotice, DownloadState, FindResult, LiveSnapshot,
    NetworkEntry, PageCursor, PageState, PageTarget,
};
use std::fs;

use super::apply::*;
use super::model::*;
use super::ops::screenshot_stamp;
use crate::State;

#[test]
fn addresses_are_normalised_safely() {
    assert_eq!(
        normalize_address("https://example.com/a").as_deref(),
        Ok("https://example.com/a")
    );
    assert_eq!(
        normalize_address("example.com").as_deref(),
        Ok("https://example.com")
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
    assert!(normalize_address("ftp://example.com").is_err());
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
fn ui_labels_summarise_page_find_and_load_state() {
    let mut ui = BrowserUi::default();
    assert_eq!(ui.find_summary(), "");
    ui.find_open = true;
    ui.find_query = "needle".into();
    assert_eq!(ui.find_summary(), "No matches");
    ui.find_result = FindResult {
        matches: 5,
        index: Some(2),
    };
    assert_eq!(ui.find_summary(), "3/5");
    assert_eq!(ui.page_label(), "Browser");
    ui.page.url = "https://app.test/".into();
    ui.page.title = "App".into();
    assert_eq!(ui.page_label(), "App");
    ui.page.loading = false;
    assert_eq!(ui.primary_load_label(), "Reload");
    ui.page.loading = true;
    assert_eq!(ui.primary_load_label(), "Stop");
    ui.tabs.push(PageTarget {
        id: "T1".into(),
        url: "https://app.test/".into(),
        title: "App tab".into(),
        ws_url: "ws://127.0.0.1:1/devtools/page/T1".into(),
    });
    ui.active_tab = Some("T1".into());
    assert_eq!(ui.page_label(), "App tab");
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
    assert!(state.browser_profile.is_none());
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one scripted status walk reads best as a single test"
)]
fn result_and_failure_updates_keep_honest_status() -> Result<(), String> {
    let mut state = State::new_with_data_dir(
        std::env::temp_dir().join(format!("lumen-browser-state-test-{}", std::process::id())),
    );
    let page = PageState {
        url: "https://app.test/".into(),
        title: "App".into(),
        can_back: true,
        can_forward: false,
        loading: false,
    };
    let tabs = vec![PageTarget {
        id: "T1".into(),
        url: page.url.clone(),
        title: page.title.clone(),
        ws_url: "ws://127.0.0.1:9222/devtools/page/T1".into(),
    }];
    apply_success(
        &mut state,
        BrowserResult {
            port: 9222,
            status: BrowserStatus::Connected { port: 9222 },
            fell_back: false,
            page: Some(page.clone()),
            tabs: tabs.clone(),
            logs: Some((
                vec![ConsoleEntry {
                    kind: "console".into(),
                    level: "error".into(),
                    text: "boom".into(),
                    url: "https://app.test/a.js".into(),
                    line: Some(1),
                }],
                Vec::new(),
            )),
            find: Some(FindResult {
                matches: 2,
                index: Some(0),
            }),
            device: Some(DeviceChange::Preset("iphone-15")),
            screenshot: None,
            message: Some("Navigated".into()),
        },
        true,
    );
    assert_eq!(state.browser_ui.active_tab.as_deref(), Some("T1"));
    assert_eq!(state.browser_ui.address, "https://app.test/");
    assert_eq!(state.browser_ui.console.len(), 1);
    assert_eq!(state.browser_ui.device, Some("iphone-15"));
    assert!(state.browser_ui.status.is_connected());
    assert!(
        state
            .browser_ui
            .notice
            .as_deref()
            .unwrap_or_default()
            .contains("Navigated")
    );

    // A connection failure after having been connected is reported as
    // disconnected, not as an empty success.
    apply_failure(
        &mut state,
        BrowserFailure::Connect {
            reason: "connection refused".into(),
        },
        false,
        None,
    );
    assert_eq!(
        state.browser_ui.status,
        BrowserStatus::Disconnected {
            port: Some(9222),
            reason: "connection refused".into()
        }
    );
    assert_eq!(state.browser_profile.as_ref().map(|p| p.port), Some(9222));

    // Next successful attach on a different port reports recovery.
    apply_success(
        &mut state,
        BrowserResult {
            port: 9333,
            status: BrowserStatus::Recovered {
                port: 9333,
                reason: "port 9222 stopped answering".into(),
            },
            fell_back: false,
            page: Some(page),
            tabs: Vec::new(),
            logs: None,
            find: None,
            device: None,
            screenshot: None,
            message: None,
        },
        false,
    );
    assert!(state.browser_ui.status.is_connected());
    assert!(
        state
            .browser_ui
            .status
            .describe()
            .contains("Reconnected to a restarted browser")
    );
    assert!(state.browser_ui.active_tab.is_none());
    assert!(state.browser_ui.console.is_empty() || state.browser_ui.console.len() == 1);

    // An operation error on a live browser does not claim disconnection.
    apply_failure(
        &mut state,
        BrowserFailure::Operation {
            port: 9333,
            status: BrowserStatus::Recovered {
                port: 9333,
                reason: "port 9222 stopped answering".into(),
            },
            fell_back: false,
            tabs,
            reason: "no element matches selector: #gone".into(),
        },
        false,
        None,
    );
    assert!(state.browser_ui.status.is_connected());
    assert_eq!(state.browser_ui.active_tab.as_deref(), Some("T1"));
    let _ = fs::remove_dir_all(&state.data_dir);
    Ok(())
}

#[test]
fn favicon_letters_and_progress_summaries_follow_page_state() {
    let mut ui = BrowserUi::default();
    assert_eq!(ui.favicon_letter(), "W");
    ui.page.url = "https://www.docs.test/guide".into();
    assert_eq!(ui.favicon_letter(), "D");
    ui.page.title = "  hello world".into();
    assert_eq!(ui.favicon_letter(), "H");
    ui.page.title.clear();
    ui.tabs.push(PageTarget {
        id: "T1".into(),
        url: "https://app.test/".into(),
        title: "App".into(),
        ws_url: "ws://127.0.0.1:1/devtools/page/T1".into(),
    });
    ui.active_tab = Some("T1".into());
    assert_eq!(ui.favicon_letter(), "A");
    assert_eq!(ui.favicon_letter_for("", "http://127.0.0.1:8080/x"), "1");
    ui.load_progress = 0.426;
    assert_eq!(ui.load_percent(), 43);
    ui.load_progress = 2.0;
    assert_eq!(ui.load_percent(), 100);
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
    state.browser_ui.open = true;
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
    assert_eq!(state.browser_ui.page.url, "https://app.test/live");
    assert_eq!(state.browser_ui.address, "https://app.test/live");
    assert_eq!(state.browser_ui.page.title, "Live Page");
    assert!(state.browser_ui.page.loading);
    assert_eq!(state.browser_ui.load_progress, 0.7);
    assert_eq!(state.browser_ui.console.len(), 1);
    assert_eq!(state.browser_ui.network.len(), 1);
    assert_eq!(state.browser_ui.cursor, PageCursor::Text);
    assert_eq!(state.browser_ui.device, Some("iphone-15"));
    assert_eq!(state.browser_ui.dropped_frames, 2);
    assert_eq!(state.browser_ui.preedit, "ㅎ");
    assert_eq!(state.browser_ui.find_result.matches, 3);
    assert_eq!(
        state
            .browser_ui
            .download_notice()
            .map(|d| d.filename.as_str()),
        Some("report.pdf")
    );
    assert_eq!(
        state.browser_ui.notice.as_deref(),
        Some("Downloaded report.pdf")
    );
    assert_eq!(state.browser_profile.as_ref().map(|p| p.port), Some(9222));
    assert!(!apply_live_snapshot(&mut state, snapshot.clone()));

    // A local notice survives later revisions that carry the same snapshot notice.
    state.browser_ui.notice = Some("Screenshot saved".into());
    snapshot.revision = 5;
    snapshot.console.clear();
    assert!(apply_live_snapshot(&mut state, snapshot.clone()));
    assert_eq!(state.browser_ui.notice.as_deref(), Some("Screenshot saved"));

    // A new snapshot notice replaces it.
    snapshot.revision = 6;
    snapshot.notice = Some("Find: 2 match(es)".into());
    assert!(apply_live_snapshot(&mut state, snapshot.clone()));
    assert_eq!(
        state.browser_ui.notice.as_deref(),
        Some("Find: 2 match(es)")
    );

    // Typing in the address bar is not clobbered by a URL update.
    state.on_focus_key(Some("browser.address"));
    state.browser_ui.address = "ht".into();
    snapshot.revision = 7;
    snapshot.url = "https://next.test/".into();
    assert!(apply_live_snapshot(&mut state, snapshot));
    assert_eq!(state.browser_ui.address, "ht");
    assert_eq!(state.browser_ui.page.url, "https://next.test/");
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
    assert_eq!(state.pointer, (inside_x, inside_y));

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
    assert!(state.browser_ui.mouse_down);
    assert!(state.browser_page_focused());
    assert!(state.wants_text_input());
    // Release outside the page still goes to the page (clamped).
    assert!(state.browser_pointer_up(vx - 40.0, vy - 40.0));
    assert!(!state.browser_ui.mouse_down);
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
    assert_eq!(state.browser_ui.preedit, "ㅎ");
    assert!(state.browser_key(&lumen_input::KeyInput::Text("한".into())));
    assert!(state.browser_ui.preedit.is_empty());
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
    assert!(!state.browser_ui.mouse_down);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn browser_live_scene_populates_panel_without_launching() {
    let mut state = State::new_with_data_dir(
        std::env::temp_dir().join(format!("lumen-browser-scene-{}", std::process::id())),
    );
    state.scene_browser_live();
    let ui = state.browser();
    assert!(ui.open);
    assert!(ui.live.is_none(), "scene never launches a browser");
    assert_eq!(ui.page.title, "Browser guide · Lumen Docs");
    assert!(ui.page.loading);
    assert_eq!(ui.load_progress, 0.62);
    assert_eq!(ui.cursor, PageCursor::Text);
    assert_eq!(ui.preedit, "ㅎ");
    assert_eq!(ui.favicon_letter(), "B");
    assert_eq!(ui.downloads.len(), 1);
    assert_eq!(ui.console.len(), 1);
    assert_eq!(ui.network.len(), 1);
    assert_eq!(ui.tabs.len(), 2);
    assert_eq!(ui.active_tab.as_deref(), Some("T1"));
    let _ = fs::remove_dir_all(&state.data_dir);
}
