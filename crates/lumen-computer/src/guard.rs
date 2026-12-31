//! No input reaches Lumen: an agent that could click or type in it would answer
//! its own approval requests. Checked when the input is sent, against the
//! windows as they are then, and refused when the system cannot say.

use crate::action::ComputerAction;
use crate::mask::Listed;

const OWN: &str = "refused: that is Lumen's own window. Lumen holds the approvals and settings \
                   that control you, so only the person at the computer may use it";
const UNKNOWN: &str = "refused: this desktop does not say which window would receive the input, \
                       so Lumen cannot rule out its own approvals. Ask the person to do this step";

/// The points a pointer action presses or scrolls at, in screen units.
fn points(action: &ComputerAction) -> Vec<(f64, f64)> {
    match *action {
        ComputerAction::Click { x, y, .. } | ComputerAction::Scroll { x, y, .. } => vec![(x, y)],
        ComputerAction::Drag {
            from_x,
            from_y,
            to_x,
            to_y,
            ..
        } => vec![(from_x, from_y), (to_x, to_y)],
        _ => Vec::new(),
    }
}

/// Whether the window that takes the pointer at `(x, y)` is Lumen's, given
/// `windows` front to back. See-through system layers are passed over.
fn own_at(windows: &[Listed], (x, y): (f64, f64)) -> bool {
    windows
        .iter()
        .filter(|w| w.own || w.occludes)
        .find(|w| x >= w.x && y >= w.y && x < w.x + w.width && y < w.y + w.height)
        .is_some_and(|w| w.own)
}

/// Refuse a pointer action that would land on Lumen. `windows` is asked only
/// for actions that have a point, and `None` or nothing means unknown.
pub(crate) fn check_pointer(
    action: &ComputerAction,
    windows: impl FnOnce() -> Option<Vec<Listed>>,
) -> Result<(), String> {
    let points = points(action);
    if points.is_empty() {
        return Ok(());
    }
    let windows = windows()
        .filter(|windows| !windows.is_empty())
        .ok_or(UNKNOWN)?;
    if points.into_iter().any(|point| own_at(&windows, point)) {
        return Err(OWN.to_owned());
    }
    Ok(())
}

/// Refuse keys unless the keyboard focus is known to be outside Lumen. `focused`
/// is whether the focused window is Lumen's, `None` when unknown.
pub(crate) fn check_focus(focused: Option<bool>) -> Result<(), String> {
    match focused {
        Some(false) => Ok(()),
        Some(true) => Err(OWN.to_owned()),
        None => Err(UNKNOWN.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Button, Modifiers};

    fn window(x: f64, y: f64, width: f64, height: f64, own: bool, occludes: bool) -> Listed {
        Listed {
            x,
            y,
            width,
            height,
            own,
            occludes,
        }
    }

    fn click(x: f64, y: f64) -> ComputerAction {
        ComputerAction::Click {
            x,
            y,
            button: Button::Left,
            count: 1,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn pointer_input_to_a_showing_part_of_lumen_is_refused() {
        // Front to back: a see-through system layer, our dialog, another app
        // covering the left half of our main window.
        let windows = [
            window(0.0, 0.0, 400.0, 400.0, false, false),
            window(300.0, 300.0, 50.0, 50.0, true, true),
            window(0.0, 0.0, 100.0, 400.0, false, true),
            window(0.0, 0.0, 200.0, 200.0, true, true),
            window(0.0, 0.0, 400.0, 400.0, false, true),
        ];
        let check = |action: &ComputerAction| check_pointer(action, || Some(windows.to_vec()));
        assert!(check(&click(50.0, 50.0)).is_ok(), "covered part");
        assert!(check(&click(150.0, 50.0)).is_err(), "showing part");
        assert!(check(&click(310.0, 310.0)).is_err(), "our dialog in front");
        assert!(check(&click(250.0, 50.0)).is_ok(), "another app");
        let drag = |from_x, to_x| ComputerAction::Drag {
            from_x,
            from_y: 50.0,
            to_x,
            to_y: 50.0,
            button: Button::Left,
            modifiers: Modifiers::NONE,
        };
        assert!(check(&drag(150.0, 250.0)).is_err(), "start");
        assert!(check(&drag(250.0, 150.0)).is_err(), "end");
        assert!(check(&drag(250.0, 50.0)).is_ok());
        let scroll = ComputerAction::Scroll {
            x: 150.0,
            y: 50.0,
            delta_x: 0,
            delta_y: 1,
        };
        assert!(check(&scroll).is_err());
    }

    #[test]
    fn what_cannot_be_told_is_refused() {
        assert!(check_pointer(&click(1.0, 1.0), || None).is_err());
        assert!(check_pointer(&click(1.0, 1.0), || Some(Vec::new())).is_err());
        let moved = ComputerAction::MouseMove { x: 1.0, y: 1.0 };
        assert!(check_pointer(&moved, || None).is_ok());
        assert!(check_focus(None).is_err());
        assert!(check_focus(Some(true)).is_err());
        assert!(check_focus(Some(false)).is_ok());
    }
}
