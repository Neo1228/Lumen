//! The scripted input of the frame timing instrument, for repeatable runs against a real window.
//! On only when both `LUMEN_FRAME_STATS` and `LUMEN_FRAME_SCRIPT=<file>` are set. A thread sends
//! each action to the event loop at its time, so the loop sleeps and wakes as it does for the
//! user's input. The script is `{"steps": [...]}`; see `docs/development/performance.md`.

use std::time::{Duration, Instant};

use serde_json::Value;
use winit::event_loop::EventLoopProxy;

use crate::KeyInput;
use crate::window::wheel::WheelDelta;
use crate::window::{UserEvent, WindowState};

/// Most actions one script may expand to.
const MAX_ACTIONS: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Typed text, delivered as one key press.
    Text(String),
    Key(KeyInput),
    /// Press and release on the element with this key.
    Click(String),
    /// A wheel turn at a point given as fractions of the window.
    Wheel {
        at: (f32, f32),
        dy: f32,
    },
    /// Ask the system for this window size, in logical px.
    Resize(f32, f32),
    /// End the section being recorded and begin this one (empty: record nothing).
    Section(String),
    Quit,
}

/// The actions of a script, each with the pause before it.
pub(crate) fn parse(text: &str) -> Result<Vec<(Duration, Action)>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut actions = Vec::new();
    let mut pause = Duration::ZERO;
    steps(&value, &mut pause, &mut actions)?;
    Ok(actions)
}

fn steps(
    value: &Value,
    pause: &mut Duration,
    actions: &mut Vec<(Duration, Action)>,
) -> Result<(), String> {
    let list = value["steps"].as_array().ok_or("no \"steps\" list")?;
    for step in list {
        let every = Duration::from_millis(step["every_ms"].as_u64().unwrap_or(0));
        let mut push = |pause: &mut Duration, action| {
            if actions.len() >= MAX_ACTIONS {
                return Err("too many actions".to_owned());
            }
            actions.push((std::mem::replace(pause, every), action));
            Ok(())
        };
        if let Some(ms) = step["wait_ms"].as_u64() {
            *pause += Duration::from_millis(ms);
        } else if let Some(text) = step["type"].as_str() {
            for letter in text.chars() {
                push(pause, Action::Text(letter.to_string()))?;
            }
        } else if let Some(name) = step["key"].as_str() {
            let key = crate::headless::key_named(name).ok_or_else(|| format!("no key {name}"))?;
            push(pause, Action::Key(key))?;
        } else if let Some(key) = step["click"].as_str() {
            push(pause, Action::Click(key.to_owned()))?;
        } else if let Some(wheel) = step.get("wheel") {
            let number = |value: &Value| value.as_f64().ok_or("wheel needs \"at\" and \"dy\"");
            let at = (
                number(&wheel["at"][0])? as f32,
                number(&wheel["at"][1])? as f32,
            );
            let dy = number(&wheel["dy"])? as f32;
            for _ in 0..step["count"].as_u64().unwrap_or(1) {
                push(pause, Action::Wheel { at, dy })?;
            }
        } else if let Some([width, height]) = step["resize"].as_array().map(Vec::as_slice) {
            let size = |value: &Value| value.as_f64().ok_or("resize needs two numbers");
            let (width, height) = (size(width)? as f32, size(height)? as f32);
            push(pause, Action::Resize(width, height))?;
        } else if let Some(name) = step["section"].as_str() {
            push(pause, Action::Section(name.to_owned()))?;
        } else if step["quit"].as_bool() == Some(true) {
            push(pause, Action::Quit)?;
        } else if let Some(times) = step["repeat"].as_u64() {
            for _ in 0..times.min(MAX_ACTIONS as u64) {
                steps(step, pause, actions)?;
            }
        } else {
            return Err(format!("unknown step {step}"));
        }
    }
    Ok(())
}

/// Start the script thread when the environment names a script.
pub(super) fn start(proxy: EventLoopProxy<UserEvent>) {
    #[expect(
        clippy::disallowed_methods,
        reason = "a framework switch, not a login variable"
    )]
    let path = std::env::var_os("LUMEN_FRAME_SCRIPT");
    let Some(path) = path else {
        return;
    };
    let script = std::fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| parse(&text));
    let actions = script.unwrap_or_else(|error| {
        eprintln!("frame script {}: {error}", path.to_string_lossy());
        vec![(Duration::ZERO, Action::Quit)]
    });
    std::thread::spawn(move || {
        for (pause, action) in actions {
            std::thread::sleep(pause);
            if proxy
                .send_event(UserEvent::Drive(action, Instant::now()))
                .is_err()
            {
                return;
            }
        }
    });
}

impl<S: 'static> WindowState<S> {
    /// Apply one scripted action sent at `sent`, on the paths the matching window events take.
    pub(super) fn drive(&mut self, action: Action, sent: Instant) {
        if self.probe.is_none() {
            return;
        }
        let began = Instant::now();
        let is_key = matches!(action, Action::Text(_) | Action::Key(_));
        match action {
            Action::Text(text) => self.deliver_key(KeyInput::Text(text)),
            Action::Key(key) => self.deliver_key(key),
            Action::Click(key) => {
                let Some((x, y)) = self.runtime.find(&key) else {
                    eprintln!("frame script: no element {key}");
                    return;
                };
                // The handlers take the physical position, as the system reports it.
                let scale = self.scale();
                self.cursor_moved(x * scale, y * scale);
                self.pointer_down();
                self.pointer_up();
            }
            Action::Wheel { at, dy } => {
                let (width, height) = self.runtime.size();
                let scale = self.scale();
                self.cursor_moved(width * at.0 * scale, height * at.1 * scale);
                self.wheel(WheelDelta { dx: 0.0, dy });
            }
            Action::Resize(width, height) => {
                let size = winit::dpi::LogicalSize::new(width, height);
                let _ = self.window.request_inner_size(size);
            }
            Action::Section(name) => {
                if let Some(probe) = &mut self.probe {
                    probe.section(&name);
                }
                return;
            }
            Action::Quit => {
                self.close_requested = true;
                return;
            }
        }
        if let Some(probe) = &mut self.probe {
            probe.input(began.elapsed());
            if is_key {
                probe.key(sent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_attach_to_the_action_that_follows() {
        let script = r#"{"steps": [
            {"wait_ms": 500}, {"section": "typing"}, {"type": "ab", "every_ms": 80},
            {"repeat": 2, "steps": [{"key": "Escape", "every_ms": 30}]},
            {"wheel": {"at": [0.5, 0.25], "dy": -40}, "count": 2, "every_ms": 8}, {"quit": true}
        ]}"#;
        let ms = Duration::from_millis;
        let text = |letter: &str| Action::Text(letter.to_owned());
        let wheel = Action::Wheel {
            at: (0.5, 0.25),
            dy: -40.0,
        };
        let escape = Action::Key(KeyInput::Escape);
        assert_eq!(
            parse(script).unwrap(),
            vec![
                (ms(500), Action::Section("typing".to_owned())),
                (ms(0), text("a")),
                (ms(80), text("b")),
                (ms(80), escape.clone()),
                (ms(30), escape),
                (ms(30), wheel.clone()),
                (ms(8), wheel),
                (ms(8), Action::Quit),
            ]
        );
    }

    #[test]
    fn a_script_with_an_unknown_step_is_refused() {
        assert!(parse(r#"{"steps": [{"jump": 1}]}"#).is_err());
        assert!(parse(r#"{"steps": [{"key": "Hyper"}]}"#).is_err());
        assert!(parse("[]").is_err());
    }
}
