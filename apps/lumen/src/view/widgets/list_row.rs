//! The list row: leading glyph, title, optional detail line and trailing actions, with one look
//! for hover, selection, disabled and destructive. Height follows the display density.

use crate::theme_tokens::dense;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    ICON_SM, RADIUS_SM, ROW_DETAIL_H, ROW_DETAIL_H_COMPACT, ROW_H, ROW_H_COMPACT, SPACE_2XS,
    SPACE_MD, SPACE_XS, TextRole, disabled, edges, fg_text, muted, red, state_hover,
    state_selected,
};
use crate::view::widgets::press::Pressable;

/// Description of one row. Build with [`ListRow::new`], chain the builders, then
/// [`ListRow::build`].
#[must_use]
pub(in crate::view) struct ListRow<'a> {
    key: String,
    title: &'a str,
    /// Width the text is cut to; the row itself grows to its column.
    width: f32,
    detail: Option<&'a str>,
    access_label: Option<&'a str>,
    icon: Option<&'static str>,
    trailing: Vec<(El, f32)>,
    reveal_trailing: bool,
    selected: bool,
    enabled: bool,
    destructive: bool,
    height: Option<f32>,
}

impl<'a> ListRow<'a> {
    pub(in crate::view) fn new(key: impl Into<String>, title: &'a str, width: f32) -> Self {
        Self {
            key: key.into(),
            title,
            width,
            detail: None,
            access_label: None,
            icon: None,
            trailing: Vec::new(),
            reveal_trailing: false,
            selected: false,
            enabled: true,
            destructive: false,
            height: None,
        }
    }

    /// A 12px leading glyph.
    pub(in crate::view) fn icon(mut self, svg: &'static str) -> Self {
        self.icon = Some(svg);
        self
    }

    /// The accessible name, in place of the title and detail: say what pressing does.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn access_label(mut self, label: &'a str) -> Self {
        self.access_label = Some(label);
        self
    }

    /// A second, quieter line under the title.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    /// An action at the right edge, `width` px wide. Key it `<row key>.<action>` so hovering it
    /// keeps the row hovered.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn trailing(mut self, action: El, width: f32) -> Self {
        self.trailing.push((action, width));
        self
    }

    /// Show the trailing actions only while the row is hovered or selected.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn reveal_trailing(mut self) -> Self {
        self.reveal_trailing = true;
        self
    }

    pub(in crate::view) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Red title and glyph for a row whose press removes something.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as list panes migrate"))]
    pub(in crate::view) fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// A fixed height instead of the density default.
    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub(in crate::view) fn build(self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        let hovered = state.input().hovered.is_some_and(|hovered| {
            hovered
                .strip_prefix(self.key.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        });
        let height = self.height.unwrap_or_else(|| {
            if self.detail.is_some() {
                dense(ROW_DETAIL_H, ROW_DETAIL_H_COMPACT)
            } else {
                dense(ROW_H, ROW_H_COMPACT)
            }
        });
        let ink = |color: Color| {
            let color = if self.destructive { red() } else { color };
            if self.enabled { color } else { disabled(color) }
        };
        let trailing_w: f32 = self.trailing.iter().map(|(_, w)| w + SPACE_XS).sum();
        let icon_w = self.icon.map_or(0.0, |_| ICON_SM + SPACE_XS);
        let budget = (self.width - 2.0 * SPACE_MD - icon_w - trailing_w).max(40.0);
        let title_role = TextRole::Label.style();
        let detail_role = TextRole::Caption.style();
        let title = fit_text(self.title, title_role.size, budget, false);
        let label = self.access_label.map_or_else(
            || {
                self.detail.map_or_else(
                    || self.title.to_owned(),
                    |d| format!("{} · {d}", self.title),
                )
            },
            str::to_owned,
        );

        let mut body = row()
            .checked(self.selected)
            .size(Size::Grow(1.0), Size::Fixed(height))
            .radius(RADIUS_SM)
            .padding(edges(SPACE_MD, SPACE_2XS, SPACE_MD, SPACE_2XS))
            .gap(SPACE_XS)
            .align(Align::Center);
        if let Some(svg) = self.icon {
            let glyph = if self.selected { fg_text() } else { muted() };
            body = body.child(El::icon(svg, ICON_SM, ink(glyph)));
        }
        let title_el = crate::view::widgets::fixed_label(
            &title,
            title_role.size,
            ink(fg_text()),
            title_role.line,
        );
        body = match self.detail {
            Some(detail) => {
                let detail = fit_text(detail, detail_role.size, budget, false);
                body.child(
                    col()
                        .size(
                            Size::Grow(1.0),
                            Size::Fixed(title_role.line + detail_role.line),
                        )
                        .child(title_el)
                        .child(crate::view::widgets::fixed_label(
                            &detail,
                            detail_role.size,
                            ink(muted()),
                            detail_role.line,
                        )),
                )
            }
            None => body.child(title_el),
        };
        if !self.trailing.is_empty() {
            if self.detail.is_none() {
                body = body.child(crate::view::widgets::spacer());
            }
            let shown = !self.reveal_trailing || hovered || self.selected;
            for (action, width) in self.trailing {
                body = body.child(if shown {
                    action
                } else {
                    row().size(Size::Fixed(width), Size::Fixed(0.0))
                });
            }
        }
        let fill = if self.selected {
            state_selected()
        } else if hovered && self.enabled {
            state_hover()
        } else {
            Color::TRANSPARENT
        };
        Pressable::new(self.key, label)
            .rest(fill)
            .enabled(self.enabled)
            .build(body, press)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-widgets", "list-row");
        State::new_with_data_dir(dir.to_path_buf())
    }

    #[test]
    fn a_selected_row_is_filled_and_a_disabled_one_cannot_be_pressed() {
        let state = state();
        let selected = ListRow::new("r.a", "Alpha", 200.0)
            .selected(true)
            .build(&state, |_| {});
        assert_eq!(selected.style.fill, Some(state_selected()));
        assert_eq!(selected.checked, Some(true));
        let off = ListRow::new("r.b", "Beta", 200.0)
            .enabled(false)
            .build(&state, |_| {});
        assert!(!off.focusable);
        assert!(off.access.as_deref().is_some_and(|access| access.disabled));
    }

    #[test]
    fn a_detail_line_takes_the_taller_density_height() {
        let state = state();
        let plain = ListRow::new("r.p", "Plain", 200.0).build(&state, |_| {});
        let two = ListRow::new("r.d", "Title", 200.0)
            .detail("Detail")
            .build(&state, |_| {});
        assert_eq!(plain.style.height, Size::Fixed(ROW_H));
        assert_eq!(two.style.height, Size::Fixed(ROW_DETAIL_H));
        assert_eq!(two.label.as_deref(), Some("Title · Detail"));
        let named = ListRow::new("r.n", "Title", 200.0)
            .access_label("Open Title")
            .build(&state, |_| {});
        assert_eq!(named.label.as_deref(), Some("Open Title"));
    }

    #[test]
    fn revealed_actions_keep_their_width_while_hidden() {
        let state = state();
        let row_el = ListRow::new("r.t", "Row", 200.0)
            .destructive()
            .trailing(row().size(Size::Fixed(24.0), Size::Fixed(24.0)), 24.0)
            .reveal_trailing()
            .build(&state, |_| {});
        let hidden = row_el.children.last().expect("the action slot");
        assert_eq!(hidden.style.width, Size::Fixed(24.0));
        assert_eq!(hidden.style.height, Size::Fixed(0.0));
    }
}
