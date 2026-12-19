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
    /// Whether this dialog blocks interaction with the surfaces behind it (ARIA `aria-modal`).
    pub modal: bool,
}

impl AccessInfo {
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

    /// Read-only text value.
    #[must_use]
    pub const fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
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
}

/// Marker of an [`crate::El::accessible_tree`] wrapper: its children are laid
/// out normally and the wrapper itself becomes one accessibility group node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessTreeSpec;
