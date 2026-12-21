//! Shared drag affordances: `ResizeHandle`, `DragGrip` and `DropIndicator`.
#![allow(
    dead_code,
    clippy::type_complexity,
    reason = "shared design-system APIs adopted across migration waves"
)]

use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{RADIUS_XS, edges, muted};

/// Orientation of a resize seam: `Vertical` means a vertical divider line (left/right split),
/// `Horizontal` means a horizontal divider line (top/bottom split).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) enum ResizeOrientation {
    Vertical,
    Horizontal,
}

/// Draggable resize seam with the reference 1px line / 2px band on a 10px hit band and
/// separator accessibility state.
pub(in crate::view) struct ResizeHandle<'a> {
    key: &'a str,
    label: &'a str,
    orientation: ResizeOrientation,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
    active: bool,
    visible: bool,
    press: Option<Box<dyn Fn(&mut State) + 'static>>,
}

impl<'a> ResizeHandle<'a> {
    pub(in crate::view) fn new(
        key: &'a str,
        orientation: ResizeOrientation,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            key,
            label: "",
            orientation,
            width,
            height,
            x: 0.0,
            y: 0.0,
            active: false,
            visible: true,
            press: None,
        }
    }

    pub(in crate::view) fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub(in crate::view) fn position(mut self, x: f32, y: f32) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    pub(in crate::view) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub(in crate::view) fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub(in crate::view) fn on_press(mut self, press: impl Fn(&mut State) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let label = if self.label.is_empty() {
            match self.orientation {
                ResizeOrientation::Vertical => tr("shell.dock.resize_cols"),
                ResizeOrientation::Horizontal => tr("shell.dock.resize_rows"),
            }
        } else {
            self.label.to_owned()
        };
        let color = if self.active {
            crate::theme_tokens::mix(
                t().split_divider_hover,
                t().card,
                if t().dark { 100.0 } else { 85.0 },
            )
        } else {
            t().split_divider
        };
        let line_w = if self.active { 2.0 } else { 1.0 };
        let band_alpha: u8 = if t().dark { 36 } else { 15 };
        let band_color = Color::rgba(
            t().split_divider_hover.r,
            t().split_divider_hover.g,
            t().split_divider_hover.b,
            band_alpha,
        );
        let mut handle = match self.orientation {
            ResizeOrientation::Vertical => col()
                .key(self.key)
                .role("separator")
                .label(label)
                .focusable(true)
                .size(Size::Fixed(self.width), Size::Fixed(self.height))
                .absolute(self.x, self.y)
                .align(Align::Center)
                .then_if(self.active && self.visible, |el| {
                    el.child(
                        row()
                            .size(Size::Fixed(10.0), Size::Fixed(self.height))
                            .absolute((self.width - 10.0) / 2.0, 0.0)
                            .fill(band_color)
                            .radius(RADIUS_XS),
                    )
                })
                .then_if(self.visible, |el| {
                    el.child(
                        row()
                            .size(Size::Fixed(line_w), Size::Fixed(self.height))
                            .fill(color),
                    )
                }),
            ResizeOrientation::Horizontal => row()
                .key(self.key)
                .role("separator")
                .label(label)
                .focusable(true)
                .size(Size::Fixed(self.width), Size::Fixed(self.height))
                .absolute(self.x, self.y)
                .center()
                .then_if(self.active && self.visible, |el| {
                    el.child(
                        col()
                            .size(Size::Fixed(self.width), Size::Fixed(10.0))
                            .absolute(0.0, (self.height - 10.0) / 2.0)
                            .fill(band_color)
                            .radius(RADIUS_XS),
                    )
                })
                .then_if(self.visible, |el| {
                    el.child(
                        col()
                            .size(Size::Fixed(self.width), Size::Fixed(line_w))
                            .fill(color),
                    )
                }),
        };
        if let Some(press) = self.press {
            handle = handle.on_press(move |s: &mut State| press(s));
        }
        handle
    }
}

/// Six-dot drag grip shown on draggable headers/handles.
pub(in crate::view) struct DragGrip<'a> {
    key: &'a str,
    label: &'a str,
    size: f32,
}

impl<'a> DragGrip<'a> {
    pub(in crate::view) fn new(key: &'a str, label: &'a str) -> Self {
        Self {
            key,
            label,
            size: 12.0,
        }
    }

    pub(in crate::view) fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let dot = (self.size / 5.0).floor().clamp(1.0, 2.0);
        let mut grid = col()
            .key(self.key)
            .role("img")
            .label(self.label.to_owned())
            .size(Size::Fixed(self.size), Size::Fixed(self.size))
            .justify(Justify::Center)
            .align(Align::Center)
            .gap(dot);
        for _ in 0..3 {
            let mut line = row()
                .size(Size::Fixed(self.size), Size::Fixed(dot))
                .gap(dot)
                .align(Align::Center);
            for _ in 0..2 {
                line = line.child(
                    row()
                        .size(Size::Fixed(dot), Size::Fixed(dot))
                        .radius(dot / 2.0)
                        .fill(muted()),
                );
            }
            grid = grid.child(line);
        }
        grid
    }
}

/// Drop insertion indicator (line or edge overlay) used by workspace/tab/kanban drags.
pub(in crate::view) struct DropIndicator<'a> {
    key: &'a str,
    orientation: ResizeOrientation,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
    color: Option<Color>,
    fill_only: bool,
}

impl<'a> DropIndicator<'a> {
    pub(in crate::view) fn line(
        key: &'a str,
        orientation: ResizeOrientation,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            key,
            orientation,
            width,
            height,
            x: 0.0,
            y: 0.0,
            color: None,
            fill_only: false,
        }
    }

    pub(in crate::view) fn fill(key: &'a str, width: f32, height: f32) -> Self {
        Self {
            key,
            orientation: ResizeOrientation::Vertical,
            width,
            height,
            x: 0.0,
            y: 0.0,
            color: None,
            fill_only: true,
        }
    }

    pub(in crate::view) fn position(mut self, x: f32, y: f32) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    pub(in crate::view) fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub(in crate::view) fn build(self) -> El {
        let color = self.color.unwrap_or_else(|| t().primary);
        let indicator = match self.orientation {
            ResizeOrientation::Vertical => row()
                .size(Size::Fixed((self.width).max(2.0)), Size::Fixed(self.height))
                .fill(if self.fill_only {
                    Color::rgba(color.r, color.g, color.b, 32)
                } else {
                    color
                })
                .radius(1.0),
            ResizeOrientation::Horizontal => row()
                .size(Size::Fixed(self.width), Size::Fixed((self.height).max(2.0)))
                .fill(if self.fill_only {
                    Color::rgba(color.r, color.g, color.b, 32)
                } else {
                    color
                })
                .radius(1.0),
        };
        indicator
            .key(self.key)
            .role("presentation")
            .absolute(self.x, self.y)
    }
}

/// Helper padding used by resize handles.
pub(in crate::view) fn handle_padding() -> Edges {
    edges(0.0, 0.0, 0.0, 0.0)
}
