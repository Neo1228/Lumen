//! Per-agent key encodings.
//!
//! Some agent TUIs read a modified key in a form a plain terminal does not send: Shift+Enter as
//! a newline, Ctrl+Enter as CSI-u, Ctrl+Delete as `ESC d`, Cmd+Arrow as Ctrl+A / Ctrl+E. The
//! catalog says which agent needs which; this module turns that into bytes. Pure functions over
//! the program's [`InputModes`], so they are tested without a terminal.

use super::input::{InputModes, Key, Mods, NamedKey, encode_key};

/// Kitty `Shift+Enter`.
const SHIFT_ENTER_CSI_U: &[u8] = b"\x1b[13;2u";
/// Kitty `Ctrl+Enter`.
const CTRL_ENTER_CSI_U: &[u8] = b"\x1b[13;5u";
/// `Alt+Enter` (the portable "insert a newline" chord of line editors).
const ALT_ENTER: &[u8] = b"\x1b\r";

/// The key encodings one agent needs. Mirrors the catalog's quirk record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentKeys {
    /// The agent is running: Shift+Enter inserts a newline instead of submitting.
    pub agent: bool,
    pub ctrl_enter_csi_u: bool,
    pub ctrl_delete_esc_d: bool,
    pub cmd_arrow_ctrl_a_e: bool,
    pub windows_shift_enter_csi_u: bool,
}

/// Where the program's pseudo terminal lives, which changes a few encodings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyHost {
    pub windows: bool,
}

impl AgentKeys {
    pub const NONE: Self = Self {
        agent: false,
        ctrl_enter_csi_u: false,
        ctrl_delete_esc_d: false,
        cmd_arrow_ctrl_a_e: false,
        windows_shift_enter_csi_u: false,
    };

    /// Bytes for `named` with `mods`, or `None` to use the ordinary encoding.
    #[must_use]
    pub fn encode(
        &self,
        named: NamedKey,
        mods: Mods,
        modes: &InputModes,
        host: KeyHost,
    ) -> Option<Vec<u8>> {
        if !self.agent {
            return None;
        }
        match named {
            NamedKey::Enter if mods.shift && !mods.alt && !mods.ctrl => {
                Some(if modes.kitty_active() || self.windows_csi_u(host) {
                    SHIFT_ENTER_CSI_U.to_vec()
                } else {
                    ALT_ENTER.to_vec()
                })
            }
            NamedKey::Enter if mods.ctrl && !mods.alt && !mods.shift => {
                if modes.kitty_active() || self.ctrl_enter_csi_u {
                    Some(CTRL_ENTER_CSI_U.to_vec())
                } else {
                    Some(encode_key(Key::Named(NamedKey::Enter), Mods::NONE, modes))
                }
            }
            NamedKey::Delete
                if mods.ctrl
                    && !mods.alt
                    && !mods.shift
                    && self.ctrl_delete_esc_d
                    && !host.windows
                    && !modes.alt_screen =>
            {
                Some(b"\x1bd".to_vec())
            }
            _ => None,
        }
    }

    /// Cmd+Left / Cmd+Right (macOS line start / end) for an agent under kitty flags. `None` when
    /// the agent has no quirk or kitty is off (the shell-style `^A` / `^E` apply there).
    #[must_use]
    pub fn cmd_arrow(&self, left: bool, modes: &InputModes) -> Option<Vec<u8>> {
        if !self.agent || !modes.kitty_active() {
            return None;
        }
        Some(if self.cmd_arrow_ctrl_a_e {
            vec![if left { 0x01 } else { 0x05 }]
        } else if left {
            b"\x1b[H".to_vec()
        } else {
            b"\x1b[F".to_vec()
        })
    }

    fn windows_csi_u(&self, host: KeyHost) -> bool {
        host.windows && self.windows_shift_enter_csi_u
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: Mods = Mods {
        shift: true,
        alt: false,
        ctrl: false,
    };
    const CTRL: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: true,
    };

