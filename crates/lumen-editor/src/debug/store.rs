//! Breakpoints, watch expressions and exception filters survive a restart: one small JSON file in
//! the data directory, one entry per workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// What makes a breakpoint more than a stop: a condition, a hit count, a message to log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BpSpec {
    pub condition: Option<String>,
    /// DAP `hitCondition`, such as `3` or `>= 3`.
    pub hit_count: Option<String>,
    /// A log point prints this instead of stopping.
    pub log_message: Option<String>,
}

impl BpSpec {
    pub fn mark(&self) -> BpMark {
        if self.log_message.is_some() {
            BpMark::Log
        } else if self.condition.is_some() || self.hit_count.is_some() {
            BpMark::Conditional
        } else {
            BpMark::Plain
        }
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(c) = &self.condition {
            parts.push(format!("if {c}"));
        }
        if let Some(h) = &self.hit_count {
            parts.push(format!("hit {h}"));
        }
        if let Some(l) = &self.log_message {
            parts.push(format!("log {l}"));
        }
        parts.join(" · ")
    }

    pub fn request_item(&self, line: usize) -> Value {
        let mut item = json!({"line": line + 1});
        if let Some(c) = &self.condition {
            item["condition"] = json!(c);
        }
        if let Some(h) = &self.hit_count {
            item["hitCondition"] = json!(h);
        }
        if let Some(l) = &self.log_message {
            item["logMessage"] = json!(l);
        }
        item
    }
}

/// A breakpoint on a function name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionBp {
    pub name: String,
    pub condition: Option<String>,
}

/// How the gutter draws a breakpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BpMark {
    Plain,
    Conditional,
    Log,
    /// The adapter could not place it (yet).
    Unverified,
}

const FILE: &str = "debug-state.json";

/// What is kept for one workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub breakpoints: BTreeMap<PathBuf, BTreeMap<usize, BpSpec>>,
    pub functions: Vec<FunctionBp>,
    pub exceptions: BTreeSet<String>,
    pub watches: Vec<String>,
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
pub fn load(data_dir: &Path, workspace: &Path) -> Saved {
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
pub fn save(data_dir: &Path, workspace: &Path, saved: &Saved) -> std::io::Result<()> {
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
    fn a_breakpoint_request_item_carries_its_options() {
        let spec = BpSpec {
            condition: Some("a".into()),
            hit_count: Some("3".into()),
            log_message: Some("m".into()),
        };
        assert_eq!(
            spec.request_item(4),
            json!({"line": 5, "condition": "a", "hitCondition": "3", "logMessage": "m"})
        );
        assert_eq!(BpSpec::default().request_item(0), json!({"line": 1}));
        assert_eq!(spec.mark(), BpMark::Log);
    }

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
