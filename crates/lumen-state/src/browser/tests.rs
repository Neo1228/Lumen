use lumen_integrations::browser::{BrowserStatus, ConsoleEntry, FindResult, PageState, PageTarget};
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
