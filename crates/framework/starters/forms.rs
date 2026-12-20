//! Form controls on Lumen: a text input (IME composition, selection, clipboard,
//! drag-and-drop of text), a listbox, a slider and a live status line, with a
//! real accessibility tree behind them. Run the `forms` target in
//! `crates/framework/Cargo.toml` to open the window; `-- --a11y` prints the hit targets; `scripts/axprobe.swift`
//! dumps what macOS accessibility sees.

#![forbid(unsafe_code)]

use lumen_framework::{
    AccessInfo, AppSpec, Color, Cx, El, FocusRequest, KeyInput, Live, Size, col, row, text, tok,
    type_,
};

#[derive(Default)]
struct State {
    name: String,
    model: usize,
    volume: i32,
    status: String,
    focus: Option<String>,
    want_focus: Option<&'static str>,
}

const MODELS: [&str; 3] = ["Fast", "Balanced", "Deep"];

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let options = MODELS.iter().enumerate().map(|(index, name)| {
        row()
            .key(format!("model.{index}"))
            .role("option")
            .label(*name)
            .checked(s.model == index)
            .focusable(true)
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .padding(lumen_framework::Edges::xy(8.0, 0.0))
            .fill(if s.model == index {
                t.control_off
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.model = index;
                s.status = format!("Model {}", MODELS[index]);
            })
            .child(text(*name).color(t.text))
    });
    col()
        .w_full()
        .h_full()
        .gap(14.0)
        .padding(lumen_framework::Edges::all(20.0))
        .fill(t.bg)
        .child(text("Profile").font(type_::TITLE).color(t.text))
        .child(
            El::text_input("name", s.name.clone(), 14.0, t.text)
                .label("Name")
                .placeholder("Your name")
                .fill(t.control_off)
                .radius(6.0)
                .on_input(|s: &mut State, value: &str| s.name = value.to_owned())
                .on_submit(|s: &mut State, value: &str| {
                    s.status = format!("Saved {value}");
                    s.want_focus = Some("model.0");
                }),
        )
        .child(
            col()
                .key("models")
                .role("listbox")
                .label("Model")
                .size(Size::Grow(1.0), Size::Fixed(84.0))
                .children(options),
        )
        .child(
            row()
                .key("volume")
                .role("slider")
                .label("Volume")
                .focusable(true)
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .access(AccessInfo::default().with_numeric(f64::from(s.volume), 0.0, 100.0, 5.0))
                .on_adjust(|s: &mut State, direction| {
                    s.volume = (s.volume + direction * 5).clamp(0, 100);
                    s.status = format!("Volume {}", s.volume);
                })
                .child(text(format!("Volume {}", s.volume)).color(t.text)),
        )
        .child(
            row()
                .key("status")
                .role("status")
                .label(s.status.clone())
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .access(AccessInfo::default().with_live(Live::Polite))
                .child(text(s.status.clone()).color(t.text)),
        )
}

fn on_key(s: &mut State, key: KeyInput) {
    // Arrow keys move the slider when it has focus.
    if s.focus.as_deref() == Some("volume") {
        match key {
            KeyInput::Left => s.volume = (s.volume - 5).max(0),
            KeyInput::Right => s.volume = (s.volume + 5).min(100),
            _ => {}
        }
    }
}

fn main() {
    lumen_framework::run(
        AppSpec::new("Lumen forms", (420.0, 420.0), State::default, view)
            .description("text input, listbox, slider and live status")
            .on_key(on_key)
            .on_focus_change(|s, key| s.focus = key.map(str::to_owned))
            .focus_request(|s| {
                s.want_focus
                    .take()
                    .map(|key| FocusRequest::Key(key.to_owned()))
            }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_framework::{Env, ImeEvent, Runtime};

    #[test]
    fn typing_korean_then_enter_moves_focus_into_the_list() {
        let mut rt = Runtime::new(State::default(), view, (420.0, 420.0), Env::default());
        rt.frame(0.0);
        assert!(rt.request_focus("name"));
        for event in [
            ImeEvent::Preedit {
                text: "ㅎ".into(),
                cursor: None,
            },
            ImeEvent::Preedit {
                text: "한".into(),
                cursor: None,
            },
            ImeEvent::Commit("한".into()),
            ImeEvent::Preedit {
                text: "ㄱ".into(),
                cursor: None,
            },
            ImeEvent::Preedit {
                text: "글".into(),
                cursor: None,
            },
            ImeEvent::Commit("글".into()),
        ] {
            assert!(rt.input_ime(&event));
            rt.frame(0.0);
        }
        assert_eq!(rt.state().name, "한글");
        assert!(rt.input_key(&KeyInput::Enter));
        rt.frame(0.0);
        assert_eq!(rt.state().status, "Saved 한글");
        assert_eq!(rt.state().want_focus, Some("model.0"));
        assert!(rt.request_focus("model.0"));
        assert_eq!(rt.focused_key(), Some("model.0"));
    }
}
