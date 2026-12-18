//! Per-workspace browser history (newest first, deduplicated, capped).

use crate::error::IntegrationsError;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::store;
use super::workspace::workspace_key;

const HISTORY_FILE: &str = "browser-history.json";
const MAX_HISTORY_PER_WORKSPACE: usize = 100;
const RECENT_DEDUP_WINDOW_SECS: u64 = 300;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserHistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_unix: u64,
}

/// Append a visit for `workspace`, collapsing consecutive/recent duplicates.
pub fn append_visit(
    workspace: &Path,
    data_dir: &Path,
    url: &str,
    title: &str,
) -> Result<BrowserHistoryEntry, IntegrationsError> {
    let url = url.trim();
    if url.is_empty() {
        return Err("url must not be empty".to_owned().into());
    }
    let title = title.trim();
    // A title equal to the URL is the caller not knowing the real one.
    let title_is_url = title == url;
    let visited_unix = lumen_core::timeutil::now_secs();
    let path = data_dir.join(HISTORY_FILE);
    store::update_list(
        &path,
        &workspace_key(workspace),
        |entries: &mut Vec<BrowserHistoryEntry>| {
            let latest_is_same = entries.first().is_some_and(|first| first.url == url);
            let previous = entries
                .iter()
                .position(|entry| {
                    entry.url == url
                        && (latest_is_same
                            || visited_unix.saturating_sub(entry.visited_unix)
                                <= RECENT_DEDUP_WINDOW_SECS)
                })
                .map(|index| entries.remove(index));
            let entry = BrowserHistoryEntry {
                url: url.to_owned(),
                title: match previous {
                    Some(previous)
                        if (title.is_empty() || title_is_url)
                            && !previous.title.is_empty()
                            && previous.title != url =>
                    {
                        previous.title
                    }
                    Some(previous) if title.is_empty() => previous.title,
                    _ => title.to_owned(),
                },
                visited_unix,
            };
            entries.insert(0, entry.clone());
            entries.truncate(MAX_HISTORY_PER_WORKSPACE);
            (entry, true)
        },
    )
}

/// Return up to `limit` most recent history entries for `workspace`.
pub fn history(
    workspace: &Path,
    data_dir: &Path,
    limit: usize,
) -> Result<Vec<BrowserHistoryEntry>, IntegrationsError> {
    let mut entries: Vec<BrowserHistoryEntry> =
        store::load_list(&data_dir.join(HISTORY_FILE), &workspace_key(workspace))?;
    entries.truncate(limit);
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;
    use serde_json::Value;
    use std::fs;

    #[test]
    fn history_append_dedup_cap_and_persistence() -> Result<(), String> {
        let tmp = temp_dir("history")?;
        let workspace = tmp.join("workspace");
        fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
        let data = tmp.join("data");

        let first = append_visit(&workspace, &data, "https://one.test", "One")?;
        assert_eq!(first.url, "https://one.test");
        assert_eq!(first.title, "One");
        append_visit(&workspace, &data, "https://two.test", "Two")?;
        // Consecutive duplicate collapses.
        let again = append_visit(&workspace, &data, "https://two.test", "Two Updated")?;
        assert_eq!(again.title, "Two Updated");
        let entries = history(&workspace, &data, 10)?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://two.test");
        assert_eq!(entries[0].title, "Two Updated");
        // Recent duplicate collapses and moves to front.
        append_visit(&workspace, &data, "https://one.test", "One Again")?;
        let entries = history(&workspace, &data, 10)?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://one.test");
        assert_eq!(entries[0].title, "One Again");
        // Limit respected.
        assert_eq!(history(&workspace, &data, 1)?.len(), 1);
        assert!(history(&workspace, &data, 0)?.is_empty());
        // Cap at 100 per workspace.
        for index in 0..150 {
            append_visit(
                &workspace,
                &data,
                &format!("https://site.test/page/{index}"),
                "Page",
            )?;
        }
        let capped = history(&workspace, &data, 500)?;
        assert_eq!(capped.len(), MAX_HISTORY_PER_WORKSPACE);
        assert_eq!(capped[0].url, "https://site.test/page/149");
        assert!(data.join(HISTORY_FILE).is_file());
        // Other workspace is isolated and file persists across reloads.
        let other = tmp.join("other");
        fs::create_dir_all(&other).map_err(|err| err.to_string())?;
        assert!(history(&other, &data, 10)?.is_empty());
        let reloaded = history(&workspace, &data, 5)?;
        assert_eq!(reloaded.len(), 5);
        let raw = fs::read_to_string(data.join(HISTORY_FILE)).map_err(|err| err.to_string())?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        assert!(parsed.is_object());
        assert!(append_visit(&workspace, &data, "   ", "blank").is_err());
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn a_url_passed_as_the_title_never_replaces_a_real_title() -> Result<(), String> {
        let tmp = temp_dir("history-url-title")?;
        let workspace = tmp.join("workspace");
        fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
        let data = tmp.join("data");
        append_visit(&workspace, &data, "https://a.test/", "Alpha")?;
        let again = append_visit(&workspace, &data, "https://a.test/", "https://a.test/")?;
        assert_eq!(again.title, "Alpha");
        let new = append_visit(&workspace, &data, "https://b.test/", "https://b.test/")?;
        assert_eq!(new.title, "https://b.test/", "nothing better is known yet");
        let better = append_visit(&workspace, &data, "https://b.test/", "Beta")?;
        assert_eq!(better.title, "Beta");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn revisit_without_title_keeps_the_previous_title_and_trims_input() -> Result<(), String> {
        let tmp = temp_dir("history-title")?;
        let workspace = tmp.join("workspace");
        fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
        let data = tmp.join("data");
        append_visit(&workspace, &data, " https://a.test ", " Alpha ")?;
        let again = append_visit(&workspace, &data, "https://a.test", "  ")?;
        assert_eq!(again.title, "Alpha");
        assert_eq!(again.url, "https://a.test");
        let fresh = append_visit(&workspace, &data, "https://b.test", "")?;
        assert_eq!(fresh.title, "");
        assert_eq!(history(&workspace, &data, 10)?.len(), 2);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
