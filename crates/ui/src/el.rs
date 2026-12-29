use crate::access::{AccessInfo, AccessTreeSpec};
use crate::geometry::{Align, Anchor, Color, Direction, Edges, Justify, Motion, Position, Size};
use crate::image::Image;
use crate::scroll::{Overflow, ScrollbarStyle};
use crate::style::{
    FontWeight, Style, TEXT_INPUT_PAD_X_PX, TEXT_INPUT_PAD_Y_PX, TEXT_LINE_HEIGHT_RATIO, TextSpec,
};
use crate::theme::{Theme, type_};
use std::any::Any;
use std::sync::Arc;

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
        Self {
            kind: NodeKind::Text(TextSpec {
                content: content.into(),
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
                height: Size::Fixed((size * TEXT_LINE_HEIGHT_RATIO).ceil()),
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

    /// Like [`El::text`] in the monospace face.
    pub fn mono(content: impl Into<String>, size: f32, color: Color) -> Self {
        let mut el = Self::text(content, size, color);
        if let NodeKind::Text(spec) = &mut el.kind {
            spec.mono = true;
            spec.no_ligatures = true;
        }
        el
    }

    /// Shape text with ligatures and contextual alternates on or off.
    pub fn ligatures(mut self, enabled: bool) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.no_ligatures = !enabled;
        }
        self
    }

    /// Name the font family of a text element. Unknown names fall back to the
    /// default mono or proportional face in the renderer.
    pub fn font_family(mut self, family: impl Into<Arc<str>>) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.family = Some(family.into());
        }
        self
    }

    /// Native SVG icon painted through the renderer's icon pipeline.
    pub fn icon(source: &'static str, size: f32, color: Color) -> Self {
        Self {
            kind: NodeKind::Icon(IconSpec { source, color }),
            style: Style {
                width: Size::Fixed(size),
                height: Size::Fixed(size),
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

    /// A raster image drawn into the element's box (scaled, not cropped).
    /// Size it with the usual builders; the default is its pixel size.
    /// Give it a label when it carries meaning: it is exposed as an image.
    pub fn image(image: Arc<Image>) -> Self {
        let (w, h) = (image.width() as f32, image.height() as f32);
        Self {
            kind: NodeKind::Image(image),
            style: Style {
                width: Size::Fixed(w),
                height: Size::Fixed(h),
                ..Style::default()
            },
            children: Vec::new(),
            key: None,
            role: Some(Arc::from("image")),
            label: None,
            checked: None,
            focusable: false,
            access: None,
            handlers: Vec::new(),
        }
    }

    /// Resize an icon (or any element) to a `size` px square.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.style.width = Size::Fixed(size);
        self.style.height = Size::Fixed(size);
        self
    }

    /// Text: font weight.
    pub fn weight(mut self, weight: FontWeight) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.weight = weight;
        }
        self
    }

    /// Italic text (synthetic 14 degree slant on faces without an italic).
    pub fn italic(mut self) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.italic = true;
        }
        self
    }

    /// Text: bold weight.
    pub fn bold(self) -> Self {
        self.weight(FontWeight::Bold)
    }

    /// Text: semi-bold weight.
    pub fn semibold(self) -> Self {
        self.weight(FontWeight::SemiBold)
    }

    /// Text: medium weight.
    pub fn medium(self) -> Self {
        self.weight(FontWeight::Medium)
    }

    /// A one-pixel line across the available width.
    pub fn divider() -> Self {
        Self {
            kind: NodeKind::Divider,
            style: Style {
                width: Size::Grow(1.0),
                height: Size::Fixed(1.0),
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

    /// An empty element that grows to fill the free space of its parent.
    pub fn spacer() -> Self {
        Self {
            kind: NodeKind::Container,
            style: Style {
                width: Size::Grow(1.0),
                height: Size::Grow(1.0),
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

    /// Stable identity of the element: hover, focus, scroll and text-editing state follow it
    /// across rebuilds, and tests and hosts address the element by it.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(Arc::from(key.into()));
        self
    }

    /// The accessibility role of this element; an [`El::accessible_tree`]
    /// defaults to `group`.
    pub fn role(mut self, role: impl Into<String>) -> Self {
        self.role = Some(Arc::from(role.into()));
        self
    }

    /// Mark as a heading of `level` (1..=6): role `heading` plus the level fact.
    /// Keeps other access facts already set.
    pub fn heading(mut self, level: u8) -> Self {
        let mut access = self.access.as_deref().cloned().unwrap_or_default();
        access = access.with_heading_level(level);
        self.access = Some(Arc::new(access));
        self.role("heading")
    }

    /// The accessible name of the element.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(Arc::from(label.into()));
        self
    }

    /// Expose a checked state (checkbox, switch, radio).
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Expose a toggle-button pressed state (`aria-pressed`).
    pub fn pressed(mut self, pressed: bool) -> Self {
        let mut access = self.access.as_deref().cloned().unwrap_or_default();
        access = access.with_pressed(pressed);
        self.access = Some(Arc::new(access));
        self
    }

    /// Expose a selected state for tabs, options and rows (`aria-selected`).
    pub fn selected(mut self, selected: bool) -> Self {
        let mut access = self.access.as_deref().cloned().unwrap_or_default();
        access = access.with_selected(selected);
        self.access = Some(Arc::new(access));
        self
    }

    /// Whether keyboard navigation (Tab) can focus the element.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Accessibility value, selection, range, live-region and state facts.
    pub fn access(mut self, access: AccessInfo) -> Self {
        self.access = Some(Arc::new(access));
        self
    }

    /// Mark a dialog as modal: it blocks the surfaces behind it. Keeps other access facts.
    pub fn modal(mut self) -> Self {
        let mut access = self.access.as_deref().cloned().unwrap_or_default();
        access = access.with_modal(true);
        self.access = Some(Arc::new(access));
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

    /// Width along the horizontal axis.
    pub fn width(mut self, size: Size) -> Self {
        self.style.width = size;
        self
    }

    /// Height along the vertical axis.
    pub fn height(mut self, size: Size) -> Self {
        self.style.height = size;
        self
    }

    /// Width and height.
    pub fn size(mut self, width: Size, height: Size) -> Self {
        self.style.width = width;
        self.style.height = height;
        self
    }

    /// Fixed width and height in px.
    pub fn size_px(mut self, width: f32, height: f32) -> Self {
        self.style.width = Size::Fixed(width);
        self.style.height = Size::Fixed(height);
        self
    }

    /// Grow to the full available width.
    pub fn w_full(mut self) -> Self {
        self.style.width = Size::Grow(1.0);
        self
    }

    /// Size the width to the content.
    pub fn fit_content(mut self) -> Self {
        self.style.width = Size::Auto;
        self
    }

    /// Grow to the full available height.
    pub fn h_full(mut self) -> Self {
        self.style.height = Size::Grow(1.0);
        self
    }

    /// Space between the element's edge and its content.
    pub fn padding(mut self, padding: Edges) -> Self {
        self.style.padding = padding;
        self
    }

    /// Space in px between children along the main axis.
    pub fn gap(mut self, gap: f32) -> Self {
        self.style.gap = gap;
        self
    }

    /// Placement of children on the cross axis.
    pub fn align(mut self, align: Align) -> Self {
        self.style.align = align;
        self
    }

    /// Placement of children along the main axis.
    pub fn justify(mut self, justify: Justify) -> Self {
        self.style.justify = justify;
        self
    }

    /// Centre children on both axes.
    pub fn center(mut self) -> Self {
        self.style.align = Align::Center;
        self.style.justify = Justify::Center;
        self
    }

    /// Take the element out of the flow and place it at `x`, `y` from the parent's content box.
    pub fn absolute(mut self, x: f32, y: f32) -> Self {
        self.style.position = Position::Absolute { x, y };
        self
    }

    /// Like [`El::absolute`], painted into the blurred backdrop pass.
    pub fn backdrop(mut self, x: f32, y: f32) -> Self {
        self.style.position = Position::Backdrop { x, y };
        self
    }

    /// Draw the fill as glass over the blurred backdrop.
    pub fn glass(mut self) -> Self {
        self.style.glass = true;
        self
    }

    /// Mark the element's fill as a blinking caret. The runtime flips its
    /// visibility on the caret clock (restarting solid whenever a caret moves)
    /// by patching the retained scene: no view, no layout, no opacity ramp.
    /// Give the caret a fill and draw it whenever the field has the keyboard;
    /// never branch on a blink phase in the view.
    pub fn blink(mut self) -> Self {
        self.style.blink = true;
        self
    }

    /// Ease the element's fill to a new colour when the view changes it, over the base duration
    /// (hover, selected and pressed fills painted by the view). Needs a key; the first frame
    /// and reduced motion paint the new colour at once.
    pub fn fade_fill(mut self) -> Self {
        self.style.fade_fill = true;
        self
    }

    /// Mark the element's fill as a loading placeholder that breathes (skeleton rows, spinner
    /// dots). `phase` in 0..1 offsets it within [`crate::SHIMMER_PERIOD`], so siblings can
    /// sweep. The runtime patches the retained scene each frame; reduced motion holds the fill
    /// still. Give the element a fill.
    pub fn pulse(mut self, phase: f32) -> Self {
        let phase = if phase.is_finite() {
            phase.rem_euclid(1.0)
        } else {
            0.0
        };
        self.style.pulse = 1 + (phase * 254.0).round() as u8;
        self
    }

    /// Animate the element and everything inside it in when it first appears (and out when it is
    /// removed, if `enter` has an exit): opacity, scale and slide, by patching the retained scene.
    /// Tracked by `enter.id`; the first frame and reduced motion show the settled element.
    pub fn enter(mut self, enter: crate::runtime::Enter) -> Self {
        self.style.enter = Some(enter);
        self
    }

    /// Sweep a highlight band across the element's painted fill (a skeleton placeholder bar):
    /// the band crosses the box once per 1.45 s with CSS ease-in-out inside a clip of the
    /// element's own rounded box. Reduced motion paints the plain fill. Give the element a fill.
    pub fn sweep(mut self, highlight: Color) -> Self {
        self.style.sweep = Some(highlight);
        self
    }

    /// Play a one-shot keyframed flash on the element and everything painted inside it (an
    /// overlay ring or tint): opacity, scale and slide follow [`crate::Flash`], patched on the
    /// retained scene each frame. Needs a key; reduced motion holds the first stop unless the
    /// flash animates under reduced motion.
    pub fn flash(mut self, flash: crate::runtime::Flash) -> Self {
        self.style.flash = Some(flash);
        self
    }

    /// Collapsible height reveal: when `open` flips, the element's height eases between 0 and its
    /// content height (`collapsible-down` 200 ms ease-out, `collapsible-up` 180 ms ease-out) and
    /// its paint fades in and out with it. Needs a key; the first frame and reduced motion show
    /// the state at once. The full height comes from the element's fixed height (or its column of
    /// fixed-height children).
    pub fn collapse(mut self, open: bool) -> Self {
        self.style.collapse = Some(open);
        self
    }

    /// Turn an icon once per [`crate::SPINNER_PERIOD`] in [`crate::SPINNER_STEPS`] discrete
    /// steps, on the clock every spinner shares (so they all show the same angle), by patching
    /// the retained scene. A stepped spinner wakes the host 12 times a second, not every frame.
    /// Reduced motion holds the start angle.
    pub fn spin(self) -> Self {
        self.spin_steps(crate::SPINNER_STEPS)
    }

    /// [`El::spin`] with `steps` angles per turn; 0 turns smoothly (every frame).
    pub fn spin_steps(mut self, steps: u8) -> Self {
        self.style.spin = if steps == 0 {
            crate::SPIN_SMOOTH
        } else {
            steps.min(crate::SPIN_SMOOTH - 1)
        };
        self
    }

    /// Rotate an icon `radians` clockwise about its centre (a disclosure chevron).
    pub fn rotate(mut self, radians: f32) -> Self {
        self.style.rotation = if radians.is_finite() { radians } else { 0.0 };
        self
    }

    /// [`El::rotate`] that eases to a new angle over 200 ms when the view changes it (a disclosure
    /// chevron). Needs a key; the first frame and reduced motion show the new angle at once.
    pub fn rotate_eased(mut self, radians: f32) -> Self {
        self.style.ease_rotation = true;
        self.rotate(radians)
    }

    /// A cell of the worker dock dot grid: the reference `worker-dock-dot-wave`, a 2 s loop
    /// between 0.3 and 0.9 opacity with the wave peak at 25%, quantised with `steps(6, end)` per
    /// half-second segment on the shared clock. `phase` in 0..1 offsets it in the period (the
    /// grid passes 250 ms * (row + col)). Reduced motion holds full opacity.
    pub fn pulse_wave(mut self, phase: f32) -> Self {
        let phase = if phase.is_finite() {
            phase.rem_euclid(1.0)
        } else {
            0.0
        };
        self.style.pulse = 1 + (phase * 254.0).round() as u8;
        self.style.pulse_wave = true;
        self
    }

    /// [`El::pulse`] as a working indicator: a triangle between full and half opacity over two
    /// seconds, quantised to six steps a second on the shared clock, so a host wakes six times a
    /// second instead of every frame. Reduced motion holds full opacity.
    pub fn pulse_stepped(mut self, phase: f32) -> Self {
        self.style.pulse_stepped = true;
        self.pulse(phase)
    }

    /// Sweep a `highlight` band across a text element, left to right, once per
    /// [`crate::SHIMMER_PERIOD`] (a running state: "Working…"). The text is laid out with three
    /// overlay copies whose clip the runtime moves each frame; reduced motion shows plain text.
    pub fn shimmer(mut self, highlight: Color) -> Self {
        self.style.shimmer = Some(highlight);
        self
    }

    /// Clip descendant primitives/hits to this element's bounds.
    pub fn clip(mut self) -> Self {
        self.style.clip_children = true;
        self
    }

    /// Clip descendants to this element's rect *with its per-corner radii*
    /// (CSS `overflow: hidden` on a rounded box): rects, text, icons and hit
    /// targets inside are cut along the rounded outline. Axis-aligned clips
    /// (no radius) keep the scissor fast path. Nested rounded clips: the
    /// innermost one rounds, ancestors still clip as plain rects.
    pub fn clip_rounded(mut self) -> Self {
        self.style.clip_children = true;
        self.style.clip_round = true;
        self
    }

    /// `overflow-x: auto`: clip to this box and scroll the content
    /// horizontally when it is wider. The element needs a [`El::key`] so the
    /// runtime can keep its offset; wheel (shift or horizontal), trackpad,
    /// keyboard (when focusable) and the scrollbar thumb all drive it.
    pub fn scroll_x(mut self) -> Self {
        self.style.overflow_x = Overflow::Scroll;
        self.style.clip_children = true;
        self
    }

    /// Scrollable content width in px (excluding padding). Use the measured
    /// text width for exact scrolling; the default estimates it from the
    /// children (`0.58 em` per cell for text).
    pub fn scroll_content_width(mut self, width: f32) -> Self {
        self.style.content_width = Some(width);
        self
    }

    /// Override the scrollbar geometry/colours of a [`El::scroll_x`] box.
    pub fn scrollbar(mut self, style: ScrollbarStyle) -> Self {
        self.style.scrollbar = Some(style);
        self
    }

    /// Lower bound of the laid-out width in px.
    pub fn min_width(mut self, width: f32) -> Self {
        self.style.min_width = Some(width);
        self
    }

    /// Upper bound of the laid-out width in px.
    pub fn max_width(mut self, width: f32) -> Self {
        self.style.max_width = Some(width);
        self
    }

    /// Lower bound of the laid-out height in px.
    pub fn min_height(mut self, height: f32) -> Self {
        self.style.min_height = Some(height);
        self
    }

    /// Upper bound of the laid-out height in px.
    pub fn max_height(mut self, height: f32) -> Self {
        self.style.max_height = Some(height);
        self
    }

    /// Width / height ratio; derives the axis that is `Size::Auto`.
    pub fn aspect_ratio(mut self, ratio: f32) -> Self {
        self.style.aspect_ratio = Some(ratio);
        self
    }

    /// Place next to the parent's box, flipping and shifting to stay inside
    /// the window (popovers, menus, tooltips). Use with [`El::layer`].
    pub fn anchored(mut self, anchor: Anchor) -> Self {
        self.style.position = Position::Anchored(anchor);
        self
    }

    /// Text: wrap at word boundaries; the height follows the line count.
    pub fn wrap(mut self) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.wrap = true;
            self.style.height = Size::Auto;
        }
        self
    }

    /// Text: wrap, show at most `lines` lines and end the last with `…`.
    pub fn max_lines(mut self, lines: u16) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.max_lines = lines;
            spec.ellipsis = true;
        }
        self.wrap()
    }

    /// Text: one line, `…` instead of running past the right edge.
    pub fn ellipsis(mut self) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.ellipsis = true;
        }
        self
    }

    /// Paint this element and its descendants above base-layer content.
    pub fn layer(mut self, layer: u8) -> Self {
        self.style.layer = layer;
        self
    }

    /// Mark a floating region (a notification stack) as not blocking: the page under it keeps
    /// the keyboard and assistive technology, and the region's controls join the end of the
    /// Tab order. A menu or dialog still suspends both (WAI-ARIA non-modal regions).
    pub fn modeless(mut self) -> Self {
        self.style.modeless = true;
        self
    }

    /// Move this whole subtree `by` layers up: every explicit layer in it keeps its order,
    /// so a window-level overlay composites above everything a lower one paints.
    pub fn raise(mut self, by: u8) -> Self {
        fn shift(el: &mut El, by: u8) {
            if el.style.layer > 0 {
                el.style.layer = el.style.layer.saturating_add(by);
            }
            for child in &mut el.children {
                shift(child, by);
            }
        }
        for child in &mut self.children {
            shift(child, by);
        }
        self.style.layer = self.style.layer.saturating_add(by);
        self
    }

    /// Draw the focus ring and hover tint as a pill inset `x`, `y` px from the box: for a
    /// hit target larger than its visual, such as a thin step bar.
    pub fn outline_inset(mut self, x: f32, y: f32) -> Self {
        self.style.outline_inset = Some([x, y]);
        self
    }

    /// Animate position changes with this spring.
    pub fn motion(mut self, motion: Motion) -> Self {
        self.style.motion = Some(motion);
        self
    }

    /// Background colour.
    pub fn fill(mut self, color: Color) -> Self {
        self.style.fill = Some(color);
        self
    }

    /// Drop shadow layers painted under the box (see [`crate::Shadow`]).
    pub fn shadow(mut self, shadow: crate::Shadow) -> Self {
        self.style.shadow = (!shadow.is_empty()).then_some(shadow);
        self
    }

    /// Border colour and width in px.
    pub fn border(mut self, color: Color, width: f32) -> Self {
        self.style.border = Some(color);
        self.style.border_width = width;
        self
    }

    /// Uniform corner radius in px.
    pub fn radius(mut self, radius: f32) -> Self {
        self.style.radius = radius;
        self.style.radii = None;
        self
    }

    /// Per-corner radii in CSS order: `[top-left, top-right, bottom-right,
    /// bottom-left]`. Replaces any uniform [`El::radius`]; the last call wins.
    /// Negative/NaN/infinite entries render as 0; radii that overflow the
    /// rect are scaled down proportionally (CSS `border-radius` rule).
    pub fn radius_corners(mut self, radii: [f32; 4]) -> Self {
        self.style.radius = 0.0;
        self.style.radii = Some(radii);
        self
    }

    /// Round only the top corners (tab strips, header bars, sheet tops).
    pub fn radius_top(self, radius: f32) -> Self {
        self.radius_corners([radius, radius, 0.0, 0.0])
    }

    /// Round only the left corners (first segment of a segmented control).
    pub fn radius_left(self, radius: f32) -> Self {
        self.radius_corners([radius, 0.0, 0.0, radius])
    }

    /// Round only the right corners (last segment of a segmented control).
    pub fn radius_right(self, radius: f32) -> Self {
        self.radius_corners([0.0, radius, radius, 0.0])
    }

    /// Text: font size in px (the line height follows).
    pub fn font(mut self, size: f32) -> Self {
        if let NodeKind::Text(spec) = &mut self.kind {
            spec.size = size;
            self.style.height = Size::Fixed((size * TEXT_LINE_HEIGHT_RATIO).ceil());
        }
        self
    }

    /// Text, icon or text-input colour; other elements ignore it.
    pub fn color(mut self, color: Color) -> Self {
        match &mut self.kind {
            NodeKind::Text(spec) => spec.color = color,
            NodeKind::Icon(spec) => spec.color = color,
            NodeKind::Input(spec) => spec.color = color,
            _ => {}
        }
        self
    }

    /// Append one child.
    pub fn child(mut self, child: El) -> Self {
        self.children.push(child);
        self
    }

    /// Append all `children` in order.
    pub fn children(mut self, children: impl IntoIterator<Item = El>) -> Self {
        self.children.extend(children);
        self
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
