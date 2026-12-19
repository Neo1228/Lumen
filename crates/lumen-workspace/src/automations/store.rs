//! Automation definitions: `automations.json` persistence, validation and
//! id/name selectors.

use super::schedule::parse_schedule;
use super::{Automation, AutomationStore, cursor};
use crate::error::WorkspaceError;
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const AUTOMATIONS_FILE: &str = "automations.json";
const MAX_NAME_CHARS: usize = 64;
const MAX_SLUG_CHARS: usize = 40;
const MAX_STORE_BYTES: u64 = 1024 * 1024;

/// Load automations from `$data_dir/automations.json`.
///
/// A missing or corrupt file yields an empty store that keeps `data_dir`.
pub fn load(data_dir: &Path) -> AutomationStore {
    let mut store = AutomationStore {
        data_dir: data_dir.to_path_buf(),
        items: Vec::new(),
    };
    let path = data_dir.join(AUTOMATIONS_FILE);
    let Ok(file) = File::open(&path) else {
        return store;
    };
    let mut text = String::new();
    if file
        .take(MAX_STORE_BYTES + 1)
        .read_to_string(&mut text)
        .is_err()
        || text.len() as u64 > MAX_STORE_BYTES
    {
        return store;
    }
    if let Ok(items) = serde_json::from_str::<Vec<Automation>>(&text) {
        store.items = normalize_items(items);
        return store;
    }
    #[derive(Deserialize)]
    struct Wrapper {
        #[serde(default)]
        items: Vec<Automation>,
    }
    match serde_json::from_str::<Wrapper>(&text) {
        Ok(wrapper) => store.items = normalize_items(wrapper.items),
        Err(_) => lumen_core::fsutil::preserve_corrupt(&path),
    }
    store
}

fn normalize_items(items: Vec<Automation>) -> Vec<Automation> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.id.trim().is_empty() || !seen.insert(item.id.clone()) {
            continue;
        }
        out.push(item);
    }
    out
}

/// Persist automations atomically as pretty-printed JSON.
pub fn save(store: &AutomationStore) -> Result<(), WorkspaceError> {
    let dir = &store.data_dir;
    fs::create_dir_all(dir).map_err(|err| format!("failed to create {}: {err}", dir.display()))?;
    let path = dir.join(AUTOMATIONS_FILE);
    let mut body = serde_json::to_string_pretty(&store.items)
        .map_err(|err| format!("failed to serialize automations: {err}"))?;
    body.push('\n');
    Ok(lumen_core::fsutil::write_private(&path, body)
        .map_err(|err| format!("failed to write {}: {err}", path.display()))?)
}

/// Validate and append a new automation. New automations start disabled.
pub fn add(
    store: &mut AutomationStore,
    name: &str,
    schedule: &str,
    workspace: &str,
    prompt: &str,
    precheck: &str,
) -> Result<Automation, WorkspaceError> {
    add_with_options(store, name, schedule, workspace, prompt, precheck, false)
}

/// [`add`] with the fresh-worktree-per-run option.
pub fn add_with_options(
    store: &mut AutomationStore,
    name: &str,
    schedule: &str,
    workspace: &str,
    prompt: &str,
    precheck: &str,
    fresh_worktree: bool,
) -> Result<Automation, WorkspaceError> {
    let name = name.trim();
    let name_len = name.chars().count();
    if name_len == 0 || name_len > MAX_NAME_CHARS {
        return Err(format!("automation name must be 1-{MAX_NAME_CHARS} characters").into());
    }
    let lower_name = name.to_lowercase();
    if store
        .items
        .iter()
        .any(|existing| existing.name.trim().to_lowercase() == lower_name)
    {
        return Err(format!("automation name already exists: {name}").into());
    }
    let schedule = parse_schedule(schedule)?;
    let workspace = workspace.trim();
    if workspace.is_empty() {
        return Err(WorkspaceError::Message(
            "automation workspace cannot be empty".to_string(),
        ));
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err(WorkspaceError::Message(
            "automation prompt cannot be empty".to_string(),
        ));
    }
    let precheck = precheck.trim();
    let id = next_id(store, &slugify(name));
    let automation = Automation {
        id,
        name: name.to_string(),
        schedule,
        workspace: workspace.to_string(),
        prompt: prompt.to_string(),
        precheck: precheck.to_string(),
        enabled: false,
        last_run_unix: None,
        fresh_worktree,
    };
    store.items.push(automation.clone());
    Ok(automation)
}

