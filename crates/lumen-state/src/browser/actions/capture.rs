//! Screenshots, element picking and capture scenes.

use super::*;

impl State {
    /// Arm the element picker: the next press on the page grabs or annotates that element.
    pub fn browser_start_pick(&mut self, mode: crate::browser::PickMode) {
        if !self.preview.browser_ui.open {
            self.browser_show_panel();
        }
        self.preview.browser_ui.pick = Some(mode);
        self.preview.browser_ui.notice = Some(lumen_i18n::tr(
            "state.msg.click_an_element_on_the_page_esc_cancels",
        ));
    }

    /// Disarm the element picker. True when it was armed.
    pub(crate) fn browser_cancel_pick(&mut self) -> bool {
        let armed = self.preview.browser_ui.pick.take().is_some();
        if armed {
            self.preview.browser_ui.notice = None;
        }
        armed
    }

    /// The press the armed picker took: find the element under it on a worker.
    pub(super) fn browser_pick_at(&mut self, mode: crate::browser::PickMode, x: f32, y: f32) {
        self.preview.browser_ui.notice = None;
        let (cwd, data_dir) = (self.ws.cwd.clone(), self.host.data_dir.clone());
        let target_id = self.preview.browser_ui.active_tab.clone();
        match mode {
            crate::browser::PickMode::Grab => self.spawn_task(
                "browser grab",
                move || {
                    lumen_integrations::browser::ops::grab_element(
                        &cwd,
                        &data_dir,
                        target_id.as_deref(),
                        x,
                        y,
                    )
                },
                |s, result| match result {
                    Ok((profile, text)) => {
                        let attached = s.attach_browser_profile(profile);
                        s.copy_text(&text, &lumen_i18n::tr("state.msg.page_element"));
                        s.note_detached(attached);
                    }
                    Err(status) => s.status = StatusMessage::info(status),
                },
            ),
            crate::browser::PickMode::Annotate => self.spawn_task(
                "browser annotate",
                move || {
                    let target = target_id.as_deref();
                    let (_, selector) = lumen_integrations::browser::ops::pick_selector_at(
                        &cwd, &data_dir, target, x, y,
                    )?;
                    lumen_integrations::browser::ops::capture_design(
                        &cwd, &data_dir, target, &selector,
                    )
                },
                |s, result| match result {
                    Ok((profile, pick)) => {
                        let attached = s.attach_browser_profile(profile);
                        s.browser_design_show(pick);
                        s.note_detached(attached);
                    }
                    Err(status) => s.status = StatusMessage::info(status),
                },
            ),
        }
    }

    pub fn browser_screenshot_to(&mut self, path: Option<PathBuf>, clipboard: bool) {
        self.browser_run(BrowserOp::Screenshot { path, clipboard }, false, None);
    }

    /// Save a screenshot under the workspace directory (default path).
    pub fn browser_screenshot(&mut self) {
        let path = self.ws.cwd.join(DEFAULT_SCREENSHOT_FILE);
        self.browser_screenshot_to(Some(path), false);
    }

    /// Capture a screenshot and put it on the clipboard.
    pub fn browser_screenshot_clipboard(&mut self) {
        self.browser_screenshot_to(None, true);
    }

