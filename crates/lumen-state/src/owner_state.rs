//! The per-owner state fields: `State.parts.<owner>` holds what each owner adds to `State`
//! without editing the giant `State` struct. The struct itself is shared and never changes.

#[derive(Debug, Default)]
#[allow(dead_code, reason = "read once an owner adds a field to its `Ext`")]
pub(crate) struct OwnerStates {
    pub(crate) sidebar_home: crate::sidebar_home_parts::Ext,
    pub(crate) chat_agents: crate::chat_agents_parts::Ext,
    pub(crate) settings_a: crate::settings_a_parts::Ext,
    pub(crate) settings_b: crate::settings_b_parts::Ext,
    pub(crate) editor_files: crate::editor_files_parts::Ext,
    pub(crate) git: crate::git_parts::Ext,
    pub(crate) terminal_browser: crate::terminal_browser_parts::Ext,
    pub(crate) platform_cli: crate::platform_cli_parts::Ext,
    pub(crate) a11y_i18n: crate::a11y_i18n_parts::Ext,
    pub(crate) pixel: crate::pixel_parts::Ext,
    pub(crate) motion: crate::motion_parts::Ext,
    pub(crate) fixup: crate::fixup_parts::Ext,
}
