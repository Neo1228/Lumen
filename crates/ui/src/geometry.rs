/// An 8-bit-per-channel RGBA colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// An opaque colour.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// A colour with an explicit alpha (`255` is opaque).
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// The same colour with alpha `a`.
    #[must_use]
    pub const fn alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Channels as `[r, g, b, a]` in `0.0..=1.0`.
    #[must_use]
    pub fn to_f32(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

/// An axis-aligned rectangle in logical px: top-left corner `x`, `y` and size `w`, `h`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// A rectangle from its top-left corner and size.
    #[must_use]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// The rectangle shrunk by `edges`; the size never goes below zero.
    #[must_use]
    pub fn inset(self, edges: Edges) -> Self {
        Self {
            x: self.x + edges.left,
            y: self.y + edges.top,
            w: (self.w - edges.left - edges.right).max(0.0),
            h: (self.h - edges.top - edges.bottom).max(0.0),
        }
    }

    /// Whether all four of `x`, `y`, `w` and `h` are finite numbers.
    #[must_use]
    pub const fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    /// The x coordinate of the right edge.
    #[must_use]
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    /// The y coordinate of the bottom edge.
    #[must_use]
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// Whether the point lies inside or on the edge.
    #[must_use]
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    /// The centre point.
    #[must_use]
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

/// Per-side distances (padding, insets) in logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Edges {
    /// The same distance on all four sides.
    #[must_use]
    pub const fn all(v: f32) -> Self {
        Self {
            left: v,
            top: v,
            right: v,
            bottom: v,
        }
    }

    /// `x` on the left and right, `y` on the top and bottom.
    #[must_use]
    pub const fn xy(x: f32, y: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x,
            bottom: y,
        }
    }
}

/// How an element sizes itself along one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Size {
    #[default]
    Auto,
    Fixed(f32),
    Grow(f32),
    /// Fraction (`0.5` = 50 %) of the parent's content box on the same axis.
    Percent(f32),
}

/// The main axis along which a container lays out its children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Row,
    Column,
}

/// Placement of children on the container's cross axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// Placement of children along the container's main axis (see [`Direction`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
}

/// How an element is positioned relative to its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Position {
    /// Laid out in the parent's flow (the default).
    #[default]
    Flow,
    /// Out of flow, `x`, `y` from the top-left of the parent's content box.
    Absolute { x: f32, y: f32 },
    /// Out of flow like [`Position::Absolute`], painted into the blurred backdrop pass.
    Backdrop { x: f32, y: f32 },
    /// Placed beside the parent's box, flipped and shifted to stay inside the
    /// window (popovers, menus, tooltips). See [`Anchor`].
    Anchored(Anchor),
}

/// Which side of its parent an anchored element prefers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Below,
    Above,
    Right,
    Left,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Self::Below => Self::Above,
            Self::Above => Self::Below,
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }
}

/// Alignment of an anchored element along the parent's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Placement of an element next to its parent: preferred `side`, `align` along
/// that side and `gap` px between them. With `flip` the opposite side is used
/// when the preferred one overflows the window and the opposite fits (or has
/// more room); the cross axis is always shifted back inside the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub side: Side,
    pub align: AnchorAlign,
    pub gap: f32,
    pub flip: bool,
}

impl Anchor {
    /// Below the parent, left edges aligned, 4 px gap, flipping near edges.
    #[must_use]
    pub const fn below() -> Self {
        Self {
            side: Side::Below,
            align: AnchorAlign::Start,
            gap: 4.0,
            flip: true,
        }
    }

    /// Prefer another side.
    #[must_use]
    pub const fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Align along the parent's edge.
    #[must_use]
    pub const fn align(mut self, align: AnchorAlign) -> Self {
        self.align = align;
        self
    }

    /// Distance to the parent in px.
    #[must_use]
    pub const fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Allow or forbid flipping to the opposite side.
    #[must_use]
    pub const fn flip(mut self, flip: bool) -> Self {
        self.flip = flip;
        self
    }

    /// Top-left of an element of `size` placed against `anchor` inside `viewport`.
    #[must_use]
    pub fn place(&self, anchor: Rect, size: (f32, f32), viewport: Rect) -> (f32, f32) {
        let (w, h) = size;
        let gap = if self.gap.is_finite() { self.gap } else { 0.0 };
        let room = |side: Side| match side {
            Side::Below => viewport.bottom() - anchor.bottom() - gap,
            Side::Above => anchor.y - viewport.y - gap,
            Side::Right => viewport.right() - anchor.right() - gap,
            Side::Left => anchor.x - viewport.x - gap,
        };
        let need = |side: Side| match side {
            Side::Below | Side::Above => h,
            Side::Right | Side::Left => w,
        };
        let mut side = self.side;
        if self.flip && room(side) < need(side) {
            let other = side.opposite();
            if room(other) >= need(other) || room(other) > room(side) {
                side = other;
            }
        }
        let along = |start: f32, len: f32, span: f32| match self.align {
            AnchorAlign::Start => start,
            AnchorAlign::Center => start + (len - span) * 0.5,
            AnchorAlign::End => start + len - span,
        };
        let (x, y) = match side {
            Side::Below => (along(anchor.x, anchor.w, w), anchor.bottom() + gap),
            Side::Above => (along(anchor.x, anchor.w, w), anchor.y - gap - h),
            Side::Right => (anchor.right() + gap, along(anchor.y, anchor.h, h)),
            Side::Left => (anchor.x - gap - w, along(anchor.y, anchor.h, h)),
        };
        let shift = |v: f32, span: f32, lo: f32, hi: f32| {
            if span >= hi - lo {
                lo
            } else {
                v.clamp(lo, hi - span)
            }
        };
        match side {
            Side::Below | Side::Above => (shift(x, w, viewport.x, viewport.right()), y),
            Side::Right | Side::Left => (x, shift(y, h, viewport.y, viewport.bottom())),
        }
    }
}

/// Under-damped analytic-style spring parameters. Integration uses bounded
/// substeps so motion remains stable when frames are long or dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub stiffness: f32,
    pub damping: f32,
}

/// Ready-made spring [`Motion`](super::Motion) presets.
pub mod motion {
    use super::Motion;

    /// Quick with little overshoot.
    pub const SNAPPY: Motion = Motion {
        stiffness: 700.0,
        damping: 46.0,
    };

    /// A switch thumb: critically damped, at rest in about 150 ms (the reference's 150 ms
    /// `transition-transform`), with no overshoot.
    pub const SWITCH: Motion = Motion {
        stiffness: 1600.0,
        damping: 80.0,
    };

    /// A determinate progress fill: critically damped, at rest in about 300 ms.
    pub const PROGRESS: Motion = Motion {
        stiffness: 400.0,
        damping: 40.0,
    };

    /// Slower and softer.
    pub const GENTLE: Motion = Motion {
        stiffness: 220.0,
        damping: 28.0,
    };
}
