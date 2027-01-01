//! Caps and localised text for what a plugin declares.

use super::*;

/// Catalog id suffix of a capability kind (`fs:read` -> `fs_read`).
pub(super) fn cap_key(kind: &str) -> String {
    kind.replace(':', "_")
}

pub(crate) fn cap_title(kind: &str) -> String {
    tr(&format!("plugins.cap.{}.title", cap_key(kind)))
}

pub(crate) fn cap_desc(kind: &str) -> String {
    tr(&format!("plugins.cap.{}.desc", cap_key(kind)))
}

/// What a plugin that judges tool calls may do, as a permission row: title and description.
pub(super) fn gate_row(
    manifest: &lumen_workspace::plugins::v2::manifest::ManifestV2,
) -> Option<(String, String)> {
    let on_error = manifest.judges_calls()?;
    let mut desc = tr("plugins.gate.desc");
    if on_error == lumen_workspace::plugins::v2::contrib::OnError::Deny {
        desc = format!("{desc} {}", tr("plugins.gate.deny"));
    }
    Some((tr("plugins.gate.title"), desc))
}

/// [`gate_row`] for the plugin's page.
pub(super) fn gate_detail(v2: &PluginV2) -> Option<DetailCapability> {
    gate_row(&v2.manifest).map(|(title, description)| DetailCapability {
        title,
        description,
        scope: String::new(),
        sensitive: true,
        granted: v2.consent.is_active(),
    })
}

pub(crate) fn profile_line(profile: lumen_workspace::plugins::v2::profile::Profile) -> String {
    tr(&format!("plugins.profile.{}", profile.name()))
}

/// `Commands: 3`, one per contribution point in use.
pub(super) fn contribution_labels(summary: &ConsentSummary) -> Vec<String> {
    summary
        .contributions
        .iter()
        .map(|(point, count)| {
            tr_args(
                &format!("plugins.point.{}", point.to_lowercase()),
                &[("n", Arg::Usize(*count))],
            )
        })
        .collect()
}

/// The "this runs a program" warning, worded for what the operating system can enforce here.
pub(super) fn command_warning() -> String {
    use lumen_workspace::plugins::v2::sandbox::{Mechanism, detect};
    let status = detect();
    let mechanism = match status.mechanism {
        Mechanism::SandboxExec => "macOS sandbox-exec",
        Mechanism::Bwrap => "bubblewrap",
        Mechanism::UnshareNet => "Linux unshare",
        Mechanism::None => return tr("plugins.warn.runs_program"),
    };
    tr_args(
        if status.level == "full" {
            "plugins.warn.runs_sandboxed"
        } else {
            "plugins.warn.runs_partial"
        },
        &[("mechanism", Arg::Str(mechanism))],
    )
}

/// The consent warnings of a plugin in the current language, most important first.
pub(super) fn localized_warnings(
    v2: &PluginV2,
    profile: lumen_workspace::plugins::v2::profile::Profile,
) -> Vec<String> {
    use lumen_workspace::plugins::v2::profile::Profile;
    let c = &v2.manifest.contributes;
    let mut out = Vec::new();
    if profile == Profile::Command {
        out.push(command_warning());
    }
    if !c.mcp_servers.is_empty() {
        out.push(tr_args(
            "a11y_i18n.plural.plugins.warn.mcp",
            &[("n", Arg::Usize(c.mcp_servers.len()))],
        ));
    }
    if !c.terminal_profiles.is_empty() || !c.agents.is_empty() {
        out.push(tr("plugins.warn.programs"));
    }
    if !c.skills.is_empty() {
        out.push(tr("plugins.warn.skills"));
    }
    if !c.keybindings.is_empty() {
        out.push(tr_args(
            "a11y_i18n.plural.plugins.warn.keybindings",
            &[("n", Arg::Usize(c.keybindings.len()))],
        ));
    }
    out
}
