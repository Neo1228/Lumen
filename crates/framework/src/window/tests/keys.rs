use crate::KeyInput;
use crate::window::keys::{KeyCommand, KeyFlags, resolve_key};
use crate::window::pointer::is_text_role;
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
fn super_key_is_not_a_command_modifier_off_macos() {
    let flags = KeyFlags {
        ignore_super: true,
        ..on_key_flags()
    };
    for (text, code) in [
        ("q", KeyCode::KeyQ),
        ("v", KeyCode::KeyV),
        ("a", KeyCode::KeyA),
    ] {
        assert_eq!(
            resolve_char(text, code, ModifiersState::SUPER, flags),
            KeyCommand::Consumed
        );
    }
    // Ctrl stays the command modifier.
    assert_eq!(
        resolve_char("a", KeyCode::KeyA, ModifiersState::CONTROL, flags),
        KeyCommand::Deliver(KeyInput::SelectAll)
    );
    assert_eq!(
        resolve_char("q", KeyCode::KeyQ, ModifiersState::CONTROL, flags),
        KeyCommand::Exit
    );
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
fn shift_tab_backtab_repeat_and_raw_tab() {
    let shift = ModifiersState::SHIFT;
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::Tab),
            &PhysicalKey::Code(KeyCode::Tab),
            None,
            shift,
            on_key_flags()
        ),
        KeyCommand::FocusNavigate {
            previous: true,
            repeat: false
        }
    );
    let repeat_flags = KeyFlags {
        repeat: true,
        ..on_key_flags()
    };
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::Tab),
            &PhysicalKey::Code(KeyCode::Tab),
            None,
            ModifiersState::default(),
            repeat_flags
        ),
        KeyCommand::FocusNavigate {
            previous: false,
            repeat: true
        }
    );
    let raw_flags = KeyFlags {
        raw_tab: true,
        ..on_key_flags()
    };
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::Tab),
            &PhysicalKey::Code(KeyCode::Tab),
            None,
            shift,
            raw_flags
        ),
        KeyCommand::Deliver(KeyInput::BackTab)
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

#[test]
fn enter_and_space_activate_only_non_text_focus_without_repeat() {
    let enter = resolve_key(
        &Key::Named(NamedKey::Enter),
        &PhysicalKey::Code(KeyCode::Enter),
        Some("\r"),
        ModifiersState::default(),
        KeyFlags {
            focus_visible: true,
            focused_has_key: true,
            ..on_key_flags()
        },
    );
    assert_eq!(
        enter,
        KeyCommand::Activate {
            fallback: Some(KeyInput::Enter)
        }
    );
    let shift_enter = resolve_key(
        &Key::Named(NamedKey::Enter),
        &PhysicalKey::Code(KeyCode::Enter),
        Some("\r"),
        ModifiersState::SHIFT,
        KeyFlags {
            focus_visible: true,
            focused_has_key: true,
            ..on_key_flags()
        },
    );
    assert_eq!(
        shift_enter,
        KeyCommand::Activate {
            fallback: Some(KeyInput::Newline)
        }
    );
    let text_enter = resolve_key(
        &Key::Named(NamedKey::Enter),
        &PhysicalKey::Code(KeyCode::Enter),
        Some("\r"),
        ModifiersState::default(),
        KeyFlags {
            focus_visible: true,
            focused_has_key: true,
            focused_is_text: true,
            ..on_key_flags()
        },
    );
    assert_eq!(text_enter, KeyCommand::Deliver(KeyInput::Enter));
    let space = resolve_key(
        &Key::Named(NamedKey::Space),
        &PhysicalKey::Code(KeyCode::Space),
        Some(" "),
        ModifiersState::default(),
        KeyFlags {
            focus_visible: true,
            focused_has_key: true,
            ..on_key_flags()
        },
    );
    assert_eq!(
        space,
        KeyCommand::Activate {
            fallback: Some(KeyInput::Text(" ".into()))
        }
    );
    let repeat_space = resolve_key(
        &Key::Named(NamedKey::Space),
        &PhysicalKey::Code(KeyCode::Space),
        Some(" "),
        ModifiersState::default(),
        KeyFlags {
            repeat: true,
            focus_visible: true,
            focused_has_key: true,
            ..on_key_flags()
        },
    );
    assert_eq!(
        repeat_space,
        KeyCommand::Deliver(KeyInput::Text(" ".into()))
    );
    // Pointer focus hides the focus ring but keeps keyboard activation.
    let pointer_enter = resolve_key(
        &Key::Named(NamedKey::Enter),
        &PhysicalKey::Code(KeyCode::Enter),
        Some("\r"),
        ModifiersState::default(),
        KeyFlags {
            focus_visible: false,
            focused_has_key: true,
            ..on_key_flags()
        },
    );
    assert_eq!(
        pointer_enter,
        KeyCommand::Activate {
            fallback: Some(KeyInput::Enter)
        }
    );
}

