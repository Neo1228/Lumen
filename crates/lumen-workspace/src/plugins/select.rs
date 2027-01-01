//! Which plugin a person means who types a name.

use super::key::{Origin, PluginKey};
use super::trust::load_state;
use super::{Plugin, v2};
use crate::hook_gate::main_checkout;
use std::collections::BTreeSet;
use std::path::Path;

/// The plugin `name` stands for in the folder `cwd`, whose discovered plugins are `found`. An id
/// means the plugin that is listed, or the one with a record when none is; `local:<id>`, `dev:<id>`,
/// `repo:<id>` and `repo:<path>:<id>` tell plugins of the same id apart.
///
/// # Errors
/// No plugin has the name, or more than one.
pub fn named(
    data_dir: &Path,
    cwd: &Path,
    found: &[Plugin],
    name: &str,
) -> Result<PluginKey, String> {
    // A record that cannot be read names nobody; what needs it says so itself.
    let mut known: BTreeSet<PluginKey> = v2::consent::load(data_dir)
        .unwrap_or_default()
        .into_keys()
        .collect();
    known.extend(load_state(data_dir).into_keys());
    let recorded = known.clone();
    let listed = found
        .iter()
        .find(|plugin| plugin.id == name)
        .map(Plugin::key);
    let main = main_checkout(cwd).map(|repo| PluginKey::new("repo", &repo, name));
    let ordered = [
        listed.clone().filter(|key| recorded.contains(key)),
        main.filter(|key| recorded.contains(key)),
        listed,
    ];
    if let Some(key) = ordered.into_iter().flatten().next() {
        return Ok(key);
    }
    known.extend(found.iter().map(Plugin::key));
    let short = |key: &PluginKey| match key.origin {
        Origin::Repo(_) => format!("repo:{}", key.id),
        _ => key.to_string(),
    };
    let matching: Vec<PluginKey> = known
        .into_iter()
        .filter(|key| key.id == name || short(key) == name || key.to_string() == name)
        .collect();
    match matching.as_slice() {
        [only] => Ok(only.clone()),
        [] => Err(format!("no plugin '{name}'")),
        several => {
            let names: Vec<String> = several.iter().map(PluginKey::to_string).collect();
            Err(format!(
                "more than one plugin is called '{name}': name one of {}",
                names.join(", ")
            ))
        }
    }
}
