//! Where links open, browser profiles and browsing data.

use super::*;

/// Where links open and what each click does.
pub(super) fn link_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.pane_prefs();
    let route_owned = indexed(&ROUTING, "browser.routing.opt", prefs.browser_link_routing);
    let route_opts = as_refs(&route_owned);
    let place_owned = indexed(
        &PLACEMENT,
        "browser.placement.opt",
        prefs.browser_open_placement,
    );
    let place_opts = as_refs(&place_owned);
    let plain_owned = indexed(&LINK_CLICK, "browser.plain.opt", prefs.browser_plain_click);
    let plain_opts = as_refs(&plain_owned);
    let middle_owned = indexed(
        &LINK_CLICK,
        "browser.middle.opt",
        prefs.browser_middle_click,
    );
    let middle_opts = as_refs(&middle_owned);
    let mut rows: Vec<El> = Vec::new();
    rows.extend([
        settings_select_row(
            state,
            small,
            "Link routing",
            "Links to web pages stay inside Lumen. Pages for signing in go to your system browser.",
            &route_opts,
            "browser_link_routing",
            kp,
            State::set_browser_link_routing,
        ),
        settings_switch_row(
            state,
            cols,
            if prefs.browser_link_routing == 0 {
                "With Shift held down, the link goes to your web browser"
            } else {
                "Hold Shift to open in Lumen"
            },
            if prefs.browser_link_routing == 0 {
                "Use ⌘⇧-click to open a link in your web browser."
            } else {
                "⌘⇧-click keeps the link in Lumen; the system browser is not used."
            },
            prefs.browser_modifier_shift,
            &format!("{kp}settings.browser.modifier_shift"),
            State::set_browser_modifier_shift,
        ),
        settings_switch_row(
            state,
            cols,
            "Open links in the background",
            "A link opens in the background; you stay where you are.",
            prefs.browser_open_background,
            &format!("{kp}settings.browser.open_background"),
            State::set_browser_open_background,
        ),
        settings_select_row(
            state,
            small,
            "Open links as",
            "Split opens beside the current tab; a tab opens in the same browser pane.",
            &place_opts,
            "browser_open_placement",
            kp,
            State::set_browser_open_placement,
        ),
        settings_group_marker_desc(
            "File and URL link clicks",
            "Where a link or a file path in a terminal or chat takes you.",
        ),
        settings_select_row(
            state,
            small,
            "Plain click",
            "What a plain click does. With Cmd/Ctrl held, the link always opens at once.",
            &plain_opts,
            "browser_plain_click",
            kp,
            State::set_browser_plain_click,
        ),
        settings_select_row(
            state,
            small,
            "Middle click",
            "What pressing the wheel does on a URL in a terminal.",
            &middle_opts,
            "browser_middle_click",
            kp,
            State::set_browser_middle_click,
        ),
        settings_group_marker(""),
        settings_switch_row(
            state,
            cols,
            "Localhost worktree labels",
            "Give each worktree its own localhost label so parallel dev servers are easy to tell apart.",
            prefs.browser_localhost_labels,
            &format!("{kp}settings.browser.localhost_labels"),
            State::set_browser_localhost_labels,
        ),
    ]);
    rows
}

/// Profiles, remote rendering, cookies and clearing data.
pub(super) fn profile_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.pane_prefs();
    let profile_owned = indexed(
        &PROFILE_NEW,
        "browser.profile.opt",
        prefs.browser_profile_new_tabs,
    );
    let profile_opts = as_refs(&profile_owned);
    let remote_owned = indexed(
        &REMOTE,
        "browser.remote.opt",
        prefs.browser_remote_workspaces,
    );
    let remote_opts = as_refs(&remote_owned);
    let ssh_owned = indexed(&REMOTE, "browser.ssh.opt", prefs.browser_ssh_workspaces);
    let ssh_opts = as_refs(&ssh_owned);
    let mut rows = vec![
        settings_select_row(
            state,
            small,
            "Profile for new tabs",
            "Share the Default profile or keep each worktree's cookies and logins separate.",
            &profile_opts,
            "browser_profile_new_tabs",
            kp,
            State::set_browser_profile_new_tabs,
        ),
        settings_group_marker_desc(
            "Remote browsing",
            "Choose where remote workspace pages render.",
        ),
        settings_select_row(
            state,
            small,
            "Remote server workspaces",
            "Applies to new pages. Traffic from remote workspaces can stay on this computer.",
            &remote_opts,
            "browser_remote_workspaces",
            kp,
            State::set_browser_remote_workspaces,
        ),
        settings_select_row(
            state,
            small,
            "SSH workspaces",
            "Where browser traffic leaves for workspaces opened over SSH.",
            &ssh_opts,
            "browser_ssh_workspaces",
            kp,
            State::set_browser_ssh_workspaces,
        ),
        settings_group_marker_desc(
            "Session & cookies",
            "Take over cookies from Chrome, Edge, Comet and others.",
        ),
        anchored(
            state,
            kp,
            "browser-session-cookies",
            import_cookies_row(state, cols, kp),
        ),
    ];
    rows.push(anchored(
        state,
        kp,
        "browser-clear",
        settings_action_row(
            cols,
            "Clear browsing data",
            "Removes cookies, cache or site storage from the browser Lumen drives.",
            vec![
                clear_button(
                    state,
                    kp,
                    "browser.clear.cookies",
                    "Cookies",
                    BrowserClearKind::Cookies,
                ),
                action_button(state, kp, "browser.clear.cache", "Cache", |s| {
                    s.browser_clear_data(BrowserClearKind::Cache);
                }),
                clear_button(
                    state,
                    kp,
                    "browser.clear.all",
                    "Everything",
                    BrowserClearKind::All,
                ),
            ],
        ),
    ));
    rows.push(muted_line(
        tr("Cookies live in this computer's browser profiles and stay local."),
        cols.content_w - 8.0,
    ));
    rows
}
