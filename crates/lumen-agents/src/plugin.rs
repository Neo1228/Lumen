//! Agents contributed by plugins, merged into the catalog next to the built-in launch modes.
//!
//! A plugin declares a program, arguments and environment; this module turns each entry into an
//! [`AgentSpec`] with the same data the built-ins use, so detection, launch planning and the
//! catalog UI treat it alike. Specs live for the whole process (the type wants `'static`); the same
//! entry is never leaked twice, so the memory held is bounded by the distinct entries ever loaded.

use crate::catalog::{AGENTS, BASE};
use crate::spec::{AgentSpec, PromptInjection};
use std::sync::{LazyLock, Mutex, PoisonError};

/// One agent a plugin contributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginAgent {
    /// The contributing plugin's id.
    pub owner: String,
    /// The entry id inside the plugin.
    pub id: String,
    pub name: String,
    /// Program to run: an absolute path or a name looked up on `PATH`.
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl PluginAgent {
    /// The catalog id: `plugin/<owner>/<id>`. Cannot clash with a built-in id.
    #[must_use]
    pub fn catalog_id(&self) -> String {
        format!("plugin/{}/{}", self.owner, self.id)
    }
}

struct Registered {
    /// Who registered it (one per application state), so two states never replace each other's set.
    holder: String,
    entry: PluginAgent,
    spec: &'static AgentSpec,
}

static REGISTRY: LazyLock<Mutex<Vec<Registered>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// Every spec ever built, so an unchanged entry reuses its allocation.
static BUILT: LazyLock<Mutex<Vec<(PluginAgent, &'static AgentSpec)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn build(entry: &PluginAgent) -> &'static AgentSpec {
    let mut built = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, spec)) = built.iter().find(|(known, _)| known == entry) {
        return spec;
    }
    let mut launch: Vec<&'static str> = vec![leak(entry.program.clone())];
    launch.extend(entry.args.iter().map(|arg| leak(arg.clone())));
    let env: Vec<(&'static str, &'static str)> = entry
        .env
        .iter()
        .map(|(key, value)| (leak(key.clone()), leak(value.clone())))
        .collect();
    let spec: &'static AgentSpec = Box::leak(Box::new(AgentSpec {
        id: leak(entry.catalog_id()),
        label: leak(entry.name.clone()),
        detect: Box::leak(vec![leak(entry.program.clone())].into_boxed_slice()),
        launch: Box::leak(launch.into_boxed_slice()),
        expected_process: leak(
            std::path::Path::new(&entry.program)
                .file_name()
                .map_or_else(
                    || entry.program.clone(),
                    |n| n.to_string_lossy().into_owned(),
                ),
        ),
        injection: PromptInjection::Argv,
        env: Box::leak(env.into_boxed_slice()),
        icon: "prompt",
        ..BASE
    }));
    built.push((entry.clone(), spec));
    spec
}

/// Replace the set of plugin agents `holder` registered. Returns true when it changed.
pub fn set_plugin_agents(holder: &str, entries: &[PluginAgent]) -> bool {
    let next: Vec<(PluginAgent, &'static AgentSpec)> = entries
        .iter()
        .map(|entry| (entry.clone(), build(entry)))
        .collect();
    let mut registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    let same = {
        let old: Vec<&PluginAgent> = registry
            .iter()
            .filter(|row| row.holder == holder)
            .map(|row| &row.entry)
            .collect();
        old.len() == next.len() && old.iter().zip(&next).all(|(old, (new, _))| *old == new)
    };
    if !same {
        registry.retain(|row| row.holder != holder);
        registry.extend(next.into_iter().map(|(entry, spec)| Registered {
            holder: holder.to_owned(),
            entry,
            spec,
        }));
    }
    !same
}

/// Every registered plugin spec, in registration order.
#[must_use]
pub fn plugin_specs() -> Vec<&'static AgentSpec> {
    REGISTRY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|row| row.spec)
        .collect()
}

/// The specs `holder` registered.
#[must_use]
pub fn plugin_specs_of(holder: &str) -> Vec<&'static AgentSpec> {
    REGISTRY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|row| row.holder == holder)
        .map(|row| row.spec)
        .collect()
}

/// Whether `spec` came from a plugin; the owner plugin id and entry id when so.
#[must_use]
pub fn plugin_origin(id: &str) -> Option<(String, String)> {
    let rest = id.strip_prefix("plugin/")?;
    let (owner, entry) = rest.split_once('/')?;
    Some((owner.to_owned(), entry.to_owned()))
}

/// Built-in specs first, then plugin specs.
#[must_use]
pub fn all_specs() -> Vec<&'static AgentSpec> {
    AGENTS.iter().chain(plugin_specs()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, program: &str) -> PluginAgent {
        PluginAgent {
            owner: "acme".into(),
            id: id.into(),
            name: "Acme".into(),
            program: program.into(),
            args: vec!["--auto".into()],
            env: vec![("A".into(), "b".into())],
        }
    }

    #[test]
    fn registers_resolves_and_deduplicates() {
        let entry = agent("x", "/opt/acme/bin/acme");
        assert!(set_plugin_agents("t", std::slice::from_ref(&entry)));
        assert!(!set_plugin_agents("t", std::slice::from_ref(&entry)));
        let spec = crate::spec("plugin/acme/x");
        assert_eq!(spec.map(|s| s.label), Some("Acme"));
        let Some(spec) = spec else { return };
        assert_eq!(spec.launch, &["/opt/acme/bin/acme", "--auto"]);
        assert_eq!(spec.env, &[("A", "b")]);
        let first = all_specs().len();
        assert!(first > AGENTS.len());
        assert_eq!(
            plugin_origin("plugin/acme/x"),
            Some(("acme".into(), "x".into()))
        );
        assert!(plugin_origin("claude").is_none());
        assert!(set_plugin_agents("t", &[]));
        assert!(crate::spec("plugin/acme/x").is_none());
        // Re-adding reuses the same allocation.
        set_plugin_agents("t", &[entry]);
        let again = crate::spec("plugin/acme/x");
        assert!(again.is_some_and(|a| std::ptr::eq(a, spec)));
        set_plugin_agents("t", &[]);
    }
}
