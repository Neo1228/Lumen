//! A pressable run of text that leads somewhere: the one look for a link.
#![allow(dead_code, reason = "the conversion groups add the call sites")]

use lumen_framework::scale::line_height;

use crate::view::prelude::*;
use crate::view::text::text_width_px;
use crate::view::theme::{
    CONTROL_COMPACT, FS_SMALL, RADIUS_XS, SPACE_2XS, TARGET_MIN, accent, disabled,
};
use crate::view::widgets::press::Pressable;

/// Description of one link. Build with [`TextLink::new`], then [`TextLink::build`].
#[must_use]
pub(in crate::view) struct TextLink<'a> {
    key: String,
    label: &'a str,
    size: f32,
    enabled: bool,
}

impl<'a> TextLink<'a> {
    pub(in crate::view) fn new(key: impl Into<String>, label: &'a str) -> Self {
        Self {
            key: key.into(),
            label,
            size: FS_SMALL,
            enabled: true,
        }
    }

    pub(in crate::view) fn font(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// `false` dims the link, takes it out of the focus order and drops the press.
    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(in crate::view) fn build(self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        let _ = state;
        let line = line_height(self.size);
        let text_w = text_width_px(self.label, self.size, false).ceil() + 1.0;
        let ink = if self.enabled {
            accent()
        } else {
            disabled(accent())
        };
        let body = row()
            .size(
                Size::Fixed((text_w + 2.0 * SPACE_2XS).max(TARGET_MIN)),
                Size::Fixed(CONTROL_COMPACT.max(line)),
            )
            .radius(RADIUS_XS)
            .center()
            .child(
                El::text(self.label.to_owned(), self.size, ink)
                    .size(Size::Fixed(text_w), Size::Fixed(line)),
            );
        Pressable::new(self.key, self.label)
            .enabled(self.enabled)
            .build(body, press)
            .role("link")
    }
}
