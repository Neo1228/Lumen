//! Form-field chrome shared by settings and dialog inputs.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::view::prelude::*;

/// Wrap a focused text field in a 3px `--ring/50` outer ring, as `input.tsx`'s
/// `focus-visible:ring-[3px] focus-visible:ring-ring/50` paints outside the 1px border.
pub(in crate::view) fn input_frame(field: El, width: f32, height: f32, radius: f32) -> El {
    let ring = row()
        .size(Size::Fixed(width + 6.0), Size::Fixed(height + 6.0))
        .absolute(-3.0, -3.0)
        .border(Color::rgba(t().ring.r, t().ring.g, t().ring.b, 128), 3.0)
        .radius(radius + 3.0);
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(ring)
        .child(field)
}

/// Shared field frame: focus ring wrapper plus role/label/value/selection/state facts.
pub(in crate::view) struct FieldFrame<'a> {
    key: &'a str,
    label: &'a str,
    width: f32,
    height: f32,
    radius: f32,
    focused: bool,
    disabled: bool,
    invalid: bool,
    required: bool,
    read_only: bool,
    role: &'a str,
    value: Option<String>,
    selection: Option<(usize, usize)>,
    child: Option<El>,
}

impl<'a> FieldFrame<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str, width: f32, height: f32) -> Self {
        Self {
            key,
            label,
            width,
            height,
            radius: 8.0,
            focused: false,
            disabled: false,
            invalid: false,
            required: false,
            read_only: false,
            role: "text",
            value: None,
            selection: None,
            child: None,
        }
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub(in crate::view) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(in crate::view) fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub(in crate::view) fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub(in crate::view) fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub(in crate::view) fn role(mut self, role: &'a str) -> Self {
        self.role = role;
        self
    }

    pub(in crate::view) fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub(in crate::view) fn selection(mut self, anchor: usize, focus: usize) -> Self {
        self.selection = Some((anchor, focus));
        self
    }

    pub(in crate::view) fn child(mut self, child: El) -> Self {
        self.child = Some(child);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let field = self
            .child
            .unwrap_or_else(|| row().size(Size::Fixed(self.width), Size::Fixed(self.height)));
        let mut access = lumen_framework::AccessInfo::default();
        if let Some(value) = self.value {
            access = access.with_value(value);
        }
        if let Some((anchor, focus)) = self.selection {
            access = access.with_selection(anchor, focus);
        }
        access = access
            .with_disabled(self.disabled)
            .with_read_only(self.read_only)
            .with_invalid(self.invalid)
            .with_required(self.required);
        let el = field
            .key(self.key)
            .role(self.role)
            .label(self.label.to_owned())
            .access(access)
            .focusable(!self.disabled)
            .size(Size::Fixed(self.width), Size::Fixed(self.height));
        if self.focused {
            input_frame(el, self.width, self.height, self.radius)
        } else {
            el
        }
    }
}

/// Shared text input backed by the runtime `El::text_input` contract (IME, caret, selection),
/// with the opaque primary selection colour and focus ring.
pub(in crate::view) struct TextInput<'a> {
    key: &'a str,
    label: &'a str,
    value: String,
    placeholder: String,
    width: f32,
    height: Option<f32>,
    font: f32,
    fill: Option<Color>,
    border: Option<Color>,
    radius: f32,
    padding: Option<Edges>,
    enabled: bool,
    invalid: bool,
    required: bool,
    on_input: Option<Box<dyn Fn(&mut State, &str) + 'static>>,
    on_submit: Option<Box<dyn Fn(&mut State, &str) + 'static>>,
}

impl<'a> TextInput<'a> {
    pub(in crate::view) fn new(
        key: &'a str,
        label: &'a str,
        value: impl Into<String>,
        width: f32,
    ) -> Self {
        Self {
            key,
            label,
            value: value.into(),
            placeholder: String::new(),
            width,
            height: None,
            font: 14.0,
            fill: None,
            border: None,
            radius: 8.0,
            padding: None,
            enabled: true,
            invalid: false,
            required: false,
            on_input: None,
            on_submit: None,
        }
    }

    pub(in crate::view) fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub(in crate::view) fn font(mut self, font: f32) -> Self {
        self.font = font;
        self
    }

    pub(in crate::view) fn fill(mut self, fill: Color) -> Self {
        self.fill = Some(fill);
        self
    }

