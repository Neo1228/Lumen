//! Style and layout builders.

use super::*;

impl El {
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
