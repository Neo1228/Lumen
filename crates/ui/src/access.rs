//! Accessibility facts an element carries beyond key, role, label and checked.

/// Politeness of a live region: how urgently assistive tech announces a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// Announced when the user is idle (status text, progress).
    Polite,
    /// Announced at once (errors, alerts).
    Assertive,
}

/// Value of a slider, spin button or progress bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumericValue {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// Amount one increment/decrement action changes the value by.
    pub step: f64,
}

/// Where one painted line of a text value sits, so that assistive technology
/// can draw the caret and follow the line.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    /// Bytes of the value on this line, its break included.
    pub range: std::ops::Range<usize>,
    /// Element the offsets are measured from; the carrying element when `None`.
    pub anchor: Option<String>,
    pub x: f32,
    pub y: f32,
    pub h: f32,
}

/// The painted lines of a text value and the face they are drawn in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLines {
    pub lines: Vec<TextLine>,
    pub font_size: f32,
    pub mono: bool,
    pub family: Option<String>,
    /// The value is only the visible part of a longer text: assistive
    /// technology may read it but not replace it.
    pub window: bool,
    /// Typing goes here although the app, not the runtime, holds the focus.
    pub holds_caret: bool,
}

/// Extra accessibility state of an element (`El::access`).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AccessInfo {
    /// Text value: what a textbox holds, or the text of a slider.
    pub value: Option<String>,
    /// Selection inside `value` as byte offsets `(anchor, focus)` on grapheme
    /// boundaries. Equal offsets are a caret.
    pub selection: Option<(usize, usize)>,
    /// Numeric value with its range and step.
    pub numeric: Option<NumericValue>,
    /// The element is a live region: changes of its label or value are announced.
    pub live: Option<Live>,
    /// Longer help text.
    pub description: Option<String>,
    /// Disclosure state of a menu button, combo box or tree item.
    pub expanded: Option<bool>,
    /// The element exists but cannot be used.
    pub disabled: bool,
    /// A text value that is shown but cannot be edited.
    pub read_only: bool,
    /// More than one line of text.
    pub multiline: bool,
    /// Heading level (1 is the top level) of an element with role `heading`.
    pub heading_level: Option<u8>,
    /// Where keyboard focus starts when the dialog holding this element opens
    /// and the dialog has no text field: the safe action, never a destructive one.
    pub initial_focus: bool,
    /// Whether this dialog blocks interaction with the surfaces behind it (ARIA `aria-modal`).
    pub modal: bool,
    /// Selected state of a tab, option or row (ARIA `aria-selected`); not a toggle.
    pub selected: Option<bool>,
    /// Toggle-button pressed state (ARIA `aria-pressed`); unlike `checked` a button can be a toggle.
    pub pressed: Option<bool>,
    /// The element marks the current item of its set, e.g. the open rail page (`aria-current`).
    pub current: bool,
    /// Kind of popup the element opens: `menu`, `listbox` or `dialog` (`aria-haspopup`).
    pub popup: Option<&'static str>,
    /// The value fails validation (`aria-invalid`).
    pub invalid: bool,
    /// The user must provide a value (`aria-required`).
    pub required: bool,
    /// The app scrolls this element itself, a page at a time (PageUp and PageDown).
    pub paged_scroll: bool,
    /// The app's wheel handler scrolls what is under this element.
    pub wheel_scroll: bool,
    /// Line boxes of `value`; runs follow them instead of the line breaks.
    pub text_lines: Option<TextLines>,
}

impl AccessInfo {
    /// Take the keyboard focus when the surrounding dialog opens.
    #[must_use]
    pub const fn with_initial_focus(mut self) -> Self {
        self.initial_focus = true;
        self
    }

    /// Offer assistive technology page-up and page-down on an element the app scrolls.
    #[must_use]
    pub const fn with_paged_scroll(mut self) -> Self {
        self.paged_scroll = true;
        self
    }

    /// Offer assistive technology scrolling that acts like the wheel over
    /// this element.
    #[must_use]
    pub const fn with_wheel_scroll(mut self) -> Self {
        self.wheel_scroll = true;
        self
    }

    /// Line boxes of the text value.
    #[must_use]
    pub fn with_text_lines(mut self, lines: TextLines) -> Self {
        self.text_lines = Some(lines);
        self
    }

    /// A text value.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Selection (`anchor`, `focus`) as byte offsets into the value.
    #[must_use]
    pub const fn with_selection(mut self, anchor: usize, focus: usize) -> Self {
        self.selection = Some((anchor, focus));
        self
    }

    /// Numeric value, range and step.
    #[must_use]
    pub const fn with_numeric(mut self, value: f64, min: f64, max: f64, step: f64) -> Self {
        self.numeric = Some(NumericValue {
            value,
            min,
            max,
            step,
        });
        self
    }

    /// Mark as live region.
    #[must_use]
    pub const fn with_live(mut self, live: Live) -> Self {
        self.live = Some(live);
        self
    }

    /// Help text.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Disclosure state.
    #[must_use]
    pub const fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Disabled state.
    #[must_use]
    pub const fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Heading level, clamped to 1..=6.
    #[must_use]
    pub fn with_heading_level(mut self, level: u8) -> Self {
        self.heading_level = Some(level.clamp(1, 6));
        self
    }

    /// Multi-line text value.
    #[must_use]
    pub const fn with_multiline(mut self, multiline: bool) -> Self {
        self.multiline = multiline;
        self
    }

    /// Modal dialog flag.
    #[must_use]
    pub const fn with_modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    /// Selected state (tabs, options, rows) without toggle semantics.
    #[must_use]
    pub const fn with_selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Toggle-button pressed state (ARIA `aria-pressed`).
    #[must_use]
    pub const fn with_pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }

    /// Mark as the current item of its set.
    #[must_use]
    pub const fn with_current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// The element opens a menu.
    #[must_use]
    pub const fn with_menu_popup(mut self) -> Self {
        self.popup = Some("menu");
        self
    }

    /// Validation failure state.
    #[must_use]
    pub const fn with_invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Required field.
    #[must_use]
    pub const fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
}

/// Marker of an [`crate::El::accessible_tree`] wrapper: its children are laid
/// out normally and the wrapper itself becomes one accessibility group node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessTreeSpec;
