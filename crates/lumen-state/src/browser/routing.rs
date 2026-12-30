//! Browser settings that act on the live page and on the links that open it: identity (user
//! agent), default and per-site zoom, Memory Saver, link placement (tab, window, background),
//! remote-host routing and the "Ask each time" link answer. Tabs open and close through CDP
//! `Target.createTarget` / `Target.closeTarget` (`lumen_integrations::browser::{create_tab,
//! close_tab}`).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use lumen_integrations::browser::{
    LiveCommand, PageTarget, UserAgentMode, origin_of, validate_custom_user_agent,
};

use super::model::{FrozenTab, LinkAsk, normalize_address};
use crate::SettingsField;
use crate::State;
use crate::status::StatusMessage;
use crate::workspaces::port_forward::ForwardError;

/// Default zoom choices of Settings > Browser, in percent, by `browser_zoom` index.
pub(crate) const ZOOM_PERCENTS: [u16; 7] = [50, 75, 90, 100, 110, 125, 150];
/// "Unviewed for" choices of Memory Saver, in minutes, by `browser_memory_minutes` index.
pub(crate) const MEMORY_MINUTES: [u64; 4] = [15, 30, 60, 240];
/// Pause between two Memory Saver passes.
const MEMORY_CHECK_EVERY: Duration = Duration::from_secs(5);
/// Prefix of the synthetic id a tab Memory Saver unloaded shows in the tab list.
pub(crate) const FROZEN_PREFIX: &str = "frozen:";

/// Default zoom for a `browser_zoom` setting index.
#[must_use]
pub(crate) fn zoom_percent_for(index: u8) -> u16 {
    ZOOM_PERCENTS[usize::from(index).min(ZOOM_PERCENTS.len() - 1)]
}

/// How long a tab may stay out of view before Memory Saver unloads it.
#[must_use]
pub(crate) fn memory_idle(index: u8) -> Duration {
    Duration::from_secs(MEMORY_MINUTES[usize::from(index).min(MEMORY_MINUTES.len() - 1)] * 60)
}

/// Ids of the tabs Memory Saver may unload: not in view, a web page it can reopen from its URL,
/// and unviewed for at least `idle`.
#[must_use]
pub(crate) fn idle_tabs(
    tabs: &[PageTarget],
    active: Option<&str>,
    viewed: &BTreeMap<String, Instant>,
    now: Instant,
    idle: Duration,
) -> Vec<String> {
    tabs.iter()
        .filter(|tab| Some(tab.id.as_str()) != active)
        .filter(|tab| !tab.id.starts_with(FROZEN_PREFIX))
        .filter(|tab| tab.url.starts_with("http://") || tab.url.starts_with("https://"))
        .filter(|tab| {
            viewed
                .get(&tab.id)
                .is_some_and(|at| now.saturating_duration_since(*at) >= idle)
        })
        .map(|tab| tab.id.clone())
        .collect()
}

/// Port of an `http(s)://localhost|127.0.0.1|[::1][:port]/…` URL; `None` for any other host.
#[must_use]
pub(crate) fn loopback_port(url: &str) -> Option<u16> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, tail) = inner.split_once(']')?;
        (host, tail.strip_prefix(':'))
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if !matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    ) {
        return None;
    }
    match port {
        None | Some("") => Some(default),
        Some(port) => port.parse().ok().filter(|port| *port > 0),
    }
}

/// `url` with its loopback host and port replaced by `localhost:<local>`.
#[must_use]
pub(crate) fn with_local_port(url: &str, local: u16) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let tail = rest.find(['/', '?', '#']).map_or("", |at| &rest[at..]);
    format!("{scheme}://localhost:{local}{tail}")
}