/// Update an automation's editable fields, keeping its id, enable state and last run.
#[allow(clippy::too_many_arguments, reason = "one argument per editable field")]
pub fn update(
    store: &mut AutomationStore,
    selector: &str,
    name: &str,
    schedule: &str,
    workspace: &str,
    prompt: &str,
    precheck: &str,
    fresh_worktree: bool,
) -> Result<Automation, WorkspaceError> {
    let index = find_index(store, selector)?;
    let name = name.trim();
    let name_len = name.chars().count();
    if name_len == 0 || name_len > MAX_NAME_CHARS {
        return Err(format!("automation name must be 1-{MAX_NAME_CHARS} characters").into());
    }
    let lower_name = name.to_lowercase();
    if store
        .items
        .iter()
        .enumerate()
        .any(|(i, existing)| i != index && existing.name.trim().to_lowercase() == lower_name)
    {
        return Err(format!("automation name already exists: {name}").into());
    }
    let schedule = parse_schedule(schedule)?;
    let workspace = workspace.trim();
    if workspace.is_empty() {
        return Err(WorkspaceError::Message(
            "automation workspace cannot be empty".to_string(),
        ));
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err(WorkspaceError::Message(
            "automation prompt cannot be empty".to_string(),
        ));
    }
    let item = store
        .items
        .get_mut(index)
        .ok_or_else(|| format!("automation not found: {selector}"))?;
    item.name = name.to_string();
    item.schedule = schedule;
    item.workspace = workspace.to_string();
    item.prompt = prompt.to_string();
    item.precheck = precheck.trim().to_string();
    item.fresh_worktree = fresh_worktree;
    Ok(item.clone())
}

/// Enable or disable an automation selected by id or unique name.
pub fn set_enabled(
    store: &mut AutomationStore,
    selector: &str,
    enabled: bool,
) -> Result<(), WorkspaceError> {
    let index = find_index(store, selector)?;
    let item = store
        .items
        .get_mut(index)
        .ok_or_else(|| format!("automation not found: {selector}"))?;
    item.enabled = enabled;
    if enabled {
        // Arm from now: slots that passed while it was off are not catch-up material. The cursor is the
        // minute before, so a slot in the current minute still fires.
        let armed = lumen_core::timeutil::now_secs() / 60 * 60;
        cursor::set_cursor(&store.data_dir, &item.id, armed.saturating_sub(60), true)?;
    }
    Ok(())
}

/// Remove an automation selected by id or unique name.
pub fn remove(store: &mut AutomationStore, selector: &str) -> Result<(), WorkspaceError> {
    let index = find_index(store, selector)?;
    if index < store.items.len() {
        let removed = store.items.remove(index);
        cursor::forget_cursor(&store.data_dir, &removed.id)?;
    }
    Ok(())
}

/// Look up an automation by exact id or unique case-insensitive name.
#[cfg(test)]
pub(crate) fn find<'a>(store: &'a AutomationStore, selector: &str) -> Option<&'a Automation> {
    let selector = selector.trim();
    if selector.is_empty() {
        return None;
    }
    if let Some(item) = store.items.iter().find(|item| item.id == selector) {
        return Some(item);
    }
    let lower = selector.to_lowercase();
    let mut matches = store
        .items
        .iter()
        .filter(|item| item.name.trim().to_lowercase() == lower);
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(first)
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            slug.push(ch.to_ascii_lowercase());
            pending_dash = false;
        } else {
            pending_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("automation");
    }
    if slug.len() > MAX_SLUG_CHARS {
        slug.truncate(MAX_SLUG_CHARS);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    slug
}

fn next_id(store: &AutomationStore, slug: &str) -> String {
    let base = format!("{slug}-{}", lumen_core::timeutil::now_secs());
    let mut candidate = base.clone();
    let mut suffix = 1_u64;
    while store.items.iter().any(|item| item.id == candidate) {
        suffix = suffix.saturating_add(1);
        candidate = format!("{base}-{suffix}");
    }
    candidate
}

