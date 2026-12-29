//! TerminalBrowser: this owner's own modules and state in `lumen-state`.
//!
//! Only the TerminalBrowser owner edits this file and the `terminal_browser_parts/` directory. Declare new modules with
//! `mod name;` (the file is `terminal_browser_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::terminal_browser_parts::Item`.
//! New `State` fields go into `Ext`, reached as `state.parts.terminal_browser`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {
    pub(crate) ports: crate::workspaces::port_forward::PortsExt,
    /// Key of the focused element, for fields that draw a focus ring.
    focus: Option<String>,
    pub(crate) ssh_form: Option<crate::remote_hosts::ssh_dialog::SshForm>,
    pub(crate) quick: crate::settings::quick_commands::QuickExt,
    pub(crate) browser: crate::browser::suggest::BrowserExt,
}

impl Ext {
    /// Scenes: pretend `key` has keyboard focus.
    pub(crate) fn focus_for_scene(&mut self, key: &str) {
        self.focus = Some(key.to_owned());
    }
}

impl crate::State {
    pub(crate) fn tb_focus_changed(&mut self, key: Option<&str>) {
        self.parts.terminal_browser.focus = key.map(str::to_owned);
        self.browser_suggest_focus(key);
    }

    /// Whether the element `key` has keyboard focus.
    #[must_use]
    pub fn tb_focused(&self, key: &str) -> bool {
        self.parts.terminal_browser.focus.as_deref() == Some(key)
    }
}
