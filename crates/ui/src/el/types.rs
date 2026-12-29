//! Node kinds, specs and event handler types.

use super::*;

/// The event an element handler reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerKind {
    /// The element was pressed (pointer click or keyboard activation).
    Press,
    /// A text input's value changed through the user (typing, paste, cut, drop).
    Input,
    /// Enter pressed in a text input.
    Submit,
    /// Increment (`+1`) or decrement (`-1`) from assistive tech or the keyboard.
    Adjust,
}

/// Callback of an adjust handler: state and the direction (`1` or `-1`).
pub(crate) type AdjustHandler<S> = Box<dyn Fn(&mut S, i32)>;

/// Callback of an input/submit handler: state and the field's value.
pub(crate) type TextHandler<S> = Box<dyn Fn(&mut S, &str)>;

pub(crate) struct Handler {
    pub(crate) kind: HandlerKind,
    pub(crate) func: Box<dyn Any>,
}

/// An SVG icon: its source and tint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconSpec {
    pub source: &'static str,
    pub color: Color,
}

/// Content and look of a [`El::text_input`] field.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct InputSpec {
    /// The value the app wants shown. The runtime keeps the editing state
    /// (caret, selection, composition, undo) and takes this value over only
    /// when the view returns a different value than last time *and* it differs
    /// from the text in the field. An app that mirrors `on_input` into its
    /// state therefore never disturbs the caret; one that changes the value
    /// itself (clear button, formatting) replaces the text.
    pub value: String,
    pub placeholder: String,
    pub size: f32,
    pub color: Color,
    pub placeholder_color: Color,
    pub selection_color: Color,
    pub mono: bool,
    pub weight: FontWeight,
}

/// What an element is and draws.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    /// A box that lays out its children.
    Container,
    /// A text run, see [`El::text`].
    Text(TextSpec),
    /// An editable single line, see [`El::text_input`].
    Input(InputSpec),
    /// A decoded raster image, see [`El::image`].
    Image(Arc<Image>),
    /// A group of children exposed as one accessibility node, see
    /// [`El::accessible_tree`].
    AccessTree(AccessTreeSpec),
    /// An SVG icon, see [`El::icon`].
    Icon(IconSpec),
    /// A one-pixel separator line, see [`El::divider`].
    Divider,
}
