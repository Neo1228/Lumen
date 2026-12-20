//! Execution profiles: the most authority a plugin asks for, least first. A manifest declares one
//! and validation rejects every contribution that needs more.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Profile {
    /// Themes and language packs: plain data, nothing runs.
    Data,
    /// Commands that run slash commands, keybindings, terminal profiles, quick commands, agent
    /// catalog entries, settings, static panels and pages, status bar items, skills, context-menu
    /// items. Declared data only.
    Declarative,
    /// Declarative, plus MCP servers Lumen offers to agents (a program the agent runs).
    Mcp,
    /// A child process speaking JSON-RPC over stdio: host API, events, hooks, live UI.
    Command,
}

pub const ALL_PROFILES: [Profile; 4] = [
    Profile::Data,
    Profile::Declarative,
    Profile::Mcp,
    Profile::Command,
];

impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Declarative => "declarative",
            Self::Mcp => "mcp",
            Self::Command => "command",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        ALL_PROFILES
            .into_iter()
            .find(|profile| profile.name() == name)
    }

    /// One line for the consent dialog and the plugin list.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Data => "Data only: themes and translations. Nothing runs.",
            Self::Declarative => {
                "Declarative: commands, shortcuts, panels and settings described as data. Nothing runs by itself."
            }
            Self::Mcp => "MCP: declares tool servers that agents may start.",
            Self::Command => {
                "Command: runs a program on your computer and talks to Lumen through the host API."
            }
        }
    }

    /// True when the plugin runs code of its own (its `main` or an MCP server).
    pub fn runs_code(self) -> bool {
        self >= Self::Mcp
    }
}

/// Every contribution point and the least profile that may use it.
pub const POINT_PROFILES: [(&str, Profile); 17] = [
    ("themes", Profile::Data),
    ("terminalThemes", Profile::Data),
    ("languagePacks", Profile::Data),
    ("commands", Profile::Declarative),
    ("keybindings", Profile::Declarative),
    ("terminalProfiles", Profile::Declarative),
    ("quickCommands", Profile::Declarative),
    ("agents", Profile::Declarative),
    ("settings", Profile::Declarative),
    ("panels", Profile::Declarative),
    ("pages", Profile::Declarative),
    ("statusBarItems", Profile::Declarative),
    ("skills", Profile::Declarative),
    ("contextMenus", Profile::Declarative),
    ("mcpServers", Profile::Mcp),
    ("hooks", Profile::Command),
    ("events", Profile::Command),
];

pub fn point_profile(point: &str) -> Option<Profile> {
    POINT_PROFILES
        .iter()
        .find(|(name, _)| *name == point)
        .map(|(_, profile)| *profile)
}

/// Points reserved for a later format: they must be empty.
pub const RESERVED_POINTS: [&str; 3] = ["taskSources", "connections", "sidebarCards"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_ordered_and_named() {
        assert!(
            Profile::Data < Profile::Declarative
                && Profile::Declarative < Profile::Mcp
                && Profile::Mcp < Profile::Command
        );
        for profile in ALL_PROFILES {
            assert_eq!(Profile::parse(profile.name()), Some(profile));
        }
        assert!(Profile::parse("trusted-worker").is_none());
        assert!(!Profile::Declarative.runs_code() && Profile::Mcp.runs_code());
    }

    #[test]
    fn seventeen_points() {
        assert_eq!(POINT_PROFILES.len(), 17);
        assert_eq!(point_profile("hooks"), Some(Profile::Command));
        assert_eq!(point_profile("nope"), None);
    }
}
