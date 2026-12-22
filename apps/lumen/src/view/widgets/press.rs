//! `Pressable`: the shared behaviour of a pressable row, card or tile that keeps its own
//! layout. Text buttons use [`super::controls::Button`], icon buttons `IconButtonSpec`.

use crate::view::prelude::*;
use crate::view::widgets::ElExt;

/// Description of one pressable surface.
#[derive(Clone, Debug)]
pub(in crate::view) struct Pressable {
    key: String,
    label: String,
    fill: Option<Color>,
    enabled: bool,
    focusable: bool,
    access: lumen_framework::AccessInfo,
}

impl Pressable {
    pub(in crate::view) fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            fill: None,
            enabled: true,
            focusable: true,
            access: lumen_framework::AccessInfo::default(),
        }
    }

    /// The fill, hover included. A body that paints its own fill keeps it.
    pub(in crate::view) fn rest(mut self, fill: Color) -> Self {
        self.fill = Some(fill);
        self
    }

    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// `false` keeps a pointer-only duplicate of a keyboard path out of the focus order.
    pub(in crate::view) fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Further accessibility facts (popup kind, selection, expansion).
    pub(in crate::view) fn access(mut self, access: lumen_framework::AccessInfo) -> Self {
        self.access = access;
        self
    }

    /// Role, name and focus order only: the caller keeps the fill and the press handler.
    pub(in crate::view) fn frame(self, body: El) -> El {
        body.button(self.key, self.label)
    }

    /// Attach the behaviour to `body`, which carries size, radius, padding and children.
    pub(in crate::view) fn build(self, body: El, press: impl Fn(&mut State) + 'static) -> El {
        let mut access = self.access;
        if !self.enabled {
            access = access.with_disabled(true);
        }
        let mut el = body
            .button(self.key, self.label)
            .access(access)
            .focusable(self.enabled && self.focusable);
        if let Some(fill) = self.fill {
            el = el.fill(fill).fade_fill();
        }
        if self.enabled {
            el = el.on_press(press);
        }
        el
    }
}

/// Attach `press` while `enabled`; otherwise leave the control out of the focus order and report
/// it as disabled.
pub(in crate::view) fn gate(el: El, enabled: bool, press: impl Fn(&mut State) + 'static) -> El {
    if enabled {
        el.on_press(press)
    } else {
        el.focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true))
    }
}
