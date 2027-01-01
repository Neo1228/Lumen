//! Format-2 plugins as the rest of the workspace sees them: loaded state, active contribution
//! lookups, the legacy view (so aliases and MCP servers reach existing code) and the text the
//! consent dialog shows.

use super::caps::{Capability, CapabilityKind};
use super::consent::{ConsentState, Stale};
use super::contrib::Contributes;
use super::lock::Provenance;
use super::manifest::{Format, ManifestV2};
use super::profile::Profile;
use crate::plugins::{Plugin, PluginCommand, PluginManifest};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct PluginV2 {
    pub manifest: Arc<ManifestV2>,
    pub dir: PathBuf,
    pub format: Format,
    pub consent: ConsentState,
    /// Which of its files are programs, as a hash.
    pub programs: String,
    /// How far the system confined plugins when the user allowed this one; `None` when that was
    /// not kept.
    pub sandbox: Option<String>,
    pub provenance: Option<Provenance>,
}

impl PluginV2 {
    /// What the person has to know when `now`, the level of the sandbox, is below the one the
    /// plugin was allowed with.
    pub(crate) fn weaker_sandbox(&self, now: &str) -> Option<String> {
        let rank = |level: &str| ["none", "partial", "full"].iter().position(|l| *l == level);
        let allowed = self.sandbox.as_deref()?;
        (rank(now)? < rank(allowed)?).then(|| {
            format!(
                "it was allowed with the level \"{allowed}\" and runs with \"{now}\". {}",
                super::sandbox::detect().summary
            )
        })
    }

    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    /// Capabilities the user granted (empty before consent).
    pub fn granted(&self) -> Vec<Capability> {
        match &self.consent {
            ConsentState::Granted(granted) => granted.clone(),
            _ => Vec::new(),
        }
    }

    /// Absolute path of a manifest-relative file.
    pub fn path(&self, relative: &str) -> PathBuf {
        self.dir.join(relative)
    }
}

/// One contributed item with the plugin it came from.
#[derive(Debug)]
pub struct Entry<'a, T> {
    pub plugin: &'a PluginV2,
    pub item: &'a T,
}

/// Format-2 plugins that are enabled and consented (or data-only).
pub fn active(plugins: &[Plugin]) -> Vec<&PluginV2> {
    plugins
        .iter()
        .filter(|plugin| plugin.enabled)
        .filter_map(|plugin| plugin.v2.as_deref())
        .filter(|v2| v2.consent.is_active())
        .collect()
}

/// Items of one contribution point across active plugins, in discovery order.
pub fn entries<'a, T>(
    plugins: &'a [Plugin],
    pick: impl Fn(&'a Contributes) -> &'a [T],
) -> Vec<Entry<'a, T>> {
    active(plugins)
        .into_iter()
        .flat_map(|plugin| {
            pick(&plugin.manifest.contributes)
                .iter()
                .map(move |item| Entry { plugin, item })
        })
        .collect()
}

/// The legacy view of a v2 manifest: slash aliases for commands whose action is a slash command.
/// Hooks and MCP servers are not mirrored; v2 delivers hooks to the plugin process and lists its
/// own MCP servers through [`super::super::resolve::mcp_servers`].
pub(crate) fn legacy_manifest(manifest: &ManifestV2) -> PluginManifest {
    let commands = manifest
        .contributes
        .commands
        .iter()
        .filter_map(|command| match (&command.slash, &command.action) {
            (Some(alias), Some(super::contrib::Action::Slash(line))) => Some(PluginCommand {
                alias: alias.clone(),
                command: line.clone(),
                description: command.title.clone(),
            }),
            _ => None,
        })
        .collect();
    PluginManifest {
        name: manifest.name.clone(),
        version: manifest.version.to_string(),
        description: manifest.description.clone(),
        commands,
        hooks: Vec::new(),
        mcp: Vec::new(),
        permissions: manifest
            .capabilities
            .iter()
            .map(|capability| capability.kind.name().to_owned())
            .collect(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityRow {
    pub canonical: String,
    pub kind: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub scope: String,
    pub sensitive: bool,
    pub granted: bool,
}

/// Everything the consent dialog shows about a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentSummary {
    pub profile: Profile,
    pub profile_line: &'static str,
    pub capabilities: Vec<CapabilityRow>,
    /// `("commands", 3)` for every contribution point in use.
    pub contributions: Vec<(&'static str, usize)>,
    /// Plain-language warnings the dialog shows above the buttons.
    pub warnings: Vec<String>,
    pub stale: Option<Stale>,
}

/// The ability to judge tool calls, for the command line; the app says it in the user's language.
const STOPS_CALLS: &str = "Can stop tool calls: it sees every call an agent makes, with its arguments, before the call runs, and can refuse it.";

pub fn summarize(plugin: &PluginV2) -> ConsentSummary {
    let manifest = &plugin.manifest;
    let granted = plugin.granted();
    let capabilities = manifest
        .capabilities
        .iter()
        .map(|capability| CapabilityRow {
            canonical: capability.canonical(),
            kind: capability.kind.name(),
            title: capability.kind.title(),
            description: capability.kind.description(),
            scope: capability.scope_text(),
            sensitive: capability.kind.is_sensitive(),
            granted: granted.iter().any(|g| g == capability),
        })
        .collect();
    let c = &manifest.contributes;
    let mut warnings = Vec::new();
    if manifest.judges_calls().is_some() {
        warnings.push(STOPS_CALLS.to_owned());
    }
    if manifest.profile == Profile::Command {
        warnings.push("This plugin runs a program on your computer with your user's permissions. The permissions above limit what it can ask Lumen to do, not what the program itself can do.".to_owned());
    }
    if !c.mcp_servers.is_empty() {
        warnings.push(format!(
            "Declares {} MCP server(s) that agents may start.",
            c.mcp_servers.len()
        ));
    }
    if !c.terminal_profiles.is_empty() || !c.agents.is_empty() {
        warnings.push(
            "Adds terminal profiles or agents that start programs when you pick them.".to_owned(),
        );
    }
    if !c.skills.is_empty() {
        warnings.push("Adds skills: instructions that agents follow.".to_owned());
    }
    if !c.keybindings.is_empty() {
        warnings.push(format!(
            "Binds {} keyboard shortcut(s).",
            c.keybindings.len()
        ));
    }
    let stale = match &plugin.consent {
        ConsentState::Stale(why) => Some(*why),
        _ => None,
    };
    ConsentSummary {
        profile: manifest.profile,
        profile_line: manifest.profile.summary(),
        capabilities,
        contributions: c
            .counts()
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .collect(),
        warnings,
        stale,
    }
}

/// A capability kind the plugin holds a grant for (convenience for the UI).
pub fn holds(plugin: &PluginV2, kind: CapabilityKind) -> bool {
    plugin
        .granted()
        .iter()
        .any(|capability| capability.kind == kind)
}

/// Build the legacy [`Plugin`] row for a loaded v2 plugin.
pub fn into_plugin(
    v2: PluginV2,
    id: &str,
    source: &str,
    content_hash: String,
    enabled: bool,
) -> Plugin {
    Plugin {
        id: id.to_owned(),
        manifest: legacy_manifest(&v2.manifest),
        dir: v2.dir.clone(),
        trusted: v2.consent.is_active(),
        enabled,
        source: source.to_owned(),
        manifest_hash: content_hash,
        changed: matches!(v2.consent, ConsentState::Stale(_)),
        v2: Some(Arc::new(v2)),
    }
}
