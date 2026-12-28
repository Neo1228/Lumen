//! Dispatch of one winit window event onto the window state.

use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::keyboard::ModifiersState;

use crate::window::first_key::KeyVerdict;
use crate::window::keys::{KeyCommand, resolve_key};
use crate::window::resize::window_debug;
use crate::window::{WindowState, ime, wheel};
use crate::{KeyInput, RunError};

/// What the event loop must do after an event.
pub(super) struct Outcome {
    pub(super) exit: bool,
    pub(super) error: Option<RunError>,
}

impl<S: 'static> WindowState<S> {
    #[allow(
        clippy::too_many_lines,
        reason = "one linear sequence of steps; splitting would hide the order"
    )]
    pub(super) fn handle_event(&mut self, event: WindowEvent) -> Outcome {
        let mut exit = false;
        let mut error = None;
        if window_debug() {
            match &event {
                WindowEvent::Ime(ime) => eprintln!("ime-trace ime {ime:?}"),
                WindowEvent::Focused(focused) => eprintln!("ime-trace focused {focused}"),
                WindowEvent::KeyboardInput { event, .. } => eprintln!(
                    "ime-trace key {:?} {:?} text={:?} allowed={} preedit={}",
                    event.state,
                    event.logical_key,
                    event.text,
                    self.ime_allowed,
                    self.preedit_active
                ),
                _ => {}
            }
        }
        match event {
            WindowEvent::CloseRequested => self.request_close(),
            WindowEvent::HoveredFile(path) => {
                let (x, y) = self.cursor;
                if let Some(on_file_hover) = self.on_file_hover {
                    on_file_hover(self.runtime.state_mut_clean(), Some(path), x, y);
                    self.runtime.mark_dirty();
                    self.apply_window_commands();
                    self.window.request_redraw();
                }
            }
            WindowEvent::HoveredFileCancelled => {
                let (x, y) = self.cursor;
                if let Some(on_file_hover) = self.on_file_hover {
                    on_file_hover(self.runtime.state_mut_clean(), None, x, y);
                    self.runtime.mark_dirty();
                    self.apply_window_commands();
                    self.window.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                let (x, y) = self.cursor;
                if let Some(on_file_drop_at) = self.on_file_drop_at {
                    on_file_drop_at(self.runtime.state_mut_clean(), path, x, y);
                    self.runtime.mark_dirty();
                    self.apply_window_commands();
                    self.window.request_redraw();
                } else if let Some(on_file_drop) = self.on_file_drop {
                    on_file_drop(self.runtime.state_mut_clean(), path);
                    self.runtime.mark_dirty();
                    self.apply_window_commands();
                    self.window.request_redraw();
                }
            }
            WindowEvent::Resized(size) => self.queue_resize(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.pending_resize.clear();
                self.scale_factor_changed(scale_factor);
            }
            WindowEvent::RedrawRequested => {
                if let Err(failure) = self.redraw() {
                    error = Some(failure);
                    exit = true;
                }
            }
            WindowEvent::Occluded(true) => self.occluded = true,
            WindowEvent::Occluded(false) => {
                self.occluded = false;
                self.force_render = true;
                self.window.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                if focused {
                    self.force_render = true;
                    self.window.request_redraw();
                } else {
                    self.focus_lost();
                }
                if let Some(on_window_focus) = self.on_window_focus {
                    on_window_focus(self.runtime.state_mut_clean(), focused);
                    self.runtime.mark_dirty();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::CursorLeft { .. } => self.clear_hover(),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let held = self.first_key.flush();
                self.deliver_ime_events(held);
                self.context_click();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let held = self.first_key.flush();
                self.deliver_ime_events(held);
                self.pointer_down();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Middle,
                ..
            } => {
                self.pointer_middle();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => self.pointer_up(),
            WindowEvent::MouseWheel { delta, .. } => {
                self.wheel(wheel::WheelDelta::from_winit(delta, self.scale()));
            }
            WindowEvent::PinchGesture { delta, .. } => {
                if let Some(on_pinch) = self.on_pinch {
                    let (x, y) = self.cursor;
                    on_pinch(self.runtime.state_mut_clean(), x, y, delta as f32);
                    self.runtime.mark_dirty();
                    self.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Ime(ime_event) => self.ime_event(ime_event),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                exit = self.keyboard_pressed(&event);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Released => {
                self.hold_release();
            }
            _ => {}
        }
        Outcome { exit, error }
    }

    /// An input-method event, after the first-key repair had its look at it.
    fn ime_event(&mut self, event: winit::event::Ime) {
        for event in self.first_key.ime(event) {
            self.ime_event_repaired(event);
        }
    }

    /// Deliver events the first-key repair produced.
    fn deliver_ime_events(&mut self, events: Vec<winit::event::Ime>) {
        for event in events {
            self.ime_event_repaired(event);
        }
    }

    /// A key went down. The very first Hangul key of the process arrives raw on macOS
    /// (see `first_key`); everything else goes to [`Self::key_pressed`].
    fn keyboard_pressed(&mut self, event: &KeyEvent) -> bool {
        let backspace = matches!(
            event.logical_key,
            winit::keyboard::Key::Named(winit::keyboard::NamedKey::Backspace)
        );
        let plain = self.ime_allowed
            && !self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.super_key();
        match self.first_key.key(event.text.as_deref(), backspace, plain) {
            KeyVerdict::Handled(events) => {
                self.deliver_ime_events(events);
                false
            }
            KeyVerdict::Pass(events) => {
                self.deliver_ime_events(events);
                self.key_pressed(event)
            }
        }
    }

    /// An input-method event: a focused text input gets it first (composition
    /// with underline, commit), the app's `KeyInput` path otherwise.
    fn ime_event_repaired(&mut self, event: winit::event::Ime) {
        if window_debug() {
            eprintln!("ime-trace out {event:?}");
        }
        if matches!(event, winit::event::Ime::Enabled) {
            // The platform forgets the candidate-window anchor per session.
            self.last_ime_area = None;
        }
        if let Some(mapped) = ime::to_ime_event(&event)
            && self.runtime.input_ime(&mapped)
        {
            self.preedit_active =
                matches!(&mapped, lumen_input::ImeEvent::Preedit { text, .. } if !text.is_empty());
            self.runtime.mark_dirty();
            self.window.request_redraw();
            return;
        }
        if let Some(input) = ime::ime_inputs(event, &mut self.preedit_active) {
            self.deliver_key(input);
        }
    }

    /// The window lost focus: drop modifiers, preedit, drags and hover.
    fn focus_lost(&mut self) {
        self.hold_release();
        self.modifiers = ModifiersState::default();
        let held = self.first_key.flush();
        self.deliver_ime_events(held);
        if self.runtime.input_ime(&lumen_input::ImeEvent::Clear) {
            self.preedit_active = false;
        } else if let Some(clear) = ime::focus_lost_preedit_clear(&mut self.preedit_active) {
            self.deliver_key(clear);
        }
        if self.runtime.scrollbar_pointer_up() {
            self.window.request_redraw();
        }
        let had_pointer_press = self.left_down;
        self.left_down = false;
        self.press_origin = None;
        self.drag_exceeded = false;
        if had_pointer_press {
            let (cx, cy) = self.cursor;
            let hit = self.runtime.hit_at(cx, cy).and_then(|info| info.key);
            if let Some(on_pointer_up) = self.on_pointer_up {
                on_pointer_up(self.runtime.state_mut_clean(), cx, cy, hit);
                self.runtime.mark_dirty();
            }
        }
        self.runtime.cancel_press();
        self.clear_hover();
        self.apply_window_commands();
        self.window.request_redraw();
    }

    /// A key went down. Returns `true` when the app should exit.
    fn key_pressed(&mut self, event: &KeyEvent) -> bool {
        self.hold_press(event);
        let flags = self.key_flags(event.repeat);
        let chord_handled = self.dispatch_raw_chord(&event.logical_key, &event.physical_key)
            || self.dispatch_chord(&event.logical_key, &event.physical_key, event.repeat)
            || self.dispatch_context_key(&event.logical_key, event.repeat);
        let command = if chord_handled {
            KeyCommand::Consumed
        } else {
            resolve_key(
                &event.logical_key,
                &event.physical_key,
                event.text.as_deref(),
                self.modifiers,
                flags,
            )
        };
        self.run_key_command(command)
    }

    /// Carry out a resolved key command. Returns `true` for [`KeyCommand::Exit`].
    fn run_key_command(&mut self, command: KeyCommand) -> bool {
        match command {
            KeyCommand::Ignore | KeyCommand::Consumed => {}
            KeyCommand::Exit => return true,
            KeyCommand::FocusNavigate { previous, repeat } => {
                let handled = if repeat {
                    self.runtime.has_focusable()
                } else if previous {
                    self.runtime.focus_previous()
                } else {
                    self.runtime.focus_next()
                };
                if handled {
                    self.sync_focus_callback();
                    if !repeat {
                        self.window.request_redraw();
                    }
                } else if self.on_key.is_some() {
                    self.deliver_key(if previous {
                        KeyInput::BackTab
                    } else {
                        KeyInput::Tab
                    });
                }
            }
            KeyCommand::ClearFocus => {
                self.runtime.clear_focus();
                self.sync_focus_callback();
                self.window.request_redraw();
            }
            KeyCommand::Paste => self.paste_clipboard(),
            KeyCommand::Activate { fallback } => {
                // Press handlers anchor menus at the app's pointer: for a keyboard press
                // that is the focused target, not wherever the mouse was left.
                if let Some((x, y)) = self.runtime.focused_center() {
                    if let Some(on_move) = self.on_pointer_move_changed {
                        on_move(self.runtime.state_mut_clean(), x, y);
                    } else if let Some(on_move) = self.on_pointer_move {
                        on_move(self.runtime.state_mut_clean(), x, y);
                    }
                }
                if self.runtime.activate_focused() {
                    self.window.request_redraw();
                    self.apply_window_commands();
                } else if let Some(key) = fallback {
                    self.deliver_key(key);
                }
            }
            KeyCommand::Deliver(key) => {
                // A focused scroll container keeps Left/Right/Home/End.
                if let Some(scroll) = wheel::scroll_key_for(&key)
                    && self.runtime.scroll_focused(scroll)
                {
                    self.window.request_redraw();
                } else {
                    self.deliver_key(key);
                }
            }
        }
        false
    }
}
