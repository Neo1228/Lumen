//! The keyboard route to a context menu: Shift+F10 and the Menu key open the right-click menu
//! of the focused element, at that element (WAI-ARIA APG menu button pattern, and the Windows
//! and Linux platform convention).
//!
//! The menu itself stays the app's: this calls `AppSpec::on_keyboard_context` (or
//! `AppSpec::on_context`) with the focused key, so a menu reachable by pointer is reachable by
//! keyboard without a second table. Escape and focus return are the runtime's ordinary overlay
//! rules.

use lumen_ui::{Rect, Runtime};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::app::AppSpec;
use crate::input::KeyInput;
use crate::window::is_text_key;

/// `AppSpec::on_context`: position and key of the element asked for.
type OnContext<S> = fn(&mut S, f32, f32, Option<String>);

/// `AppSpec::on_keyboard_context`: the same, and whether the element takes typed text.
type OnKeyboardContext<S> = fn(&mut S, f32, f32, Option<String>, bool);

/// The callbacks a keyboard context menu needs. The window copies them out of the spec.
#[derive(Debug)]
pub(crate) struct ContextKey<S: 'static> {
    pub(crate) on_context: Option<OnContext<S>>,
    pub(crate) on_keyboard_context: Option<OnKeyboardContext<S>>,
    pub(crate) on_key: Option<fn(&mut S, KeyInput)>,
    pub(crate) caret: Option<fn(&S) -> Option<Rect>>,
}

/// Whether this key press asks for the context menu: the Menu key, or Shift+F10.
pub(crate) fn is_context_menu_key(logical: &Key, modifiers: ModifiersState) -> bool {
    if modifiers.control_key() || modifiers.alt_key() || modifiers.super_key() {
        return false;
    }
    match logical {
        Key::Named(NamedKey::ContextMenu) => true,
        Key::Named(NamedKey::F10) => modifiers.shift_key(),
        _ => false,
    }
}

/// Where the menu opens, for which element, and whether that element takes typed text: the
/// focused element, else the text caret the app draws itself (editor, composer). `None` when
/// neither exists.
fn target<S: 'static>(
    runtime: &Runtime<S>,
    caret: Option<fn(&S) -> Option<Rect>>,
) -> Option<(f32, f32, Option<String>, bool)> {
    if let (Some(rect), Some(key)) = (runtime.focused_rect(), runtime.focused_key()) {
        // Near the leading edge of the element, not the middle of a wide row.
        return Some((
            rect.x + (rect.w / 2.0).min(24.0),
            rect.y + rect.h / 2.0,
            Some(key.to_owned()),
            is_text_key(runtime, key),
        ));
    }
    let rect = runtime
        .ime_cursor_area()
        .or_else(|| caret.and_then(|caret| caret(runtime.state())))?;
    let (x, y) = (rect.x + 1.0, rect.y + rect.h / 2.0);
    let hit = runtime.hit_at(x, y).and_then(|info| info.key);
    // A dialog over the caret is what the hit test finds, and it takes no text.
    let text = hit.as_deref().is_none_or(|key| is_text_key(runtime, key));
    Some((x, y, hit, text))
}

/// Open the context menu of the focused element. `true` when there was an element to ask.
///
/// A menu that did open starts on its first item, as a menu opened from the keyboard does.
pub(crate) fn open<S: 'static>(runtime: &mut Runtime<S>, callbacks: &ContextKey<S>) -> bool {
    if callbacks.on_context.is_none() && callbacks.on_keyboard_context.is_none() {
        return false;
    }
    let Some((x, y, key, text)) = target(runtime, callbacks.caret) else {
        return false;
    };
    let before = runtime.input_layer();
    if let Some(on_keyboard_context) = callbacks.on_keyboard_context {
        on_keyboard_context(runtime.state_mut_clean(), x, y, key, text);
    } else if let Some(on_context) = callbacks.on_context {
        on_context(runtime.state_mut_clean(), x, y, key);
    }
    runtime.mark_dirty();
    runtime.frame(0.0);
    if runtime.input_layer() > before
        && let Some(on_key) = callbacks.on_key
    {
        on_key(runtime.state_mut_clean(), KeyInput::Down);
        runtime.mark_dirty();
        runtime.frame(0.0);
    }
    true
}