    /// Deterministic browser panel scene with a live-looking page, logs and
    /// notices (no browser process is launched).
    pub(crate) fn scene_browser_live(&mut self) {
        use lumen_integrations::browser::{
            BrowserStatus, ConsoleEntry, DownloadNotice, DownloadState, NetworkEntry, PageTarget,
        };
        self.preview.browser_ui.open = true;
        self.layout
            .bench
            .show_in_primary_after(lumen_core::tabs::TabKind::Browser, None);
        self.preview.browser_ui.find_open = false;
        self.preview.browser_ui.console.clear();
        self.preview.browser_ui.network.clear();
        self.preview.browser_ui.downloads.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.device = None;
        self.preview.browser_ui.screenshot_png = None;
        let tabs = vec![
            PageTarget {
                id: "T1".into(),
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
                ws_url: "ws://127.0.0.1:9222/devtools/page/T1".into(),
            },
            PageTarget {
                id: "T2".into(),
                url: "http://localhost:3000/".into(),
                title: "Local app".into(),
                ws_url: "ws://127.0.0.1:9222/devtools/page/T2".into(),
            },
        ];
        self.preview.browser_ui.active_tab = Some("T1".into());
        let snapshot = lumen_integrations::browser::LiveSnapshot {
            revision: 1,
            status: BrowserStatus::Connected { port: 9222 },
            url: "https://docs.lumen.test/guide/browser".into(),
            title: "Browser guide · Lumen Docs".into(),
            loading: true,
            progress: 0.62,
            can_back: true,
            can_forward: false,
            console: vec![ConsoleEntry {
                kind: "console".into(),
                level: "log".into(),
                text: "live frame received".into(),
                url: "https://docs.lumen.test/app.js".into(),
                line: Some(12),
            }],
            network: vec![NetworkEntry {
                request_id: "r1".into(),
                method: "GET".into(),
                url: "https://docs.lumen.test/guide/browser".into(),
                status: Some(200),
                mime: "text/html".into(),
                resource_type: "Document".into(),
                failed: None,
            }],
            downloads: vec![DownloadNotice {
                guid: "d1".into(),
                filename: "browser-guide.pdf".into(),
                state: DownloadState::InProgress,
                received_bytes: 42,
                total_bytes: Some(100),
                path: None,
            }],
            cursor: lumen_integrations::browser::PageCursor::Text,
            preedit: "ㅎ".into(),
            tabs,
            active_tab: Some("T1".into()),
            ..lumen_integrations::browser::LiveSnapshot::default()
        };
        self.preview.browser_ui.live_revision = 0;
        self.preview.browser_ui.live_notice = None;
        apply_live_snapshot(self, snapshot);
        self.preview.browser_ui.address = "https://docs.lumen.test/guide/browser".into();
        self.preview.browser_ui.notice = Some(crate::browser::text::notice_text(
            "Loading https://docs.lumen.test/guide/browser",
        ));
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.browser"));
    }

    /// Browser panel with the History drawer open over the page.
    pub(crate) fn scene_browser_history(&mut self) {
        use lumen_integrations::browser::{BrowserHistoryEntry, DownloadState};
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.downloads[0].state = DownloadState::Completed;
        self.preview.browser_ui.downloads[0].received_bytes = 100;
        self.preview.browser_ui.bookmarks = vec![
            crate::browser::model::BrowserBookmark {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
            },
            crate::browser::model::BrowserBookmark {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
            },
        ];
        self.preview.browser_ui.history = vec![
            BrowserHistoryEntry {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
                visited_unix: 1_760_000_000,
            },
            BrowserHistoryEntry {
                url: "http://localhost:3000/".into(),
                title: "Local app".into(),
                visited_unix: 1_759_999_000,
            },
            BrowserHistoryEntry {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
                visited_unix: 1_759_998_000,
            },
        ];
        self.preview.browser_ui.history_query.clear();
        self.preview.browser_ui.overlay = crate::browser::model::BrowserOverlay::History;
    }

    /// Browser panel showing the local New Tab page with saved and recent pages.
    pub(crate) fn scene_browser_new_tab(&mut self) {
        use lumen_integrations::browser::BrowserHistoryEntry;
        self.scene_browser_live();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = None;
        self.preview.browser_ui.bookmarks = vec![
            crate::browser::model::BrowserBookmark {
                url: "https://docs.lumen.test/guide/browser".into(),
                title: "Browser guide · Lumen Docs".into(),
            },
            crate::browser::model::BrowserBookmark {
                url: "https://lumen.test/reference".into(),
                title: "Reference".into(),
            },
            crate::browser::model::BrowserBookmark {
                url: "https://lumen.test/shortcuts".into(),
                title: "Shortcuts".into(),
            },
        ];
        self.preview.browser_ui.history = vec![BrowserHistoryEntry {
            url: "http://localhost:3000/".into(),
            title: "Local app".into(),
            visited_unix: 1_759_999_000,
        }];
        self.browser_new_tab();
    }
}
