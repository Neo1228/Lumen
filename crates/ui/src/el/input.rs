//! Text input and event handler builders.

use super::*;

impl El {
    /// A single-line editable text field (role `textbox`, focusable).
    ///
    /// The runtime owns caret, selection, IME composition, scroll and undo by
    /// `key`; `value` is the app's copy. Typing, caret keys, clipboard,
    /// selection by pointer, double/triple click, drag-and-drop of selected
    /// text and IME composition all work through [`crate::Runtime`], and
    /// [`El::on_input`] / [`El::on_submit`] report changes. The key is required.
    pub fn text_input(
        key: impl Into<String>,
        value: impl Into<String>,
        size: f32,
        color: Color,
    ) -> Self {
        let line = (size * TEXT_LINE_HEIGHT_RATIO).ceil();
        let mut el = Self {
            kind: NodeKind::Input(InputSpec {
                value: value.into(),
                placeholder: String::new(),
                size,
                color,
                placeholder_color: color.alpha(110),
                selection_color: Color::rgba(115, 115, 115, 77),
                mono: false,
                weight: FontWeight::Regular,
            }),
            style: Style {
                width: Size::Grow(1.0),
                height: Size::Fixed(line + 2.0 * TEXT_INPUT_PAD_Y_PX),
                padding: Edges::xy(TEXT_INPUT_PAD_X_PX, 0.0),
                ..Style::default()
            },
            children: Vec::new(),
            key: None,
            role: Some(Arc::from("textbox")),
            label: None,
            checked: None,
            focusable: true,
            access: None,
            handlers: Vec::new(),
        };
        el.key = Some(Arc::from(key.into()));
        el
    }

    /// Hint shown while the field is empty (also its accessible label when none is set).
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        if let NodeKind::Input(spec) = &mut self.kind {
            spec.placeholder = placeholder.into();
        }
        self
    }

    /// Text input: colour of the selection highlight.
    pub fn selection_color(mut self, color: Color) -> Self {
        if let NodeKind::Input(spec) = &mut self.kind {
            spec.selection_color = color;
        }
        self
    }

    /// Called with the new value after the user changed a text input.
    pub fn on_input<S: 'static>(mut self, handler: impl Fn(&mut S, &str) + 'static) -> Self {
        let callback: TextHandler<S> = Box::new(handler);
        self.handlers.push(Handler {
            kind: HandlerKind::Input,
            func: Box::new(callback),
        });
        self
    }

    /// Called with `1` or `-1` when assistive technology increments or
    /// decrements this element (sliders, spin buttons).
    pub fn on_adjust<S: 'static>(mut self, handler: impl Fn(&mut S, i32) + 'static) -> Self {
        let callback: AdjustHandler<S> = Box::new(handler);
        self.handlers.push(Handler {
            kind: HandlerKind::Adjust,
            func: Box::new(callback),
        });
        self
    }

    /// Called with the value when Enter is pressed in a text input.
    pub fn on_submit<S: 'static>(mut self, handler: impl Fn(&mut S, &str) + 'static) -> Self {
        let callback: TextHandler<S> = Box::new(handler);
        self.handlers.push(Handler {
            kind: HandlerKind::Submit,
            func: Box::new(callback),
        });
        self
    }

    /// Run `handler` on the app state when the element is pressed.
    pub fn on_press<S: 'static>(mut self, handler: impl Fn(&mut S) + 'static) -> Self {
        let callback: Box<dyn Fn(&mut S)> = Box::new(handler);
        self.handlers.push(Handler {
            kind: HandlerKind::Press,
            func: Box::new(callback),
        });
        self
    }
}
