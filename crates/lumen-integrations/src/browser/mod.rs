//! Workspace-scoped browser launch, history, annotations and CDP client.
//!
//! Uses a locally installed Chrome/Chromium family browser via the Chrome
//! DevTools Protocol (CDP). Beyond `ureq` for the `/json/list` discovery
//! request, the minimal RFC 6455 client (`ws`) and the base64/SHA-1 helpers
//! (`crate::codec`) are implemented locally.
//!
//! - `discover`: find the browser executable
//! - `workspace`: workspace key and profile directory
//! - `launch`: start or reuse the browser, read `DevToolsActivePort`
//! - `target` / `ws` / `cdp`: page-target selection, websocket, CDP calls
//! - `store` / `history` / `annotate`: per-workspace JSON persistence

mod agent;
mod annotate;
mod cdp;
mod clipboard;
mod cookies;
mod discover;
mod emulation;
mod events;
mod history;
mod identity;
mod launch;
mod live;
mod prompts;
mod session;
mod store;
mod target;
mod workspace;
mod ws;
mod ws_client;

pub use agent::{
    AGENT_CURSOR_INSTALL_JS, AgentBrowser, AgentCursor, BrowserPolicy, MAX_SCREENSHOT_BYTES,
    MAX_SNAPSHOT_CHARS, MAX_SNAPSHOT_ELEMENTS, MAX_WAIT_MS, SnapshotCache, base64_png,
    clear_agent_cursor, current_agent_cursor, normalize_origin, origin_of, policy_path,
    update_agent_cursor,
};
pub use annotate::{
    DesignAnnotation, add_annotation, annotations, format_annotation_for_chat,
    format_annotations_for_chat, remove_annotation,
};
pub use cdp::{
    CdpClient, ClearKind, FindDirection, FindResult, HistoryEntry, NavigationHistory, PageState,
    clear_data_summary, decode_screenshot_data,
};
pub use clipboard::copy_image_to_clipboard;
pub use cookies::{
    CookieFormat, ImportedCookie, MAX_COOKIE_FILE_BYTES, MAX_COOKIES, ParsedCookies, clear_store,
    load_store, merge_into_store, parse_cookie_file, parse_cookie_text, set_cookies_params,
    store_path,
};
pub use discover::find_browser;
pub use emulation::{DEVICE_PRESETS, DevicePreset, device_preset, find_device_preset};
pub use events::{
    ConsoleEntry, MAX_CONSOLE_ENTRIES, MAX_EVENT_TEXT_CHARS, MAX_NETWORK_ENTRIES, NetworkEntry,
};
pub use history::{BrowserHistoryEntry, append_visit, history};
pub use identity::{
    MAX_CUSTOM_USER_AGENT, UserAgentMode, UserAgentOverride, clean_user_agent,
    validate_custom_user_agent,
};
pub use launch::{BrowserProfile, discover_port, endpoint_alive, launch, profile_dir};
pub use live::{
    BrowserLive, DownloadNotice, DownloadState, LiveButton, LiveCommand, LiveKey, LiveShared,
    LiveSnapshot, MAX_LIVE_FRAME_BYTES, PageCursor, PageProbe, PopupOpened, SCREENCAST_FORMAT,
    TabOpened, popup_from_event,
};
pub use prompts::{LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind, PromptReply};
pub use session::{BrowserHandle, BrowserStatus, connect_session};
pub use target::{PageTarget, close_tab, create_tab, list_pages};
pub use workspace::{profile_dir_for, set_shared_profile, shared_profile};
pub use ws_client::{WsClient, WsServerConn, close_code};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::ops::Deref;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Directory removed when the guard drops (also when a test panics).
    pub(super) struct TestDir(PathBuf);

    impl Deref for TestDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for TestDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Fresh empty directory under the system temp dir, removed on drop.
    pub(super) fn temp_dir(label: &str) -> Result<TestDir, String> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "lumen-browser-test-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|err| format!("temp dir create failed: {err}"))?;
        Ok(TestDir(dir))
    }
}
