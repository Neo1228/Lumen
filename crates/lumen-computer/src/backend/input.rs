//! Mouse and keyboard input.

use super::*;
use crate::guard;

impl Computer {
    #[cfg(target_os = "macos")]
    pub(super) fn mac_input(&self, action: &ComputerAction) -> Result<ComputerOutput, String> {
        use crate::mac;

        // A custom helper PATH means a test or a sandbox: never post to the real desktop.
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        guard::check_pointer(action, mac::windows)?;
        if types(action) {
            self.refuse_lumen_focus()?;
        }
        let text = match action {
            ComputerAction::MouseMove { x, y } => {
                mac::move_to(*x, *y)?;
                format!("moved pointer to {x:.0},{y:.0}")
            }
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => {
                mac::click(*x, *y, *button, *count, *modifiers)?;
                format!("clicked {x:.0},{y:.0}")
            }
            ComputerAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                modifiers,
            } => {
                let (from, to) = ((*from_x, *from_y), (*to_x, *to_y));
                mac::drag(from, to, *button, *modifiers, || self.stopped())?;
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}")
            }
            ComputerAction::Type { text } => {
                mac::type_text(None, text, |piece| {
                    if let Some(reason) = self.stopped() {
                        return Err(reason);
                    }
                    // Focus can move while a long text is typed.
                    if piece > 0 && piece % 5 == 0 {
                        self.ensure_target_front()?;
                        self.refuse_lumen_focus()?;
                    }
                    Ok(())
                })?;
                format!("typed {} characters", text.chars().count())
            }
            ComputerAction::Key { chord } => {
                if chord.key.chars().count() == 1 && !self.qwerty_layout() {
                    self.mac_layout_key(chord)?;
                } else {
                    mac::press(None, chord)?;
                }
                format!("pressed {}", chord.canonical())
            }
            ComputerAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                mac::scroll(*x, *y, *delta_x, *delta_y)?;
                format!("scrolled at {x:.0},{y:.0}")
            }
            ComputerAction::Screenshot { .. } | ComputerAction::Activate { .. } => {
                return unreachable_action();
            }
        };
        Ok(done(text, Vec::new()))
    }

    /// Whether key codes mean the letters printed on a US keyboard.
    #[cfg(target_os = "macos")]
    pub(super) fn qwerty_layout(&self) -> bool {
        let Some(defaults) = self.which("defaults") else {
            return true;
        };
        let args = [
            "read",
            "com.apple.HIToolbox",
            "AppleCurrentKeyboardLayoutInputSourceID",
        ]
        .map(str::to_owned);
        self.run(&defaults, &args, &[])
            .map_or(true, |out| is_qwerty(out.stdout.trim()))
    }

    /// Let System Events translate a character through the current layout.
    #[cfg(target_os = "macos")]
    pub(super) fn mac_layout_key(&self, chord: &KeyChord) -> Result<(), String> {
        let using: Vec<&str> = [
            (chord.modifiers.meta, "command down"),
            (chord.modifiers.control, "control down"),
            (chord.modifiers.alt, "option down"),
            (chord.modifiers.shift, "shift down"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
        let using = if using.is_empty() {
            String::new()
        } else {
            format!(" using {{{}}}", using.join(", "))
        };
        let script = format!(
            "on run argv\n  tell application \"System Events\" to keystroke (item 1 of argv){using}\nend run"
        );
        let osascript = self.program("osascript")?;
        let args = ["-e".to_owned(), script, chord.key.clone()];
        self.run(&osascript, &args, &[]).map(|_| ())
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn mac_input(&self, _action: &ComputerAction) -> Result<ComputerOutput, String> {
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        Err("macOS input is only available on macOS".to_owned())
    }

    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn desktop_input(&self, action: &ComputerAction) -> Result<ComputerOutput, String> {
        use crate::desktop;

        // A custom helper PATH means a test or a sandbox: never post to the real desktop.
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        guard::check_pointer(action, desktop::windows)?;
        if types(action) {
            self.refuse_lumen_focus()?;
        }
        let text = match action {
            ComputerAction::MouseMove { x, y } => {
                desktop::move_to(*x, *y)?;
                format!("moved pointer to {x:.0},{y:.0}")
            }
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => {
                desktop::click(*x, *y, *button, *count, *modifiers)?;
                format!("clicked {x:.0},{y:.0}")
            }
            ComputerAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                modifiers,
            } => {
                desktop::drag((*from_x, *from_y), (*to_x, *to_y), *button, *modifiers)?;
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}")
            }
            ComputerAction::Type { text } => {
                desktop::type_text(text, || {
                    if let Some(reason) = self.stopped() {
                        return Err(reason);
                    }
                    self.guard_target()?;
                    self.refuse_lumen_focus()
                })?;
                format!("typed {} characters", text.chars().count())
            }
            ComputerAction::Key { chord } => {
                desktop::press(chord)?;
                format!("pressed {}", chord.canonical())
            }
            ComputerAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                desktop::scroll(*x, *y, *delta_x, *delta_y)?;
                format!("scrolled at {x:.0},{y:.0}")
            }
            ComputerAction::Screenshot { .. } | ComputerAction::Activate { .. } => {
                return unreachable_action();
            }
        };
        Ok(done(text, Vec::new()))
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub(super) fn desktop_input(&self, _action: &ComputerAction) -> Result<ComputerOutput, String> {
        Err(format!(
            "{} input is only available on {}",
            self.os.label(),
            self.os.label()
        ))
    }

    /// Require the target application in front, except where the desktop cannot say which
    /// window has focus (most Wayland compositors).
    pub(super) fn guard_target(&self) -> Result<(), String> {
        let wayland = self.os == TargetOs::Linux
            && self.path.is_none()
            && lumen_common::proc::login_env::var_os("WAYLAND_DISPLAY").is_some();
        if wayland && self.front_app().is_err() {
            return Ok(());
        }
        self.ensure_target_front()
    }
}

/// Whether `action` sends keys.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn types(action: &ComputerAction) -> bool {
    matches!(
        action,
        ComputerAction::Type { .. } | ComputerAction::Key { .. }
    )
}

impl Computer {
    /// Keys go to the focused window: refuse them when it is Lumen's or unknown.
    #[cfg(target_os = "macos")]
    fn refuse_lumen_focus(&self) -> Result<(), String> {
        guard::check_focus(self.front_app().ok().map(|front| front.is_lumen()))
    }

    #[cfg(any(target_os = "linux", windows))]
    fn refuse_lumen_focus(&self) -> Result<(), String> {
        guard::check_focus(crate::desktop::focus_is_own())
    }
}
