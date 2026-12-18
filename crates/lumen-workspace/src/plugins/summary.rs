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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::discover::discover;
    use crate::plugins::test_support::{test_dir, write_manifest};
    use std::fs;

    #[test]
    fn summary_lists_plugins_and_state() {
        let root = test_dir("summary");
        let cwd = root.join("repo");
        let data = root.join("data");
        assert_eq!(summary(&[]), "No plugins discovered.");
        write_manifest(
            &cwd.join(".lumen").join("plugins"),
            "alpha",
            r#"{
                "name": "Alpha",
                "version": "1.2.3",
                "description": "Does things",
                "commands": [{"alias": "a", "command": "do-a"}],
                "hooks": {"on_turn_complete": ["h1", "h2"]},
                "mcp": [{"name": "s", "command": "c"}],
                "permissions": ["commands", "hooks", "mcp"]
            }"#,
        );
        let plugins = discover(&cwd, &data);
        let text = summary(&plugins);
        assert!(text.contains("alpha"));
        assert!(text.contains("Alpha"));
        assert!(text.contains("v1.2.3"));
        assert!(text.contains("repo"));
        assert!(text.contains("untrusted"));
        assert!(text.contains("enabled"));
        assert!(text.contains("commands: 1"));
        assert!(text.contains("hooks: 2"));
        assert!(text.contains("mcp: 1"));
        assert!(text.contains("Does things"));
        let mut trusted = plugins.clone();
        for plugin in &mut trusted {
            plugin.trusted = true;
            plugin.enabled = false;
        }
        let text = summary(&trusted);
        assert!(text.contains("trusted"));
        assert!(text.contains("disabled"));
        let _ = fs::remove_dir_all(&root);
    }
}