    pub(in crate::view) fn border(mut self, border: Color) -> Self {
        self.border = Some(border);
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn padding(mut self, padding: Edges) -> Self {
        self.padding = Some(padding);
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub(in crate::view) fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub(in crate::view) fn on_input(
        mut self,
        handler: impl Fn(&mut State, &str) + 'static,
    ) -> Self {
        self.on_input = Some(Box::new(handler));
        self
    }

    pub(in crate::view) fn on_submit(
        mut self,
        handler: impl Fn(&mut State, &str) + 'static,
    ) -> Self {
        self.on_submit = Some(Box::new(handler));
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let height = self.height.unwrap_or_else(|| (self.font + 12.0).max(28.0));
        let mut input = El::text_input(
            self.key,
            self.value,
            self.font,
            crate::view::theme::fg_text(),
        )
        .label(self.label.to_owned())
        .placeholder(self.placeholder.clone())
        .selection_color(crate::view::composer::selection_fill())
        .fill(
            self.fill
                .unwrap_or_else(crate::view::settings::fields::control_fill),
        )
        .border(
            if self.invalid {
                t().destructive
            } else {
                self.border
                    .unwrap_or_else(crate::view::theme::control_border)
            },
            1.0,
        )
        .radius(self.radius)
        .size(Size::Fixed(self.width), Size::Fixed(height));
        if let Some(padding) = self.padding {
            input = input.padding(padding);
        }
        if !self.enabled {
            input = input
                .access(lumen_framework::AccessInfo::default().with_disabled(true))
                .focusable(false);
        } else if self.invalid || self.required {
            let mut access = lumen_framework::AccessInfo::default();
            if self.invalid {
                access = access.with_invalid(true);
            }
            if self.required {
                access = access.with_required(true);
            }
            input = input.access(access);
        }
        if let Some(handler) = self.on_input {
            input = input.on_input(move |s: &mut State, text: &str| handler(s, text));
        }
        if let Some(handler) = self.on_submit {
            input = input.on_submit(move |s: &mut State, text: &str| handler(s, text));
        }
        input
    }
}

/// Search input: `TextInput` with a leading search glyph and an optional clear button.
pub(in crate::view) struct SearchInput<'a> {
    inner: TextInput<'a>,
    has_value: bool,
    on_clear: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> SearchInput<'a> {
    pub(in crate::view) fn new(
        key: &'a str,
        label: &'a str,
        value: impl Into<String>,
        width: f32,
    ) -> Self {
        let value = value.into();
        let has_value = !value.is_empty();
        Self {
            inner: TextInput::new(key, label, value, (width - 44.0).max(40.0))
                .placeholder(label)
                .height(32.0)
                .padding(Edges::xy(8.0, 0.0)),
            has_value,
            on_clear: None,
        }
    }

    pub(in crate::view) fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.inner = self.inner.placeholder(placeholder);
        self
    }

    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.inner = self.inner.height(height);
        self
    }

    pub(in crate::view) fn on_input(
        mut self,
        handler: impl Fn(&mut State, &str) + 'static,
    ) -> Self {
        self.inner = self.inner.on_input(handler);
        self
    }

    pub(in crate::view) fn on_submit(
        mut self,
        handler: impl Fn(&mut State, &str) + 'static,
    ) -> Self {
        self.inner = self.inner.on_submit(handler);
        self
    }

    pub(in crate::view) fn on_clear(mut self, handler: impl Fn(&mut State) + 'static) -> Self {
        self.on_clear = Some(Box::new(handler));
        self
    }

    pub(in crate::view) fn build(self, state: &State) -> El {
        let key = self.inner.key;
        let width = self.inner.width + 44.0;
        let height = self.inner.height.unwrap_or(32.0);
        let mut row_el = row()
            .key(key)
            .role("searchbox")
            .label(self.inner.label.to_owned())
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(
                self.inner
                    .fill
                    .unwrap_or_else(crate::view::settings::fields::control_fill),
            )
            .border(
                self.inner
                    .border
                    .unwrap_or_else(crate::view::theme::control_border),
                1.0,
            )
            .radius(self.inner.radius)
            .padding(Edges::xy(10.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .child(El::icon(
                crate::icons::svg(crate::icons::AppIcon::Search),
                14.0,
                crate::view::theme::muted(),
            ))
            .child(self.inner.build());
        if self.has_value
            && let Some(clear) = self.on_clear
        {
            let hovered = crate::view::widgets::is_hovered(state, &format!("{key}.clear"));
            row_el = row_el.child(
                row()
                    .button(format!("{key}.clear"), "Clear search")
                    .size(Size::Fixed(22.0), Size::Fixed(22.0))
                    .radius(6.0)
                    .fill(if hovered {
                        crate::theme_tokens::fg_u8(18)
                    } else {
                        Color::TRANSPARENT
                    })
                    .center()
                    .on_press(move |s: &mut State| clear(s))
                    .child(El::icon(
                        crate::icons::svg(crate::icons::AppIcon::Close),
                        12.0,
                        crate::view::theme::muted(),
                    )),
            );
        }
        row_el
    }
}

/// A labelled field row: title, control, optional help or error line.
pub(in crate::view) struct FieldRow {
    label: String,
    field: El,
    help: Option<String>,
    error: Option<String>,
    width: f32,
}

impl FieldRow {
    pub(in crate::view) fn new(label: impl Into<String>, field: El, width: f32) -> Self {
        Self {
            label: label.into(),
            field,
            help: None,
            error: None,
            width,
        }
    }

    pub(in crate::view) fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub(in crate::view) fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let mut block = col()
            .size(Size::Grow(1.0), Size::Auto)
            .gap(6.0)
            .child(crate::view::widgets::fixed_label_medium(
                &self.label,
                crate::view::theme::FS_SMALL,
                crate::view::theme::fg_body(),
                16.0,
            ))
            .child(self.field);
        if let Some(error) = self.error {
            block = block.child(crate::view::widgets::fixed_label(
                &error,
                crate::view::theme::FS_SMALL,
                t().destructive,
                16.0,
            ));
        } else if let Some(help) = self.help {
            block = block.child(crate::view::widgets::fixed_label(
                &help,
                crate::view::theme::FS_CAPTION,
                crate::view::theme::muted(),
                16.0,
            ));
        }
        let _ = self.width;
        block
    }
}
