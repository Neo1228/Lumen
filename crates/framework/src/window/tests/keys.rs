use crate::KeyInput;
use crate::window::keys::{KeyCommand, KeyFlags, resolve_key};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

fn on_key_flags() -> KeyFlags {
    KeyFlags {
        on_key: true,
        ..KeyFlags::default()
    }
}

fn resolve_char(
    logical: &str,
    physical: KeyCode,
    modifiers: ModifiersState,
    flags: KeyFlags,
) -> KeyCommand {
    resolve_key(
        &Key::Character(logical.into()),
        &PhysicalKey::Code(physical),
        Some(logical),
        modifiers,
        flags,
    )
}

#[test]
fn edit_command_shortcuts_are_mapped() {
    let ctrl = ModifiersState::CONTROL;
    let super_key = ModifiersState::SUPER;
    for modifiers in [ctrl, super_key] {
        assert_eq!(
            resolve_char("a", KeyCode::KeyA, modifiers, on_key_flags()),
            KeyCommand::Deliver(KeyInput::SelectAll)
        );
        assert_eq!(
            resolve_char("x", KeyCode::KeyX, modifiers, on_key_flags()),
            KeyCommand::Deliver(KeyInput::Cut)
        );
        assert_eq!(
            resolve_char("z", KeyCode::KeyZ, modifiers, on_key_flags()),
            KeyCommand::Deliver(KeyInput::Undo)
        );
        assert_eq!(
            resolve_char(
                "Z",
                KeyCode::KeyZ,
                modifiers | ModifiersState::SHIFT,
                on_key_flags()
            ),
            KeyCommand::Deliver(KeyInput::Redo)
        );
        assert_eq!(
            resolve_char("y", KeyCode::KeyY, modifiers, on_key_flags()),
            KeyCommand::Deliver(KeyInput::Redo)
        );
        assert_eq!(
            resolve_char("c", KeyCode::KeyC, modifiers, on_key_flags()),
            KeyCommand::Deliver(KeyInput::Copy)
        );
        assert_eq!(
            resolve_char("v", KeyCode::KeyV, modifiers, on_key_flags()),
            KeyCommand::Paste
        );
    }
}

#[test]
fn altgr_produces_text_instead_of_shortcuts() {
    let altgr = ModifiersState::CONTROL | ModifiersState::ALT;
    assert_eq!(
        resolve_char("a", KeyCode::KeyA, altgr, on_key_flags()),
        KeyCommand::Deliver(KeyInput::Text("a".into()))
    );
    assert_eq!(
        resolve_char("q", KeyCode::KeyQ, altgr, on_key_flags()),
        KeyCommand::Deliver(KeyInput::Text("q".into()))
    );
    assert_eq!(
        resolve_char(
            "i",
            KeyCode::KeyI,
            ModifiersState::SUPER | ModifiersState::ALT,
            on_key_flags()
        ),
        KeyCommand::Deliver(KeyInput::ToggleInspector)
    );
    assert_eq!(
        resolve_char("a", KeyCode::KeyA, ModifiersState::ALT, on_key_flags()),
        KeyCommand::Deliver(KeyInput::Text("a".into()))
    );
}

#[test]
fn physical_letter_fallback_never_triggers_a_different_ascii_shortcut() {
    // AZERTY: the key labeled A is physically KeyQ and yields logical "a".
    assert_eq!(
        resolve_char("a", KeyCode::KeyQ, ModifiersState::SUPER, on_key_flags()),
        KeyCommand::Deliver(KeyInput::SelectAll)
    );
    assert_eq!(
        resolve_char("q", KeyCode::KeyA, ModifiersState::SUPER, on_key_flags()),
        KeyCommand::Exit
    );
    // Non-Latin layouts still fall back to the physical key position.
    assert_eq!(
        resolve_char("й", KeyCode::KeyQ, ModifiersState::SUPER, on_key_flags()),
        KeyCommand::Exit
    );
}

#[test]
fn shortcuts_prefer_logical_letter_for_layouts() {
    // AZERTY: pressing the key labeled W produces logical "w" on physical KeyZ.
    assert_eq!(
        resolve_char("w", KeyCode::KeyZ, ModifiersState::SUPER, on_key_flags()),
        KeyCommand::Deliver(KeyInput::CloseTab)
    );
    // Shifted US layout punctuation still maps; unrelated ASCII punctuation does not.
    assert_eq!(
        resolve_char(
            "{",
            KeyCode::BracketLeft,
            ModifiersState::SUPER,
            on_key_flags()
        ),
        KeyCommand::Deliver(KeyInput::PreviousTab)
    );
    assert_eq!(
        resolve_char(";", KeyCode::Comma, ModifiersState::SUPER, on_key_flags()),
        KeyCommand::Consumed
    );
}

#[test]
fn escape_layers_clear_focus_after_modal_handlers() {
    let logical = Key::Named(NamedKey::Escape);
    let physical = PhysicalKey::Code(KeyCode::Escape);
    let base = KeyFlags {
        focus_visible: true,
        focused_has_key: true,
        ..on_key_flags()
    };
    assert_eq!(
        resolve_key(&logical, &physical, None, ModifiersState::default(), base),
        KeyCommand::ClearFocus
    );
    let raw = KeyFlags {
        raw_escape: true,
        ..base
    };
    assert_eq!(
        resolve_key(&logical, &physical, None, ModifiersState::default(), raw),
        KeyCommand::Deliver(KeyInput::Escape)
    );
    let text = KeyFlags {
        focused_is_text: true,
        ..base
    };
    assert_eq!(
        resolve_key(&logical, &physical, None, ModifiersState::default(), text),
        KeyCommand::Deliver(KeyInput::Escape)
    );
    let repeat = KeyFlags {
        repeat: true,
        ..base
    };
    assert_eq!(
        resolve_key(&logical, &physical, None, ModifiersState::default(), repeat),
        KeyCommand::Deliver(KeyInput::Escape)
    );
}