    fn agent() -> AgentKeys {
        AgentKeys {
            agent: true,
            ..AgentKeys::NONE
        }
    }

    #[test]
    fn plain_shell_keeps_default_encoding() {
        let none = AgentKeys::NONE;
        assert_eq!(
            none.encode(
                NamedKey::Enter,
                SHIFT,
                &InputModes::default(),
                KeyHost::default()
            ),
            None
        );
    }

    #[test]
    fn shift_enter_is_alt_enter_without_kitty() {
        let got = agent().encode(
            NamedKey::Enter,
            SHIFT,
            &InputModes::default(),
            KeyHost::default(),
        );
        assert_eq!(got.as_deref(), Some(ALT_ENTER));
    }

    #[test]
    fn shift_enter_is_csi_u_under_kitty_or_windows_quirk() {
        let kitty = InputModes {
            kitty_disambiguate: true,
            ..InputModes::default()
        };
        let got = agent().encode(NamedKey::Enter, SHIFT, &kitty, KeyHost::default());
        assert_eq!(got.as_deref(), Some(SHIFT_ENTER_CSI_U));
        let win = AgentKeys {
            windows_shift_enter_csi_u: true,
            ..agent()
        };
        let got = win.encode(
            NamedKey::Enter,
            SHIFT,
            &InputModes::default(),
            KeyHost { windows: true },
        );
        assert_eq!(got.as_deref(), Some(SHIFT_ENTER_CSI_U));
        let got = win.encode(
            NamedKey::Enter,
            SHIFT,
            &InputModes::default(),
            KeyHost::default(),
        );
        assert_eq!(got.as_deref(), Some(ALT_ENTER));
    }

    #[test]
    fn ctrl_enter_needs_the_quirk_without_kitty() {
        let modes = InputModes::default();
        let got = agent().encode(NamedKey::Enter, CTRL, &modes, KeyHost::default());
        assert_eq!(got.as_deref(), Some(&b"\r"[..]));
        let quirk = AgentKeys {
            ctrl_enter_csi_u: true,
            ..agent()
        };
        let got = quirk.encode(NamedKey::Enter, CTRL, &modes, KeyHost::default());
        assert_eq!(got.as_deref(), Some(CTRL_ENTER_CSI_U));
    }

    #[test]
    fn ctrl_delete_is_esc_d_only_off_the_alternate_screen_and_windows() {
        let quirk = AgentKeys {
            ctrl_delete_esc_d: true,
            ..agent()
        };
        let modes = InputModes::default();
        let got = quirk.encode(NamedKey::Delete, CTRL, &modes, KeyHost::default());
        assert_eq!(got.as_deref(), Some(&b"\x1bd"[..]));
        let alt = InputModes {
            alt_screen: true,
            ..modes
        };
        assert_eq!(
            quirk.encode(NamedKey::Delete, CTRL, &alt, KeyHost::default()),
            None
        );
        assert_eq!(
            quirk.encode(NamedKey::Delete, CTRL, &modes, KeyHost { windows: true }),
            None
        );
    }

    #[test]
    fn cmd_arrow_follows_kitty_and_the_quirk() {
        let kitty = InputModes {
            kitty_disambiguate: true,
            ..InputModes::default()
        };
        assert_eq!(
            agent().cmd_arrow(true, &kitty).as_deref(),
            Some(&b"\x1b[H"[..])
        );
        assert_eq!(
            agent().cmd_arrow(false, &kitty).as_deref(),
            Some(&b"\x1b[F"[..])
        );
        let quirk = AgentKeys {
            cmd_arrow_ctrl_a_e: true,
            ..agent()
        };
        assert_eq!(quirk.cmd_arrow(true, &kitty).as_deref(), Some(&b"\x01"[..]));
        assert_eq!(
            quirk.cmd_arrow(false, &kitty).as_deref(),
            Some(&b"\x05"[..])
        );
        assert_eq!(quirk.cmd_arrow(true, &InputModes::default()), None);
    }
}
