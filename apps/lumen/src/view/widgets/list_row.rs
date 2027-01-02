//! The list row: leading glyph, title and optional detail line, with one look for hover and
//! selection.

use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    CONTROL_COMPACT, ICON_SM, RADIUS_SM, ROW_DETAIL_H, ROW_H, SPACE_2XS, SPACE_MD, SPACE_XS,
    TextRole, edges, fg_text, muted, state_hover, state_selected,
};
use crate::view::widgets::is_hovered;
use crate::view::widgets::press::Pressable;
use lumen_framework::AccessInfo;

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
    selected: bool,
    height: Option<f32>,
    trailing: Option<El>,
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
            selected: false,
            height: None,
            trailing: None,
        }
    }

    /// A 12px leading glyph.
    pub(in crate::view) fn icon(mut self, svg: &'static str) -> Self {
        self.icon = Some(svg);
        self
    }

    /// The accessible name, in place of the title and detail: say what pressing does.
    pub(in crate::view) fn access_label(mut self, label: &'a str) -> Self {
        self.access_label = Some(label);
        self
    }

    /// A second, quieter line under the title.
    pub(in crate::view) fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub(in crate::view) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A fixed height instead of the default.
    pub(in crate::view) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// One control at the row's right end, outside the row's own press target. Give it a
    /// fixed width.
    #[allow(dead_code, reason = "the conversion groups add the call sites")]
    pub(in crate::view) fn trailing(mut self, action: El) -> Self {
        self.trailing = Some(action);
        self
    }

    pub(in crate::view) fn build(self, state: &State, press: impl Fn(&mut State) + 'static) -> El {
        let height = self.height.unwrap_or_else(|| {
            if self.detail.is_some() {
                ROW_DETAIL_H
            } else {
                ROW_H
            }
        });
        let icon_w = self.icon.map_or(0.0, |_| ICON_SM + SPACE_XS);
        let trailing_w = self.trailing.as_ref().map_or(0.0, |action| {
            let w = match action.style.width {
                Size::Fixed(w) => w,
                _ => CONTROL_COMPACT,
            };
            w + SPACE_XS
        });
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
            .size(Size::Grow(1.0), Size::Fixed(height))
            .radius(RADIUS_SM)
            .padding(edges(SPACE_MD, SPACE_2XS, SPACE_MD, SPACE_2XS))
            .gap(SPACE_XS)
            .align(Align::Center);
        if let Some(svg) = self.icon {
            let glyph = if self.selected { fg_text() } else { muted() };
            body = body.child(El::icon(svg, ICON_SM, glyph));
        }
        let title_el =
            crate::view::widgets::fixed_label(&title, title_role.size, fg_text(), title_role.line);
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
                            muted(),
                            detail_role.line,
                        )),
                )
            }
            None => body.child(title_el),
        };
        let fill = if self.selected {
            state_selected()
        } else if is_hovered(state, &self.key)
            || self
                .trailing
                .as_ref()
                .and_then(|action| action.key.as_deref())
                .is_some_and(|key| is_hovered(state, key))
        {
            state_hover()
        } else {
            Color::TRANSPARENT
        };
        let rest = if self.trailing.is_some() {
            Color::TRANSPARENT
        } else {
            fill
        };
        let mut row_press = Pressable::new(self.key, label).rest(rest);
        if self.selected {
            row_press = row_press.access(AccessInfo::default().with_selected(true));
        }
        let pressed = row_press.build(body, press);
        let Some(action) = self.trailing else {
            return pressed;
        };
        row()
            .size(Size::Grow(1.0), Size::Fixed(height))
            .radius(RADIUS_SM)
            .fill(fill)
            .padding(edges(0.0, 0.0, SPACE_XS, 0.0))
            .align(Align::Center)
            .child(pressed)
            .child(action)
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
    fn a_selected_row_is_filled_and_announced_as_selected_not_checked() {
        let state = state();
        let selected = ListRow::new("r.a", "Alpha", 200.0)
            .selected(true)
            .build(&state, |_| {});
        assert_eq!(selected.style.fill, Some(state_selected()));
        assert_eq!(selected.checked, None);
        assert_eq!(
            selected
                .access
                .as_deref()
                .and_then(|access| access.selected),
            Some(true)
        );
    }

    #[test]
    fn a_detail_line_takes_the_taller_height() {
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
}
