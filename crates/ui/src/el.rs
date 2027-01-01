mod builders;
mod input;
mod types;
pub(crate) use self::types::{AdjustHandler, Handler, TextHandler};
pub use self::types::{HandlerKind, IconSpec, InputSpec, NodeKind};
use crate::access::{AccessInfo, AccessTreeSpec};
use crate::geometry::{Align, Anchor, Color, Direction, Edges, Justify, Motion, Position, Size};
use crate::image::Image;
use crate::scroll::{Overflow, ScrollbarStyle};
use crate::style::{
    FontWeight, Style, TEXT_INPUT_PAD_X_PX, TEXT_INPUT_PAD_Y_PX, TextSpec,
};
use crate::theme::{Theme, type_};
use std::any::Any;
use std::sync::Arc;

/// Deepest nesting the runtime lays out and walks. Containers at this depth
/// keep their own paint and hit target but their children are skipped, so a
/// pathological (or generated) tree can never overflow the stack of a 2 MiB
/// thread: a debug-build layout level costs about 5 KiB. Real views nest 10-60.
pub const MAX_TREE_DEPTH: usize = 256;

/// One node of the view tree. Builder methods take and return `El` by value;
/// an element that is built but never attached to a parent is a bug.
#[must_use = "an `El` does nothing until it is added to a parent or returned from `view`"]
pub struct El {
    pub kind: NodeKind,
    pub style: Style,
    pub children: Vec<El>,
    /// Shared strings: a scene rebuild copies these into every hit target, so
    /// a clone is a reference-count bump instead of an allocation.
    pub key: Option<Arc<str>>,
    pub role: Option<Arc<str>>,
    pub label: Option<Arc<str>>,
    pub checked: Option<bool>,
    pub focusable: bool,
    /// Value, selection, range, live region ... (see [`AccessInfo`]).
    pub access: Option<Arc<AccessInfo>>,
    pub(crate) handlers: Vec<Handler>,
}

impl std::fmt::Debug for El {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("El")
            .field("kind", &self.kind)
            .field("key", &self.key)
            .field("role", &self.role)
            .field("children", &self.children.len())
            .field("handlers", &self.handlers.len())
            .finish_non_exhaustive()
    }
}

impl El {
    /// A container laying out its children along `direction`.
    pub fn container(direction: Direction) -> Self {
        Self {
            kind: NodeKind::Container,
            style: Style {
                direction,
                ..Style::default()
            },
            children: Vec::new(),
            key: None,
            role: None,
            label: None,
            checked: None,
            focusable: false,
            access: None,
            handlers: Vec::new(),
        }
    }

    /// An accessibility group around `children`: they lay out as if they were
    /// direct children of this element, while assistive technology sees one
    /// group node with the children as its accessible children.
    pub fn accessible_tree(children: Vec<El>) -> Self {
        Self {
            kind: NodeKind::AccessTree(AccessTreeSpec),
            style: Style::default(),
            children,
            key: None,
            role: Some(Arc::from("group")),
            label: None,
            checked: None,
            focusable: false,
            access: None,
            handlers: Vec::new(),
        }
    }

    /// A container that lays its children out left to right.
    pub fn row() -> Self {
        Self::container(Direction::Row)
    }

    /// A container that lays its children out top to bottom.
    pub fn column() -> Self {
        Self::container(Direction::Column)
    }

    /// A single-line text run of `size` px that grows to the available width.
    pub fn text(content: impl Into<String>, size: f32, color: Color) -> Self {
        let content = content.into();
        let size = crate::scale::drawn_size(&content, size);
        Self {
            kind: NodeKind::Text(TextSpec {
                content,
                size,
                color,
                mono: false,
                no_ligatures: false,
                family: None,
                weight: FontWeight::Regular,
                italic: false,
                wrap: false,
                max_lines: 0,
                ellipsis: false,
            }),
            style: Style {
                width: Size::Grow(1.0),
                height: Size::Fixed(crate::scale::line_height(size)),
                ..Style::default()
            },
            children: Vec::new(),
            key: None,
            role: None,
            label: None,
            checked: None,
            focusable: false,
            access: None,
            handlers: Vec::new(),
        }
    }
}

/// Dropping a tree is iterative: the derived recursive drop would overflow the
/// stack on a chain tens of thousands of nodes deep, long before the layout cap.
///
/// Only child lists (a `Vec` header each) are queued, never the elements: an `El` is several
/// hundred bytes, and a view is dropped on every commit. A node whose children are all leaves
/// allocates nothing.
impl Drop for El {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        detach_child_lists(&mut self.children, &mut pending);
        while let Some(mut list) = pending.pop() {
            detach_child_lists(&mut list, &mut pending);
            // `list` drops here: none of its elements has children any more.
        }
    }
}

/// Move the non-empty child list of every element of `nodes` onto `pending`.
fn detach_child_lists(nodes: &mut [El], pending: &mut Vec<Vec<El>>) {
    pending.extend(
        nodes
            .iter_mut()
            .filter(|node| !node.children.is_empty())
            .map(|node| std::mem::take(&mut node.children)),
    );
}

/// An empty column; the usual root of a view.
pub fn el() -> El {
    El::column()
}

/// An empty column.
pub fn col() -> El {
    El::column()
}

/// An empty row.
pub fn row() -> El {
    El::row()
}

/// Body text in the dark theme's text colour; recolour with [`El::color`].
pub fn text(content: impl Into<String>) -> El {
    El::text(content, type_::BODY, Theme::dark().text)
}
