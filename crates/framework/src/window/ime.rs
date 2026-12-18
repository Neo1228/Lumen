//! IME event translation.

use crate::KeyInput;
use lumen_input::ImeEvent;
use winit::event::Ime;

/// Translate a winit IME event into app key inputs, tracking whether a
/// preedit string is currently shown.
///
/// - `Preedit` replaces the composition (empty clears it).
/// - `Commit` inserts text; an empty commit is dropped.
/// - `Disabled` clears any composition left on screen.
/// - `Enabled` carries no input.
pub(super) fn ime_inputs(event: Ime, preedit_active: &mut bool) -> Option<KeyInput> {
    match event {
        Ime::Enabled => None,
        Ime::Preedit(text, _) => {
            *preedit_active = !text.is_empty();
            Some(KeyInput::Preedit(text))
        }
        Ime::Commit(text) => {
            *preedit_active = false;
            (!text.is_empty()).then_some(KeyInput::Text(text))
        }
        Ime::Disabled => {
            // Always clear: an app that never saw a preedit ignores it, one
            // that did must not keep the composition after the IME goes away.
            *preedit_active = false;
            Some(KeyInput::Preedit(String::new()))
        }
    }
}

/// Input that clears a composition when the window loses focus (the OS
/// cancels the IME session without a final `Preedit("")` on some platforms).
pub(super) fn focus_lost_preedit_clear(preedit_active: &mut bool) -> Option<KeyInput> {
    std::mem::take(preedit_active).then(|| KeyInput::Preedit(String::new()))
}

/// The framework-level view of an IME event, for text inputs that show the
/// composition themselves. `Enabled` carries nothing.
pub(super) fn to_ime_event(event: &Ime) -> Option<ImeEvent> {
    match event {
        Ime::Enabled => None,
        Ime::Preedit(text, cursor) => Some(ImeEvent::Preedit {
            text: text.clone(),
            cursor: *cursor,
        }),
        Ime::Commit(text) => Some(ImeEvent::Commit(text.clone())),
        Ime::Disabled => Some(ImeEvent::Clear),
    }
}

/// What winit's macOS view starts with: the input method is OFF until `set_ime_allowed(true)`.
/// While it is off a Korean/Japanese/Chinese source delivers raw jamo/kana per key, never a
/// composition. The window state must start from this value so that a text target that is active
/// at launch (the composer) still triggers the first `set_ime_allowed(true)`.
pub(super) const INITIAL_IME_ALLOWED: bool = false;

/// The `set_ime_allowed` call needed to go from `current` to `wanted`, if any.
pub(super) fn ime_allowed_change(current: bool, wanted: bool) -> Option<bool> {
    (current != wanted).then_some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_input_method_is_switched_on_at_launch_when_a_text_target_is_active() {
        // The composer wants the IME from the first frame; winit starts with it off.
        assert_eq!(ime_allowed_change(INITIAL_IME_ALLOWED, true), Some(true));
        assert_eq!(ime_allowed_change(true, true), None);
        assert_eq!(ime_allowed_change(true, false), Some(false));
    }

    #[test]
    fn korean_composition_events_map_one_to_one() {
        let mut active = false;
        let mut seen = Vec::new();
        for event in [
            Ime::Enabled,
            Ime::Preedit("ㅁ".into(), Some((3, 3))),
            Ime::Preedit("무".into(), Some((3, 3))),
            Ime::Commit("무".into()),
            Ime::Preedit("ㅅ".into(), Some((3, 3))),
            Ime::Preedit("스".into(), Some((3, 3))),
            Ime::Commit("스".into()),
        ] {
            seen.extend(ime_inputs(event, &mut active));
        }
        assert_eq!(
            seen,
            [
                KeyInput::Preedit("ㅁ".into()),
                KeyInput::Preedit("무".into()),
                KeyInput::Text("무".into()),
                KeyInput::Preedit("ㅅ".into()),
                KeyInput::Preedit("스".into()),
                KeyInput::Text("스".into()),
            ]
        );
        assert!(!active);
    }
}
