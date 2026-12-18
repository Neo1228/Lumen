//! Breakpoints, watch expressions and exception filters survive a restart: one small JSON file in
//! the data directory, one entry per workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::{BpSpec, FunctionBp};

const FILE: &str = "debug-state.json";

/// What is kept for one workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) breakpoints: BTreeMap<PathBuf, BTreeMap<usize, BpSpec>>,
    pub(crate) functions: Vec<FunctionBp>,
    pub(crate) exceptions: BTreeSet<String>,
    pub(crate) watches: Vec<String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn read_all(data_dir: &Path) -> Map<String, Value> {
    fs::read_to_string(data_dir.join(FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("workspaces").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// The saved state of `workspace` (empty when nothing was saved or the file is damaged).
pub(crate) fn load(data_dir: &Path, workspace: &Path) -> Saved {
    let all = read_all(data_dir);
    let Some(entry) = all.get(workspace.to_string_lossy().as_ref()) else {
        return Saved::default();
    };
    let mut saved = Saved::default();
    for bp in entry["breakpoints"].as_array().into_iter().flatten() {
        let (Some(path), Some(line)) = (text(bp, "path"), bp["line"].as_u64()) else {
            continue;
        };
        saved
            .breakpoints
            .entry(PathBuf::from(path))
            .or_default()
            .insert(
                line as usize,
                BpSpec {
                    condition: text(bp, "condition"),
                    hit_count: text(bp, "hit"),
                    log_message: text(bp, "log"),
                },
            );
    }
    for f in entry["functions"].as_array().into_iter().flatten() {
        if let Some(name) = text(f, "name") {
            saved.functions.push(FunctionBp {
                name,
                condition: text(f, "condition"),
            });
        }
    }
    saved.exceptions = entry["exceptions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    saved.watches = entry["watches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    saved
}

/// Write the state of `workspace` (an empty state removes its entry). Replaces the file in one
/// rename, so a crash never leaves half a file.
pub(crate) fn save(data_dir: &Path, workspace: &Path, saved: &Saved) -> std::io::Result<()> {
    let mut all = read_all(data_dir);
    let key = workspace.to_string_lossy().into_owned();
    if *saved == Saved::default() {
        all.remove(&key);
    } else {
        let breakpoints: Vec<Value> = saved
            .breakpoints
            .iter()
            .flat_map(|(path, lines)| {
                lines.iter().map(move |(line, spec)| {
                    json!({"path": path.to_string_lossy(), "line": line,
                        "condition": spec.condition, "hit": spec.hit_count, "log": spec.log_message})
                })
            })
            .collect();
        let functions: Vec<Value> = saved
            .functions
            .iter()
            .map(|f| json!({"name": f.name, "condition": f.condition}))
            .collect();
        all.insert(
            key,
            json!({"breakpoints": breakpoints, "functions": functions,
                "exceptions": saved.exceptions, "watches": saved.watches}),
        );
    }
    fs::create_dir_all(data_dir)?;
    let target = data_dir.join(FILE);
    let text = serde_json::to_vec_pretty(&json!({"workspaces": all}))?;
    lumen_core::fsutil::write_atomic(&target, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_state_reads_back_and_other_workspaces_are_kept() {
        let dir = std::env::temp_dir().join(format!("lumen-dbg-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (a, b) = (Path::new("/w/a"), Path::new("/w/b"));
        let mut saved = Saved::default();
        saved
            .breakpoints
            .entry("/w/a/x.rs".into())
            .or_default()
            .insert(
                4,
                BpSpec {
                    condition: Some("i > 2".into()),
                    hit_count: Some("3".into()),
                    log_message: None,
                },
            );
        saved.functions.push(FunctionBp {
            name: "main".into(),
            condition: None,
        });
        saved.exceptions.insert("uncaught".into());
        saved.watches.push("total".into());
        save(&dir, a, &saved).expect("save a");
        save(&dir, b, &Saved::default()).expect("save b");
        assert_eq!(load(&dir, a), saved);
        assert_eq!(load(&dir, b), Saved::default());
        save(&dir, a, &Saved::default()).expect("clear a");
        assert_eq!(load(&dir, a), Saved::default());
        fs::write(dir.join(FILE), "not json").expect("damage");
        assert_eq!(load(&dir, a), Saved::default());
        let _ = fs::remove_dir_all(&dir);
    }
}