#[test]
fn raw_ctrl_terminal_input_and_shift_shortcuts() {
    let flags = KeyFlags {
        raw_ctrl: true,
        ..on_key_flags()
    };
    assert_eq!(
        resolve_char("c", KeyCode::KeyC, ModifiersState::CONTROL, flags),
        KeyCommand::Deliver(KeyInput::Text("\u{3}".into()))
    );
    assert_eq!(
        resolve_char(
            "C",
            KeyCode::KeyC,
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            flags
        ),
        KeyCommand::Deliver(KeyInput::Copy)
    );
    assert_eq!(
        resolve_char(
            "V",
            KeyCode::KeyV,
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            flags
        ),
        KeyCommand::Paste
    );
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::Space),
            &PhysicalKey::Code(KeyCode::Space),
            Some(" "),
            ModifiersState::CONTROL,
            flags
        ),
        KeyCommand::Deliver(KeyInput::Text("\u{0}".into()))
    );
    assert_eq!(
        resolve_char(
            "?",
            KeyCode::Slash,
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            flags
        ),
        KeyCommand::Deliver(KeyInput::Text("\u{7f}".into()))
    );
    assert_eq!(
        resolve_char("[", KeyCode::BracketLeft, ModifiersState::CONTROL, flags),
        KeyCommand::Deliver(KeyInput::Text("\u{1b}".into()))
    );
}

#[test]
fn command_repeats_are_ignored_except_undo_redo() {
    let repeat = KeyFlags {
        repeat: true,
        ..on_key_flags()
    };
    assert_eq!(
        resolve_char("n", KeyCode::KeyN, ModifiersState::CONTROL, repeat),
        KeyCommand::Consumed
    );
    assert_eq!(
        resolve_char("z", KeyCode::KeyZ, ModifiersState::CONTROL, repeat),
        KeyCommand::Deliver(KeyInput::Undo)
    );
}

#[test]
fn focused_separator_receives_resize_navigation_keys() {
    let flags = KeyFlags {
        focus_visible: true,
        focused_has_key: true,
        ..on_key_flags()
    };
    for (logical, physical, expected) in [
        (NamedKey::ArrowLeft, KeyCode::ArrowLeft, KeyInput::Left),
        (NamedKey::ArrowRight, KeyCode::ArrowRight, KeyInput::Right),
        (NamedKey::ArrowUp, KeyCode::ArrowUp, KeyInput::Up),
        (NamedKey::ArrowDown, KeyCode::ArrowDown, KeyInput::Down),
        (NamedKey::Home, KeyCode::Home, KeyInput::Home),
        (NamedKey::End, KeyCode::End, KeyInput::End),
    ] {
        assert_eq!(
            resolve_key(
                &Key::Named(logical),
                &PhysicalKey::Code(physical),
                None,
                ModifiersState::default(),
                flags
            ),
            KeyCommand::Deliver(expected)
        );
    }
    assert!(!is_text_role("separator"));
    assert!(!is_text_role("splitter"));
}

#[test]
fn navigation_and_no_callback_exit_rules() {
    let flags = KeyFlags::default();
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::Home),
            &PhysicalKey::Code(KeyCode::Home),
            None,
            ModifiersState::default(),
            on_key_flags()
        ),
        KeyCommand::Deliver(KeyInput::Home)
    );
    assert_eq!(
        resolve_key(
            &Key::Named(NamedKey::End),
            &PhysicalKey::Code(KeyCode::End),
            None,
            ModifiersState::default(),
            on_key_flags()
        ),
        KeyCommand::Deliver(KeyInput::End)
    );
    assert_eq!(
        resolve_char("q", KeyCode::KeyQ, ModifiersState::default(), flags),
        KeyCommand::Exit
    );
    assert_eq!(
        resolve_char("a", KeyCode::KeyA, ModifiersState::default(), flags),
        KeyCommand::Ignore
    );
    assert_eq!(
        resolve_char("q", KeyCode::KeyQ, ModifiersState::CONTROL, flags),
        KeyCommand::Exit
    );
}

#[test]
fn ime_area_follows_the_active_text_target_only_when_ime_is_wanted() {
    use crate::window::keys::ime_area;
    use lumen_ui::Rect;
    let runtime = Rect::new(1.0, 2.0, 3.0, 4.0);
    let app = Rect::new(5.0, 6.0, 7.0, 8.0);
    let focus = Rect::new(9.0, 10.0, 11.0, 12.0);
    assert_eq!(ime_area(true, None, None, None), None);
    assert_eq!(ime_area(false, Some(runtime), Some(app), Some(focus)), None);
    assert_eq!(ime_area(true, None, Some(app), Some(focus)), Some(app));
    assert_eq!(
        ime_area(true, Some(runtime), Some(app), Some(focus)),
        Some(runtime)
    );
    assert_eq!(ime_area(true, None, None, Some(focus)), Some(focus));
}
