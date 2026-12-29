//! Addresses, history, reload and find in page.

use super::*;

/// `url` with a bare `localhost` host replaced by `<worktree>.localhost`, so parallel dev servers
/// of different worktrees get their own origin (and cookies). Other hosts stay as they are.
pub(super) fn label_localhost(url: &str, worktree: &std::path::Path) -> String {
    let label: String = worktree
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let label = label.trim_matches('-');
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let (host_port, tail) = rest
        .find(['/', '?', '#'])
        .map_or((rest, ""), |at| rest.split_at(at));
    let (host, port) = host_port
        .split_once(':')
        .map_or((host_port, ""), |(host, port)| (host, port));
    if label.is_empty() || !host.eq_ignore_ascii_case("localhost") {
        return url.to_owned();
    }
    let port = if port.is_empty() {
        String::new()
    } else {
        format!(":{port}")
    };
    format!("{scheme}://{label}.localhost{port}{tail}")
}

impl State {
    /// Address bar input changed.
    pub fn browser_set_address(&mut self, text: &str) {
        self.preview.browser_ui.address = text.to_owned();
    }

    /// Address bar submitted.
    pub fn browser_submit_address(&mut self, text: &str) {
        match normalize_address(text) {
            Ok(url) => {
                self.preview.browser_ui.address = url.clone();
                self.browser_navigate_to(&url);
            }
            Err(_) if self.browser_search_url(text).is_some() => {
                if let Some(url) = self.browser_search_url(text) {
                    self.browser_navigate_to(&url);
                }
            }
            Err(err) => {
                self.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.browser_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
    }

    pub(crate) fn browser_run(
        &mut self,
        op: BrowserOp,
        announce: bool,
        fallback_url: Option<String>,
    ) {
        // Unit tests that only exercise UI state must not start a real browser.
        #[cfg(test)]
        if SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let previous_port = self
            .preview
            .browser_profile
            .as_ref()
            .map(|profile| profile.port);
        let target_id = self.preview.browser_ui.active_tab.clone();
        let cwd = self.ws.cwd.clone();
        let data_dir = self.host.data_dir.clone();
        let label = op.label();
        self.spawn_task(
            label,
            move || run_browser_op(&cwd, &data_dir, previous_port, target_id.as_deref(), &op),
            move |state, result| {
                apply_browser_result(state, result, announce, fallback_url);
            },
        );
    }

    pub fn browser_refresh(&mut self) {
        if self.preview.browser_ui.open {
            self.browser_ensure_live();
        }
        if self.preview.browser_ui.live.is_some() {
            let sent = self.browser_send(LiveCommand::RefreshTabs);
            if sent {
                self.preview.browser_ui.notice =
                    Some(lumen_i18n::tr("state.msg.refreshing_live_page"));
            }
            return;
        }
        self.browser_run(BrowserOp::Refresh, false, None);
    }

    pub fn browser_refresh_announced(&mut self) {
        if self.preview.browser_ui.open {
            self.browser_ensure_live();
        }
        if self.preview.browser_ui.live.is_some() {
            self.browser_refresh();
            let ui = &self.preview.browser_ui;
            let mut lines = vec![crate::browser::status_text(&ui.status)];
            let page = &ui.page;
            if !page.url.is_empty() || !page.title.is_empty() {
                lines.push(lumen_i18n::tr_with(
                    "korean.msg.page_tab_s_back_forward",
                    &[
                        (
                            "a1",
                            &(if page.title.is_empty() {
                                "(untitled)"
                            } else {
                                &page.title
                            }),
                        ),
                        (
                            "a2",
                            &(if page.url.is_empty() {
                                String::new()
                            } else {
                                format!(" · {}", page.url)
                            }),
                        ),
                        ("a3", &ui.tabs.len()),
                        ("a4", &page.can_back),
                        ("a5", &page.can_forward),
                        ("a6", &(if page.loading { "loading" } else { "idle" })),
                    ],
                ));
            }
            if let Some(notice) = &ui.notice {
                lines.push(notice.clone());
            }
            self.push_system(lines.join("\n"));
            return;
        }
        self.browser_run(BrowserOp::Refresh, true, None);
    }

    /// Open a web link clicked in a terminal or chat as the Browser setting "link routing"
    /// says: `0` loads it in the Lumen browser, anything else goes through `system_opener`.
    pub(crate) fn open_web_link(
        &mut self,
        url: &str,
        system_opener: fn(&str) -> bool,
        shift_held: bool,
    ) -> bool {
        let prefs = self.pane_prefs();
        // With "Hold Shift to open in the other browser" on, Cmd+Shift+click flips the routing.
        let flip = shift_held && prefs.browser_modifier_shift;
        match (prefs.browser_link_routing, flip) {
            // "Ask each time": the dialog answers, then `browser_link_ask_choose` opens it.
            (2, false) => {
                self.browser_ask_link(url, system_opener);
                true
            }
            (0, false) | (1, true) | (2, true) => self.open_web_link_as(url, system_opener, true),
            _ => self.open_web_link_as(url, system_opener, false),
        }
    }

    /// Open `url` in Lumen (placed as the link settings say) or with `system_opener`, after the
    /// localhost label and remote-host routing settings.
    pub(crate) fn open_web_link_as(
        &mut self,
        url: &str,
        system_opener: fn(&str) -> bool,
        in_lumen: bool,
    ) -> bool {
        let url = if self.pane_prefs().browser_localhost_labels {
            label_localhost(url, &self.ws.cwd)
        } else {
            url.to_owned()
        };
        let url = self.remote_link_url(&url);
        if in_lumen {
            self.browser_open_link(&url);
            return true;
        }
        system_opener(&url)
    }

    pub fn browser_navigate_to(&mut self, url: &str) {
        match normalize_address(url) {
            Ok(url) => {
                self.note_feature("browser");
                self.preview.browser_ui.address = url.clone();
                self.browser_reveal_tab();
                self.preview.browser_ui.new_tab = false;
                self.preview.browser_ui.overlay = crate::browser::model::BrowserOverlay::None;
                self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                    "state.msg.loading_url",
                    &[("url", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&url)))],
                ));
                self.preview.browser_ui.page.loading = true;
                self.preview.browser_ui.load_progress = 0.05;
                self.browser_ensure_live();
                if self.browser_send(LiveCommand::Navigate(url.clone())) {
                    return;
                }
                self.browser_run(BrowserOp::Navigate(url.clone()), false, Some(url));
            }
            Err(err) => {
                self.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.usage_browser_open_http_s_url_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
    }