/// What Shift+F10 and the Menu key do in a window, for headless drivers and tests: open the
/// context menu of the focused element of `runtime`. `false` when there is nothing to open one
/// for.
pub fn keyboard_context_menu<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) -> bool {
    open(
        runtime,
        &ContextKey {
            on_context: spec.on_context,
            on_keyboard_context: spec.on_keyboard_context,
            on_key: spec.on_key,
            caret: spec.ime_cursor_area,
        },
    )
}

/// What the window does after a frame for [`AppSpec::queued_key`], for headless drivers and
/// tests: deliver the key to the focused text input, else to `on_key`. `false` when none was
/// queued.
pub fn deliver_queued_key<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) -> bool {
    let Some(key) = spec
        .queued_key
        .and_then(|queued| queued(runtime.state_mut_clean()))
    else {
        return false;
    };
    if !runtime.input_key(&key)
        && let Some(on_key) = spec.on_key
    {
        on_key(runtime.state_mut_clean(), key);
    }
    runtime.mark_dirty();
    runtime.frame(0.0);
    true
}

#[cfg(test)]
mod tests {
    use lumen_ui::{Cx, El, Env, Runtime, Size, col, el};
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    use super::{is_context_menu_key, keyboard_context_menu};
    use crate::app::AppSpec;
    use crate::input::KeyInput;

    #[derive(Default)]
    struct State {
        /// `(x, y, key)` of every context request.
        asked: Vec<(f32, f32, Option<String>)>,
        open: bool,
        keys: Vec<KeyInput>,
    }

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let row = |key: &str, top: f32| {
            el().key(key)
                .size(Size::Fixed(200.0), Size::Fixed(30.0))
                .absolute(10.0, top)
                .focusable(true)
                .on_press(|_: &mut State| {})
        };
        let page = col()
            .w_full()
            .h_full()
            .child(row("first", 10.0))
            .child(row("second", 60.0));
        if !s.open {
            return page;
        }
        page.child(
            el().key("menu.item")
                .size(Size::Fixed(80.0), Size::Fixed(24.0))
                .absolute(20.0, 20.0)
                .focusable(true)
                .on_press(|_: &mut State| {})
                .layer(40),
        )
    }

    fn spec() -> AppSpec<State> {
        AppSpec::new("context", (320.0, 200.0), State::default, view)
            .on_context(|s, x, y, key| {
                s.asked.push((x, y, key));
                s.open = true;
            })
            .on_key(|s, key| {
                if key == KeyInput::Escape {
                    s.open = false;
                }
                s.keys.push(key);
            })
    }

    fn runtime() -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut runtime = Runtime::new(State::default(), view, (320.0, 200.0), env);
        runtime.frame(0.0);
        runtime
    }

    #[test]
    fn menu_key_and_shift_f10_ask_for_the_menu_and_nothing_else_does() {
        let menu = Key::Named(NamedKey::ContextMenu);
        let f10 = Key::Named(NamedKey::F10);
        assert!(is_context_menu_key(&menu, ModifiersState::empty()));
        assert!(is_context_menu_key(&f10, ModifiersState::SHIFT));
        assert!(!is_context_menu_key(&f10, ModifiersState::empty()));
        assert!(!is_context_menu_key(
            &f10,
            ModifiersState::CONTROL | ModifiersState::SHIFT
        ));
        assert!(!is_context_menu_key(&menu, ModifiersState::ALT));
    }

    #[test]
    fn the_menu_opens_on_the_focused_element_and_escape_gives_focus_back() {
        let spec = spec();
        let mut runtime = runtime();
        assert!(
            !keyboard_context_menu(&spec, &mut runtime),
            "nothing focused"
        );
        assert!(runtime.focus_key_by_key("second"));
        assert!(keyboard_context_menu(&spec, &mut runtime));
        let (x, y, key) = runtime.state().asked[0].clone();
        assert_eq!(key.as_deref(), Some("second"));
        assert!((x - 34.0).abs() < 0.5 && (y - 75.0).abs() < 0.5, "{x} {y}");
        // The keyboard-opened menu starts on its first item.
        assert_eq!(runtime.state().keys, vec![KeyInput::Down]);
        runtime.state_mut().open = false;
        runtime.frame(0.0);
        assert_eq!(runtime.focused_key(), Some("second"));
    }
}
