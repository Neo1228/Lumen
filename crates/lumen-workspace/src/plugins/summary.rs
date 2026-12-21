//! Human-readable `/plugin` listing.

use super::Plugin;
use std::fmt::Write as _;

/// Human-readable summary for the `/plugin` command.
pub fn summary(plugins: &[Plugin]) -> String {
    if plugins.is_empty() {
        return "No plugins discovered.".to_string();
    }
    let active = plugins.iter().filter(|plugin| plugin.is_active()).count();
    let mut out = format!("Plugins ({} discovered, {} active):", plugins.len(), active);
    for plugin in plugins {
        let trust = if plugin.trusted {
            "trusted"
        } else {
            "untrusted"
        };
        let enabled = if plugin.enabled {
            "enabled"
        } else {
            "disabled"
        };
        let _ = write!(
            out,
            "\n- {} [{}] {}{} ({}, {})",
            plugin.id,
            plugin.source,
            plugin.manifest.name,
            format_version(&plugin.manifest.version),
            trust,
            enabled
        );
        if !plugin.manifest.description.is_empty() {
            let _ = write!(out, ": {}", plugin.manifest.description);
        }
        let hooks = plugin
            .manifest
            .hooks
            .iter()
            .map(|(_, list)| list.len())
            .sum::<usize>();
        let _ = write!(
            out,
            "\n  commands: {}, hooks: {}, mcp: {}",
            plugin.manifest.commands.len(),
            hooks,
            plugin.manifest.mcp.len()
        );
        if !plugin.manifest.permissions.is_empty() {
            let _ = write!(
                out,
                "\n  permissions: {}",
                plugin.manifest.permissions.join(", ")
            );
        }
    }
    out
}

fn format_version(version: &str) -> String {
    if version.is_empty() {
        String::new()
    } else {
        format!(" v{version}")
    }
}