    pub fn browser_back(&mut self) {
        if self.preview.browser_ui.page.can_back {
            self.preview.browser_ui.page.loading = true;
            self.preview.browser_ui.load_progress = 0.05;
        }
        if self.browser_send(LiveCommand::Back) {
            return;
        }
        self.browser_run(BrowserOp::Back, false, None);
    }

    pub fn browser_forward(&mut self) {
        if self.preview.browser_ui.page.can_forward {
            self.preview.browser_ui.page.loading = true;
            self.preview.browser_ui.load_progress = 0.05;
        }
        if self.browser_send(LiveCommand::Forward) {
            return;
        }
        self.browser_run(BrowserOp::Forward, false, None);
    }

    pub fn browser_reload(&mut self) {
        self.preview.browser_ui.page.loading = true;
        self.preview.browser_ui.load_progress = 0.05;
        if self.browser_send(LiveCommand::Reload { ignore_cache: true }) {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr("state.msg.reloading"));
            return;
        }
        self.browser_run(BrowserOp::Reload(true), false, None);
    }

    pub fn browser_stop(&mut self) {
        if self.browser_send(LiveCommand::Stop) {
            self.preview.browser_ui.page.loading = false;
            self.preview.browser_ui.notice = Some(lumen_i18n::tr("state.msg.stopped_loading"));
            return;
        }
        self.browser_run(BrowserOp::Stop, false, None);
    }

    /// The address-bar reload/stop button.
    pub fn browser_toggle_load(&mut self) {
        if self.preview.browser_ui.page.loading {
            self.browser_stop();
        } else {
            self.browser_reload_soft();
        }
    }

    /// Find bar typing.
    pub fn browser_find_input(&mut self, text: &str) {
        self.preview.browser_ui.find_query = text.to_owned();
    }

    /// Find bar submitted or the Find button pressed.
    pub fn browser_find_submit(&mut self, text: &str) {
        self.preview.browser_ui.find_query = text.to_owned();
        self.browser_find_open();
        self.browser_find_search(FindDirection::Initial);
    }

    pub fn browser_find_open(&mut self) {
        self.preview.browser_ui.find_open = true;
    }

    pub(crate) fn browser_find_search(&mut self, direction: FindDirection) {
        let query = self.preview.browser_ui.find_query.clone();
        if query.is_empty() {
            self.preview.browser_ui.notice =
                Some(lumen_i18n::tr("state.msg.type_something_to_find"));
            return;
        }
        let case_sensitive = self.preview.browser_ui.find_case_sensitive;
        if self.browser_send(LiveCommand::Find {
            query: query.clone(),
            direction,
            case_sensitive,
        }) {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                "state.msg.find_query",
                &[(
                    "query",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&query)),
                )],
            ));
            return;
        }
        self.browser_run(
            BrowserOp::Find {
                query,
                direction,
                case_sensitive,
            },
            false,
            None,
        );
    }

    pub fn browser_find_next(&mut self) {
        self.browser_find_search(FindDirection::Next);
    }

    pub fn browser_find_prev(&mut self) {
        self.browser_find_search(FindDirection::Prev);
    }

    pub fn browser_find_close(&mut self) {
        self.preview.browser_ui.find_open = false;
        self.preview.browser_ui.find_result = FindResult {
            matches: 0,
            index: None,
        };
        if self.preview.browser_ui.live.is_some() {
            self.browser_send(LiveCommand::ClearFind);
        } else if self.preview.browser_profile.is_some() {
            self.browser_run(BrowserOp::ClearFind, false, None);
        }
    }
}
