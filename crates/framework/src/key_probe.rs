//! A key press routed as the window routes it, for tests that hold no window: the same
//! `resolve_key` table decides between moving focus, clearing it, pressing the focused
//! element and handing the key to the app.

use lumen_ui::Runtime;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

use crate::app::AppSpec;
use crate::input::KeyInput;
use crate::window::keys::{KeyCommand, KeyFlags, resolve_key};
use crate::window::pointer::{is_text_role, role_for_key};

fn physical(key: &KeyInput) -> Option<(NamedKey, KeyCode)> {
    Some(match key {
        KeyInput::Enter => (NamedKey::Enter, KeyCode::Enter),
        KeyInput::Escape => (NamedKey::Escape, KeyCode::Escape),
        KeyInput::Tab => (NamedKey::Tab, KeyCode::Tab),
        KeyInput::Left => (NamedKey::ArrowLeft, KeyCode::ArrowLeft),
        KeyInput::Right => (NamedKey::ArrowRight, KeyCode::ArrowRight),
        _ => return None,
    })
}

fn flags<S: 'static>(spec: &AppSpec<S>, runtime: &Runtime<S>) -> KeyFlags {
    let wants =
        |callback: Option<fn(&S) -> bool>| callback.is_some_and(|wants| wants(runtime.state()));
    KeyFlags {
        raw_tab: wants(spec.wants_raw_tab),
        raw_ctrl: wants(spec.wants_raw_ctrl),
        raw_escape: wants(spec.wants_raw_escape),
        on_key: spec.on_key.is_some() || runtime.focused_input().is_some(),
        focus_visible: runtime.focus_visible(),
        focused_has_key: runtime.focused_key().is_some(),
        focused_is_text: wants(spec.wants_text_input)
            || runtime
                .focused_key()
                .and_then(|key| role_for_key(runtime.scene(), key))
                .is_some_and(is_text_role),
        ..KeyFlags::default()
    }
}

fn sync_focus<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    let current = runtime.focused_key().map(str::to_owned);
    if let Some(on_focus_change) = spec.on_focus_change {
        on_focus_change(runtime.state_mut_clean(), current.as_deref());
        runtime.mark_dirty();
        runtime.frame(0.0);
    }
}

/// Press Enter, Escape, Tab, Left or Right on `runtime` as the window would, then render.
pub fn press_named_key<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>, key: KeyInput) {
    let Some((named, code)) = physical(&key) else {
        return;
    };
    // The window tells the app what has focus on every frame, before any key.
    sync_focus(spec, runtime);
    let command = resolve_key(
        &Key::Named(named),
        PhysicalKey::Code(code),
        None,
        ModifiersState::empty(),
        flags(spec, runtime),
    );
    let deliver = |runtime: &mut Runtime<S>, key: KeyInput| {
        if runtime.input_key(&key) {
            return;
        }
        if let Some(on_key) = spec.on_key {
            on_key(runtime.state_mut_clean(), key);
            runtime.mark_dirty();
        }
    };
    match command {
        KeyCommand::FocusNavigate { previous, .. } => {
            let handled = if previous {
                runtime.focus_previous()
            } else {
                runtime.focus_next()
            };
            if handled {
                sync_focus(spec, runtime);
            } else {
                deliver(runtime, key);
            }
        }
        KeyCommand::ClearFocus => {
            runtime.clear_focus();
            sync_focus(spec, runtime);
        }
        KeyCommand::Activate { fallback } => {
            if !runtime.activate_focused()
                && let Some(key) = fallback
            {
                deliver(runtime, key);
            }
        }
        KeyCommand::Deliver(key) => deliver(runtime, key),
        KeyCommand::Ignore | KeyCommand::Consumed | KeyCommand::Exit | KeyCommand::Paste => {}
    }
    runtime.frame(0.0);
    if let Some(request) = spec.focus_request {
        match request(runtime.state_mut_clean()) {
            Some(crate::FocusRequest::Key(key)) => {
                runtime.request_focus(&key);
                sync_focus(spec, runtime);
            }
            Some(crate::FocusRequest::TreeId(id)) => {
                runtime.request_focus_id(id);
                sync_focus(spec, runtime);
            }
            Some(crate::FocusRequest::Clear) => runtime.clear_focus(),
            None => {}
        }
        runtime.frame(0.0);
    }
}