/// Why a forward could not start, in words.
pub(crate) fn forward_error_text(error: &ForwardError) -> String {
    use lumen_i18n::{Arg, tr, tr_args};
    match error {
        ForwardError::RemotePortRange => tr("terminal_browser.ports.err_remote"),
        ForwardError::LocalPortRange => tr("terminal_browser.ports.err_local"),
        ForwardError::PortInUse(port) => tr_args(
            "terminal_browser.ports.err_in_use",
            &[("port", Arg::Str(&port.to_string()))],
        ),
        ForwardError::Privileged(port) => tr_args(
            "terminal_browser.ports.err_privileged",
            &[("port", Arg::Str(&port.to_string()))],
        ),
        ForwardError::NoHost => tr("terminal_browser.ports.err_no_host"),
        ForwardError::BadHost => tr("terminal_browser.ports.err_host"),
        ForwardError::Failed(message) => message.clone(),
    }
}

/// Host and port of `url` for a notice; credentials are never shown.
fn shown_authority(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

impl State {
    // ---- identity ---------------------------------------------------------------------------

    /// The identity the Browser identity setting asks for.
    #[must_use]
    pub(crate) fn browser_user_agent_mode(&self) -> UserAgentMode {
        let prefs = self.pane_prefs();
        match prefs.browser_user_agent {
            1 => UserAgentMode::Clean,
            2 => UserAgentMode::Custom(prefs.browser_custom_user_agent.clone()),
            _ => UserAgentMode::Native,
        }
    }

    /// Send the identity to the live page.
    pub(crate) fn browser_apply_identity(&mut self) {
        let mode = self.browser_user_agent_mode();
        self.browser_send(LiveCommand::SetUserAgent(mode));
    }

    /// Save the custom user agent typed in the Browser settings field.
    pub fn settings_save_browser_custom_user_agent(&mut self) {
        let raw = self
            .settings_ui()
            .text(SettingsField::BrowserUserAgent)
            .to_owned();
        if raw.trim().is_empty() {
            self.edit_pane_prefs(|p| p.browser_custom_user_agent.clear());
            self.browser_apply_identity();
            self.status = StatusMessage::info(lumen_i18n::tr("terminal_browser.identity.cleared"));
            return;
        }
        match validate_custom_user_agent(&raw) {
            Ok(text) => {
                self.settings_set_text(SettingsField::BrowserUserAgent, &text);
                self.edit_pane_prefs(|p| p.browser_custom_user_agent = text);
                self.browser_apply_identity();
                self.status =
                    StatusMessage::info(lumen_i18n::tr("terminal_browser.identity.saved"));
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "terminal_browser.identity.invalid",
                    &[("err", lumen_i18n::Arg::Str(&err.to_string()))],
                ));
            }
        }
    }

    // ---- zoom -------------------------------------------------------------------------------

    /// The Default zoom setting, in percent.
    #[must_use]
    pub(crate) fn browser_default_zoom(&self) -> u16 {
        zoom_percent_for(self.pane_prefs().browser_zoom)
    }

    /// Zoom for `origin`: the level the user set on that site, else the default.
    fn browser_zoom_for(&self, origin: &str) -> u16 {
        self.preview
            .browser_ui
            .zoom_sites
            .get(origin)
            .copied()
            .unwrap_or_else(|| self.browser_default_zoom())
    }

    /// Show `percent` and tell the live page. False when nothing changed.
    pub(super) fn browser_set_zoom(&mut self, percent: u16) -> bool {
        if self.preview.browser_ui.zoom == percent {
            return false;
        }
        self.preview.browser_ui.zoom = percent;
        self.browser_send(LiveCommand::SetZoom(percent));
        true
    }

    /// The toolbar zoom buttons: step by `delta` percent, or `0` to reset the site to the
    /// default. Remembers the level for the page's site. Returns the new zoom.
    pub(super) fn browser_zoom_apply_step(&mut self, delta: i32) -> u16 {
        let origin = origin_of(&self.preview.browser_ui.page.url).unwrap_or_default();
        let next = if delta == 0 {
            self.preview.browser_ui.zoom_sites.remove(&origin);
            self.browser_default_zoom()
        } else {
            let base = i32::from(self.preview.browser_ui.zoom);
            let next = (base + delta).clamp(50, 300) as u16;
            if !origin.is_empty() {
                self.preview
                    .browser_ui
                    .zoom_sites
                    .insert(origin.clone(), next);
            }
            next
        };
        self.preview.browser_ui.zoom_origin = origin;
        self.browser_set_zoom(next);
        next
    }

    /// The default zoom changed: sites without their own level follow it.
    pub(crate) fn browser_apply_default_zoom(&mut self) {
        let origin = self.preview.browser_ui.zoom_origin.clone();
        let target = self.browser_zoom_for(&origin);
        self.browser_set_zoom(target);
    }

    /// Resolve the zoom of the page's site once it navigated to another origin. True when the
    /// zoom changed.
    pub(super) fn browser_sync_zoom(&mut self) -> bool {
        let origin = origin_of(&self.preview.browser_ui.page.url).unwrap_or_default();
        if origin.is_empty() || origin == self.preview.browser_ui.zoom_origin {
            return false;
        }
        let target = self.browser_zoom_for(&origin);
        self.preview.browser_ui.zoom_origin = origin;
        self.browser_set_zoom(target)
    }

    /// Send the identity and zoom to a live bridge that just started.
    pub(super) fn browser_push_settings(&mut self) {
        self.browser_apply_identity();
        let origin = origin_of(&self.preview.browser_ui.page.url).unwrap_or_default();
        let target = self.browser_zoom_for(&origin);
        self.preview.browser_ui.zoom_origin = origin;
        self.preview.browser_ui.zoom = target;
        self.browser_send(LiveCommand::SetZoom(target));
    }

    // ---- tabs -------------------------------------------------------------------------------

    /// Open a link as the Browser settings place it: in the current page, or (in the
    /// background, or as a tab or window) through CDP `Target.createTarget`.
    pub(crate) fn browser_open_link(&mut self, url: &str) {
        let prefs = self.pane_prefs();
        let (background, placement) = (prefs.browser_open_background, prefs.browser_open_placement);
        if !background && placement == 0 {
            self.browser_navigate_to(url);
            return;
        }
        self.browser_open_tab(url, background, placement == 2);
    }

    /// Open `url` in a new browser tab (`new_window` for a window). A foreground tab is shown
    /// and selected; a background one leaves the page and focus alone.
    pub fn browser_open_tab(&mut self, url: &str, background: bool, new_window: bool) {
        let url = match normalize_address(url) {
            Ok(url) => url,
            Err(err) => {
                self.preview.browser_ui.notice = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::info(lumen_i18n::error_text::localize(&err));
                return;
            }
        };
        let follow = !background && !new_window;
        if follow {
            self.note_feature("browser");
            self.browser_reveal_tab();
            self.preview.browser_ui.new_tab = false;
            self.preview.browser_ui.overlay = super::model::BrowserOverlay::None;
            self.browser_ensure_live();
        }
        self.preview.browser_ui.tab_open_follow = follow;
        let sent = self.browser_send(LiveCommand::OpenTab {
            url: url.clone(),
            background,
            new_window,
        });
        if !sent {
            self.browser_open_tab_detached(url.clone(), background, new_window);
        }
        if !follow {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                "terminal_browser.tab.opened_background",
                &[("host", lumen_i18n::Arg::Str(shown_authority(&url)))],
            ));
        }
    }

    /// No live bridge: start (or reuse) the browser and create the tab, without showing it.
    fn browser_open_tab_detached(&mut self, url: String, background: bool, new_window: bool) {
        #[cfg(test)]
        if super::actions::SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let (cwd, data_dir) = (self.ws.cwd.clone(), self.host.data_dir.clone());
        self.spawn_task(
            "browser tab",
            move || -> Result<_, String> {
                let profile = lumen_integrations::browser::launch(&cwd, &data_dir, None)
                    .map_err(|err| err.to_string())?;
                lumen_integrations::browser::create_tab(profile.port, &url, background, new_window)
                    .map_err(|err| err.to_string())?;
                Ok(profile)
            },
            |state, result| match result {
                Ok(profile) => {
                    let attached = state.attach_browser_profile(profile);
                    state.note_detached(attached);
                }
                Err(err) => state.status = StatusMessage::error(err),
            },
        );
    }

    /// Close the tab `id`: an unloaded one just disappears; a live one closes in the browser
    /// through CDP `Target.closeTarget`. The last tab stays open.
    pub fn browser_close_tab(&mut self, id: &str) {
        if let Some(at) = self
            .preview
            .browser_ui
            .frozen_tabs
            .iter()
            .position(|tab| tab.id == id)
        {
            self.preview.browser_ui.frozen_tabs.remove(at);
            self.preview.browser_ui.tabs.retain(|tab| tab.id != id);
            return;
        }
        let live_tabs: Vec<&PageTarget> = self
            .preview
            .browser_ui
            .tabs
            .iter()
            .filter(|tab| !tab.id.starts_with(FROZEN_PREFIX))
            .collect();
        let Some(at) = live_tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if live_tabs.len() < 2 {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr("terminal_browser.tab.keep_one"));
            return;
        }
        let was_active = self.preview.browser_ui.active_tab.as_deref() == Some(id);
        let next = live_tabs
            .get(if at + 1 < live_tabs.len() {
                at + 1
            } else {
                at - 1
            })
            .map(|tab| tab.id.clone());
        if !self.browser_send(LiveCommand::CloseTab(id.to_owned())) {
            self.browser_close_tab_detached(id.to_owned());
        }
        self.preview.browser_ui.tabs.retain(|tab| tab.id != id);
        self.preview.browser_ui.tab_viewed.remove(id);
        if was_active && let Some(next) = next {
            self.preview.browser_ui.active_tab = Some(next.clone());
            if self.preview.browser_ui.live.is_some() {
                self.browser_restart_live(next);
            }
        }
    }

    /// No live bridge: close the tab through the known DevTools port.
    fn browser_close_tab_detached(&mut self, id: String) {
        #[cfg(test)]
        if super::actions::SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let Some(port) = self
            .preview
            .browser_profile
            .as_ref()
            .map(|profile| profile.port)
        else {
            return;
        };
        self.spawn_task(
            "browser close tab",
            move || {
                lumen_integrations::browser::close_tab(port, &id).map_err(|err| err.to_string())
            },
            |state, result| {
                if let Err(err) = result {
                    state.status = StatusMessage::error(err);
                }
            },
        );
    }

    /// A tab the user asked for exists now: select it once the tab list shows it.
    pub(super) fn browser_follow_new_tab(&mut self) -> bool {
        let Some(id) = self.preview.browser_ui.tab_open_wait.clone() else {
            return false;
        };
        if !self.preview.browser_ui.tabs.iter().any(|tab| tab.id == id) {
            return false;
        }
        self.preview.browser_ui.tab_open_wait = None;
        self.browser_select_tab(&id);
        true
    }

    // ---- Memory Saver -----------------------------------------------------------------------

    /// One Memory Saver pass: note the page in view, then unload the tabs that stayed out of view
    /// for the "Unviewed for" time. An unloaded tab closes in the browser (CDP
    /// `Target.closeTarget`) and stays in the list; selecting it opens its URL again. True when
    /// the tab list changed.
    pub(super) fn browser_memory_saver_tick(&mut self) -> bool {
        if !self.pane_prefs().browser_memory_saver || self.preview.browser_ui.live.is_none() {
            return false;
        }
        let now = Instant::now();
        if self
            .preview
            .browser_ui
            .memory_checked
            .is_some_and(|last| now.saturating_duration_since(last) < MEMORY_CHECK_EVERY)
        {
            return false;
        }
        self.preview.browser_ui.memory_checked = Some(now);
        let idle = memory_idle(self.pane_prefs().browser_memory_minutes);
        let ui = &mut self.preview.browser_ui;
        ui.tab_viewed
            .retain(|id, _| ui.tabs.iter().any(|tab| tab.id == *id));
        for tab in &ui.tabs {
            ui.tab_viewed.entry(tab.id.clone()).or_insert(now);
        }
        if ui.open
            && let Some(active) = ui.active_tab.clone()
        {
            ui.tab_viewed.insert(active, now);
        }
        // The page in view stays; with the panel hidden the active tab is the one to keep too.
        let victims = idle_tabs(
            &ui.tabs,
            ui.active_tab.as_deref(),
            &ui.tab_viewed,
            now,
            idle,
        );
        for id in &victims {
            // Not asked again before it has been out of view for the whole time once more.
            self.preview.browser_ui.tab_viewed.insert(id.clone(), now);
            self.browser_discard_tab(id);
        }
        false
    }

    /// Close `id` in the browser unless it holds typed input, then list it as unloaded.
    fn browser_discard_tab(&mut self, id: &str) {
        #[cfg(test)]
        if super::actions::SUPPRESS_BROWSER_OPS.with(std::cell::Cell::get) {
            return;
        }
        let Some(port) = self
            .preview
            .browser_profile
            .as_ref()
            .map(|profile| profile.port)
        else {
            return;
        };
        let Some(tab) = self
            .preview
            .browser_ui
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .cloned()
        else {
            return;
        };
        self.spawn_task(
            "browser memory saver",
            move || {
                lumen_integrations::browser::discard_tab(port, &tab.id)
                    .map(|closed| closed.then_some(tab))
                    .map_err(|err| err.to_string())
            },
            // A tab that was kept, or could not be asked, simply stays.
            |state, result| {
                if let Ok(Some(tab)) = result {
                    state.browser_freeze_tab(tab);
                    state.browser_send(LiveCommand::RefreshTabs);
                }
            },
        );
    }

    /// The tab is closed in the browser: keep it in the list so selecting it opens it again.
    pub(super) fn browser_freeze_tab(&mut self, tab: PageTarget) {
        self.preview.browser_ui.frozen_seq = self.preview.browser_ui.frozen_seq.wrapping_add(1);
        let frozen_id = format!("{FROZEN_PREFIX}{}", self.preview.browser_ui.frozen_seq);
        let title = if tab.title.trim().is_empty() {
            tab.url.clone()
        } else {
            tab.title.clone()
        };
        self.preview.browser_ui.tab_viewed.remove(&tab.id);
        self.preview
            .browser_ui
            .tabs
            .retain(|other| other.id != tab.id);
        self.preview.browser_ui.frozen_tabs.push(FrozenTab {
            id: frozen_id,
            url: tab.url,
            title: title.clone(),
        });
        super::apply::append_frozen(&mut self.preview.browser_ui);
        self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
            "terminal_browser.tab.unloaded",
            &[("title", lumen_i18n::Arg::Str(&title))],
        ));
    }

    /// Reopen an unloaded tab from its URL and select it.
    pub(super) fn browser_thaw_tab(&mut self, id: &str) {
        let Some(at) = self
            .preview
            .browser_ui
            .frozen_tabs
            .iter()
            .position(|tab| tab.id == id)
        else {
            return;
        };
        let tab = self.preview.browser_ui.frozen_tabs.remove(at);
        self.preview
            .browser_ui
            .tabs
            .retain(|target| target.id != id);
        self.browser_open_tab(&tab.url, false, false);
    }

    // ---- link answer ------------------------------------------------------------------------

    /// Ask where `url` should open ("Ask each time").
    pub(crate) fn browser_ask_link(&mut self, url: &str, opener: fn(&str) -> bool) {
        self.preview.browser_ui.link_ask = Some(LinkAsk {
            url: url.to_owned(),
            opener,
            remember: false,
        });
    }

    /// The link waiting for an answer.
    #[must_use]
    pub fn browser_link_ask(&self) -> Option<&LinkAsk> {
        self.preview.browser_ui.link_ask.as_ref()
    }

    pub fn browser_link_ask_toggle_remember(&mut self) {
        if let Some(ask) = self.preview.browser_ui.link_ask.as_mut() {
            ask.remember = !ask.remember;
        }
    }

    /// Answer the dialog: open in Lumen or in the system browser. With "Remember my choice" the
    /// answer becomes the Link routing setting.
    pub fn browser_link_ask_choose(&mut self, in_lumen: bool) {
        let Some(ask) = self.preview.browser_ui.link_ask.take() else {
            return;
        };
        if ask.remember {
            self.set_browser_link_routing(u8::from(!in_lumen));
        }
        let opened = self.open_web_link_as(&ask.url, ask.opener, in_lumen);
        self.status = StatusMessage::from(lumen_i18n::tr_args(
            if opened {
                "state.msg.opened_target"
            } else {
                "state.msg.could_not_open_target"
            },
            &[(
                "target",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&ask.url)),
            )],
        ));
    }

    /// Dismiss the dialog. True when one was open.
    pub fn browser_link_ask_cancel(&mut self) -> bool {
        self.preview.browser_ui.link_ask.take().is_some()
    }

    // ---- remote hosts -----------------------------------------------------------------------

    /// A `localhost` link that came from a remote host (its terminal or a remote chat),
    /// rewritten to the local end of an SSH port forward to that host, unless the matching
    /// Remote browsing setting says to open it on this computer. Remote server workspaces and
    /// plain SSH hosts have a setting each. Links from this computer stay as they are.
    pub(super) fn remote_link_url(&mut self, url: &str) -> String {
        let Some(port) = loopback_port(url) else {
            return url.to_owned();
        };
        let Some(origin) = self.remote_link_origin() else {
            return url.to_owned();
        };
        let workspace = self.remote_host_index(&origin).is_some_and(|index| {
            self.remote_session(index)
                .is_some_and(|session| session.workspace.is_some())
        });
        let prefs = self.pane_prefs();
        let setting = if workspace {
            prefs.browser_remote_workspaces
        } else {
            prefs.browser_ssh_workspaces
        };
        if setting != 1 {
            return url.to_owned();
        }
        match self.ensure_port_forward(&origin, port) {
            Ok(local) => with_local_port(url, local),
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "terminal_browser.link.forward_failed",
                    &[
                        ("port", lumen_i18n::Arg::Str(&port.to_string())),
                        ("err", lumen_i18n::Arg::Str(&forward_error_text(&err))),
                    ],
                ));
                url.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, url: &str) -> PageTarget {
        PageTarget {
            id: id.to_owned(),
            url: url.to_owned(),
            title: String::new(),
            ws_url: String::new(),
        }
    }

    #[test]
    fn settings_indexes_map_to_zoom_and_idle_time() {
        assert_eq!(zoom_percent_for(0), 50);
        assert_eq!(zoom_percent_for(3), 100);
        assert_eq!(zoom_percent_for(6), 150);
        assert_eq!(zoom_percent_for(200), 150);
        assert_eq!(memory_idle(0), Duration::from_secs(15 * 60));
        assert_eq!(memory_idle(3), Duration::from_secs(4 * 3600));
        assert_eq!(memory_idle(9), Duration::from_secs(4 * 3600));
    }

    #[test]
    fn only_idle_background_web_tabs_are_unloaded() {
        let now = Instant::now();
        let long_ago = now.checked_sub(Duration::from_secs(3600)).unwrap_or(now);
        let tabs = vec![
            tab("A", "https://a.test/"),
            tab("B", "https://b.test/"),
            tab("C", "devtools://x"),
            tab("D", "https://d.test/"),
            tab("frozen:1", "https://f.test/"),
            tab("E", "about:blank"),
        ];
        let mut viewed = BTreeMap::new();
        for id in ["A", "B", "C", "E", "frozen:1"] {
            viewed.insert(id.to_owned(), long_ago);
        }
        viewed.insert("D".to_owned(), now);
        let idle = Duration::from_secs(1800);
        // A is in view; C and E are not web pages; frozen ones are already gone; D was just seen.
        assert_eq!(idle_tabs(&tabs, Some("A"), &viewed, now, idle), vec!["B"]);
        // Nothing is unloaded before the time is up.
        assert!(idle_tabs(&tabs, Some("A"), &viewed, now, Duration::from_secs(7200)).is_empty());
        // A tab without a viewed time is never a candidate.
        assert!(idle_tabs(&tabs, None, &BTreeMap::new(), now, idle).is_empty());
    }

    fn fresh_state(name: &str) -> (State, lumen_common::testutil::TestDir) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-browser-routing", name);
        super::super::actions::SUPPRESS_BROWSER_OPS.with(|flag| flag.set(true));
        (State::new_with_data_dir(dir.join("data")), dir)
    }

    fn record_open(url: &str) -> bool {
        OPENED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(url.to_owned());
        true
    }

    static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    #[test]
    fn ask_each_time_waits_for_an_answer_and_can_remember_it() {
        let (mut state, dir) = fresh_state("ask");
        state.set_browser_link_routing(2);
        assert!(state.open_web_link("https://ask.test/a", record_open, false));
        assert_eq!(
            state.browser_link_ask().map(|ask| ask.url.as_str()),
            Some("https://ask.test/a")
        );
        assert!(
            !OPENED
                .lock()
                .is_ok_and(|o| o.iter().any(|u| u == "https://ask.test/a"))
        );
        // The system browser answer opens it through the opener and keeps the setting.
        state.browser_link_ask_choose(false);
        assert!(
            OPENED
                .lock()
                .is_ok_and(|o| o.iter().any(|u| u == "https://ask.test/a"))
        );
        assert!(state.browser_link_ask().is_none());
        assert_eq!(state.pane_prefs().browser_link_routing, 2);
        // Remembering turns the answer into the setting; Lumen is index 0.
        assert!(state.open_web_link("https://ask.test/b", record_open, false));
        state.browser_link_ask_toggle_remember();
        state.browser_link_ask_choose(true);
        assert_eq!(state.pane_prefs().browser_link_routing, 0);
        assert!(state.browser().open);
        assert!(
            !OPENED
                .lock()
                .is_ok_and(|o| o.iter().any(|u| u == "https://ask.test/b"))
        );
        // Escape-style cancel opens nothing.
        state.set_browser_link_routing(2);
        assert!(state.open_web_link("https://ask.test/c", record_open, false));
        assert!(state.browser_link_ask_cancel());
        assert!(!state.browser_link_ask_cancel());
        assert!(
            !OPENED
                .lock()
                .is_ok_and(|o| o.iter().any(|u| u == "https://ask.test/c"))
        );
        // The shift setting turns "ask" into Lumen without asking.
        state.set_browser_modifier_shift(true);
        assert!(state.open_web_link("https://ask.test/d", record_open, true));
        assert!(state.browser_link_ask().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn link_placement_background_and_tab_follow_the_settings() {
        let (mut state, dir) = fresh_state("place");
        state.set_browser_link_routing(0);
        // Split (default): the link loads in the current page and shows the browser.
        state.open_web_link("https://place.test/a", record_open, false);
        assert!(state.browser().open);
        assert!(!state.browser().tab_open_follow);
        // Tab: a new CDP tab the panel selects once it is listed.
        state.set_browser_open_placement(1);
        state.open_web_link("https://place.test/b", record_open, false);
        assert!(state.browser().tab_open_follow);
        // Background: no focus change, nothing to select.
        state.set_browser_open_background(true);
        state.open_web_link("https://place.test/c", record_open, false);
        assert!(!state.browser().tab_open_follow);
        assert!(
            state
                .browser()
                .notice
                .as_deref()
                .is_some_and(|notice| notice.contains("place.test"))
        );
        // Window: also never followed.
        state.set_browser_open_background(false);
        state.set_browser_open_placement(2);
        state.open_web_link("https://place.test/d", record_open, false);
        assert!(!state.browser().tab_open_follow);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unloaded_tab_stays_listed_and_comes_back_when_selected() {
        let (mut state, dir) = fresh_state("frozen");
        state.preview.browser_ui.tabs = vec![tab("T1", "https://a.test/")];
        state.preview.browser_ui.frozen_tabs.push(FrozenTab {
            id: "frozen:1".to_owned(),
            url: "https://b.test/".to_owned(),
            title: "B".to_owned(),
        });
        super::super::apply::append_frozen(&mut state.preview.browser_ui);
        assert_eq!(state.browser().tabs.len(), 2);
        state.preview.browser_ui.active_tab = Some("T1".to_owned());
        state.preview.browser_ui.active_tab =
            super::super::apply::valid_active_tab(&state.preview.browser_ui);
        assert_eq!(state.browser().active_tab.as_deref(), Some("T1"));
        // Only one live tab: closing it is refused.
        state.browser_close_tab("T1");
        assert_eq!(state.browser().tabs.len(), 2);
        // Selecting the unloaded tab reopens its URL as a followed tab.
        state.browser_select_tab("frozen:1");
        assert!(state.browser().frozen_tabs.is_empty());
        assert!(state.browser().tab_open_follow);
        assert_eq!(state.browser().tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn identity_and_zoom_settings_resolve_per_site() {
        let (mut state, dir) = fresh_state("identity");
        assert_eq!(state.browser_user_agent_mode(), UserAgentMode::Native);
        state.set_browser_user_agent(1);
        assert_eq!(state.browser_user_agent_mode(), UserAgentMode::Clean);
        state.set_browser_user_agent(2);
        state.settings_set_text(SettingsField::BrowserUserAgent, " Probe/1.0 ");
        state.settings_save_browser_custom_user_agent();
        assert_eq!(
            state.browser_user_agent_mode(),
            UserAgentMode::Custom("Probe/1.0".to_owned())
        );
        state.settings_set_text(SettingsField::BrowserUserAgent, "  ");
        state.settings_save_browser_custom_user_agent();
        assert_eq!(state.pane_prefs().browser_custom_user_agent, "");
        assert_eq!(
            state.browser_user_agent_mode(),
            UserAgentMode::Custom(String::new())
        );
        // A site keeps the zoom the user gave it; others follow the default setting.
        state.preview.browser_ui.page.url = "https://zoom.test/page".to_owned();
        assert_eq!(state.browser_zoom_apply_step(10), 110);
        assert_eq!(
            state.browser().zoom_sites.get("https://zoom.test"),
            Some(&110)
        );
        state.preview.browser_ui.page.url = "https://other.test/".to_owned();
        assert!(!state.browser_sync_zoom() || state.browser().zoom == 100);
        state.set_browser_zoom(5);
        assert_eq!(state.browser().zoom, 125);
        state.preview.browser_ui.page.url = "https://zoom.test/again".to_owned();
        assert!(state.browser_sync_zoom());
        assert_eq!(state.browser().zoom, 110);
        assert_eq!(state.browser_zoom_apply_step(0), 125);
        assert!(state.browser().zoom_sites.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loopback_links_are_recognised_with_their_port() {
        assert_eq!(loopback_port("http://localhost:3000/x?y#z"), Some(3000));
        assert_eq!(loopback_port("https://127.0.0.1/"), Some(443));
        assert_eq!(loopback_port("http://[::1]:8080"), Some(8080));
        assert_eq!(loopback_port("http://LOCALHOST"), Some(80));
        assert_eq!(loopback_port("http://localhost:0/"), None);
        assert_eq!(loopback_port("http://localhost.evil.test:3000/"), None);
        assert_eq!(loopback_port("http://user@evil.test:3000/"), None);
        assert_eq!(loopback_port("http://remote.test/"), None);
        assert_eq!(loopback_port("file:///etc/hosts"), None);
        assert_eq!(
            with_local_port("http://127.0.0.1:3000/a?b#c", 13000),
            "http://localhost:13000/a?b#c"
        );
        assert_eq!(
            with_local_port("https://localhost", 8443),
            "https://localhost:8443"
        );
    }

    #[test]
    fn a_notice_never_shows_credentials() {
        assert_eq!(
            shown_authority("https://u:secret@host.test:8/p"),
            "host.test:8"
        );
    }
}