pub(super) fn find_index(store: &AutomationStore, selector: &str) -> Result<usize, WorkspaceError> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(WorkspaceError::Message(
            "automation selector cannot be empty".to_string(),
        ));
    }
    if let Some(index) = store.items.iter().position(|item| item.id == selector) {
        return Ok(index);
    }
    let lower = selector.to_lowercase();
    let matches: Vec<usize> = store
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.name.trim().to_lowercase() == lower)
        .map(|(index, _)| index)
        .collect();
    match matches.as_slice() {
        [index] => Ok(*index),
        [] => Err(format!("automation not found: {selector}").into()),
        _ => Err(format!("ambiguous automation selector: {selector}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::test_support::{dummy, must_add, temp_dir};

    #[test]
    fn add_validates_and_defaults() {
        let mut store = AutomationStore::default();
        assert!(add(&mut store, "   ", "@daily", "/tmp", "p", "").is_err());
        let long_name = "n".repeat(65);
        assert!(add(&mut store, &long_name, "@daily", "/tmp", "p", "").is_err());
        assert!(add(&mut store, "Task", "nonsense", "/tmp", "p", "").is_err());
        assert!(add(&mut store, "Task", "@daily", "   ", "p", "").is_err());
        assert!(add(&mut store, "Task", "@daily", "/tmp", "  ", "").is_err());

        let max_name = "m".repeat(64);
        let max_auto = must_add(&mut store, &max_name, "@daily", "/tmp", "p", "");
        assert_eq!(max_auto.name, max_name);

        let auto = must_add(
            &mut store,
            "  Morning Summary  ",
            "daily@09:30",
            "  /tmp/work  ",
            "  summarize repo  ",
            "  test -d .  ",
        );
        assert_eq!(auto.name, "Morning Summary");
        assert_eq!(auto.schedule, "30 9 * * *");
        assert_eq!(auto.workspace, "/tmp/work");
        assert_eq!(auto.prompt, "summarize repo");
        assert_eq!(auto.precheck, "test -d .");
        assert!(!auto.enabled);
        assert_eq!(auto.last_run_unix, None);
        assert!(!auto.id.is_empty());
        assert!(auto.id.starts_with("morning-summary-"));

        assert!(add(&mut store, "morning summary", "@daily", "/tmp", "p", "").is_err());
        assert_eq!(store.items.len(), 2);
    }

    #[test]
    fn ids_unique_for_colliding_slugs() {
        let mut store = AutomationStore::default();
        let first = must_add(&mut store, "My Task", "@daily", "/tmp", "p", "");
        let second = must_add(&mut store, "My-Task", "@daily", "/tmp", "p", "");
        assert_ne!(first.id, second.id);
        let third = must_add(&mut store, "!!!", "@daily", "/tmp", "p", "");
        assert!(third.id.starts_with("automation-"));
    }

    #[test]
    fn load_and_save_roundtrip_and_corrupt_file() {
        let dir = temp_dir("persist");
        let nested = dir.join("nested");
        assert!(load(&nested).items.is_empty());
        assert_eq!(load(&nested).data_dir, nested);

        let mut store = load(&nested);
        let auto = must_add(
            &mut store,
            "Nightly",
            "@daily",
            "/tmp",
            "run tests",
            "exit 0",
        );
        assert!(set_enabled(&mut store, &auto.id, true).is_ok());
        assert!(save(&store).is_ok());

        let json_path = nested.join("automations.json");
        let text = fs::read_to_string(&json_path).unwrap_or_default();
        assert!(text.contains('\n'), "pretty json should have newlines");
        assert!(text.contains("\"Nightly\""));

        let reloaded = load(&nested);
        assert_eq!(reloaded.items, store.items);
        assert!(reloaded.items.first().is_some_and(|item| item.enabled));

        assert!(fs::write(&json_path, "{not valid json").is_ok());
        assert!(load(&nested).items.is_empty());
        let kept = fs::read_to_string(lumen_core::fsutil::corrupt_copy_path(&json_path));
        assert_eq!(kept.unwrap_or_default(), "{not valid json");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_dedupes_ids_and_drops_empty_ids() {
        let dir = temp_dir("dedupe");
        let text = r#"[
            {"id":"a","name":"One","schedule":"@daily","workspace":"/tmp","prompt":"p","enabled":false},
            {"id":"a","name":"Duplicate","schedule":"@daily","workspace":"/tmp","prompt":"p","enabled":true},
            {"id":"","name":"Blank","schedule":"@daily","workspace":"/tmp","prompt":"p","enabled":true}
        ]"#;
        assert!(fs::write(dir.join("automations.json"), text).is_ok());
        let store = load(&dir);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].name, "One");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_accepts_wrapped_items() {
        let dir = temp_dir("wrapped");
        let text = "{\"items\":[{\"id\":\"a\",\"name\":\"A\",\"schedule\":\"@daily\",\"workspace\":\"/tmp\",\"prompt\":\"p\",\"enabled\":true}]}";
        assert!(fs::write(dir.join("automations.json"), text).is_ok());
        let store = load(&dir);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items.first().map(|item| item.id.as_str()), Some("a"));
        assert_eq!(
            store.items.first().map(|item| item.precheck.as_str()),
            Some("")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn selector_find_enable_remove_roundtrip() {
        let dir = temp_dir("selectors");
        let mut store = load(&dir);
        let first = must_add(&mut store, "First Task", "@daily", "/tmp", "p", "");
        let second = must_add(&mut store, "Second Task", "@daily", "/tmp", "p", "");

        assert_eq!(
            find(&store, &first.id).map(|item| item.id.clone()),
            Some(first.id.clone())
        );
        assert_eq!(
            find(&store, "FIRST TASK").map(|item| item.id.clone()),
            Some(first.id.clone())
        );
        assert!(find(&store, "missing").is_none());

        assert!(set_enabled(&mut store, "first task", true).is_ok());
        assert_eq!(store.items.first().map(|item| item.enabled), Some(true));
        assert!(save(&store).is_ok());
        let reloaded = load(&dir);
        assert_eq!(
            find(&reloaded, &first.id).map(|item| item.enabled),
            Some(true)
        );

        assert!(set_enabled(&mut store, &second.id, false).is_ok());
        assert!(set_enabled(&mut store, "missing", true).is_err());
        assert!(remove(&mut store, "second task").is_ok());
        assert_eq!(store.items.len(), 1);
        assert!(remove(&mut store, "second task").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_names_are_ambiguous() {
        let mut store = AutomationStore::default();
        let mut a = dummy();
        a.id = "one".to_string();
        a.name = "Same".to_string();
        let mut b = a.clone();
        b.id = "two".to_string();
        store.items.push(a);
        store.items.push(b);
        assert!(find(&store, "same").is_none());
        assert!(set_enabled(&mut store, "same", true).is_err());
        assert!(remove(&mut store, "same").is_err());
        assert!(set_enabled(&mut store, "one", true).is_ok());
    }
}
