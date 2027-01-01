//! Where the new workspace starts from.

use super::*;
use crate::theme_tokens::{SPACE_SM, SPACE_XS};
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_SMALL, RADIUS_SM, edges,
};
use crate::view::widgets::line_label;

/// Icon-only source tabs: the active tab carries a 1px underline clipped directly above the 1px
/// strip rule.
pub(super) fn source_tabs(state: &State, active: SourceTab) -> El {
    let tab =
        |key: &'static str, label: String, on: bool, glyph: El, to: SourceTab| {
            let hovered = is_hovered(state, key);
            crate::view::widgets::press::Pressable::new(key, label)
                .focusable(false)
                .build(
                    row()
                        .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
                        .child(
                            col()
                                .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 1.0))
                                .child(
                                    row()
                                        .size(Size::Fixed(TAB_W), Size::Fixed(TABS_H - 2.0))
                                        .center()
                                        .child(glyph),
                                )
                                .child(row().size(Size::Fixed(TAB_W), Size::Fixed(1.0)).fill(
                                    if on {
                                        fg_text()
                                    } else if hovered {
                                        fg_u8(ALPHA_HOVER)
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                )),
                        ),
                    move |s: &mut State| s.new_workspace_set_tab(to),
                )
        };
    let tone = |on: bool| if on { fg_text() } else { muted() };
    let icon = |app: AppIcon, on: bool| El::icon(icons::svg(app), ICON_MD, tone(on));
    let github_icon = |on: bool| {
        crate::view::brand_marks::mark_el("github", ICON_MD, tone(on))
            .unwrap_or_else(|| icon(AppIcon::GitFork, on))
    };
    let name_on = active == SourceTab::Name;
    let name_glyph = El::text("Aa", FS_SMALL, tone(name_on)).semibold().size(
        Size::Fixed(text_width_px("Aa", FS_SMALL, true) + 1.0),
        Size::Fixed(LINE_H_SMALL),
    );
    col()
        .size(Size::Grow(1.0), Size::Fixed(TABS_H))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(TABS_H - 1.0))
                .padding(edges(SPACE_XS, 0.0, 0.0, 0.0))
                .gap(SPACE_SM)
                .child(tab(
                    "newws.tab.smart",
                    tr("newws.tab_smart"),
                    active == SourceTab::Smart,
                    icon(AppIcon::Sparkles, active == SourceTab::Smart),
                    SourceTab::Smart,
                ))
                .child(tab(
                    "newws.tab.link",
                    tr("newws.tab_github"),
                    active == SourceTab::Github,
                    github_icon(active == SourceTab::Github),
                    SourceTab::Github,
                ))
                .child(tab(
                    "newws.tab.branch",
                    tr("newws.tab_branch"),
                    active == SourceTab::Branch,
                    icon(AppIcon::GitBranch, active == SourceTab::Branch),
                    SourceTab::Branch,
                ))
                .child(tab(
                    "newws.tab.name",
                    tr("newws.tab_name"),
                    name_on,
                    name_glyph,
                    SourceTab::Name,
                )),
        )
        .child(hairline(
            over(
                crate::view::theme::wash(t().border, (f32::from(t().border.a) * 0.4).round() as u8),
                t().surface_raised,
            ),
            1.0,
        ))
}

/// Small bordered action inside a field (`Fetch`).
pub(super) fn field_action(
    state: &State,
    key: &str,
    label: &str,
    enabled: bool,
    checked: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, key) && enabled;
    let width = (text_width_px(label, FS_CAPTION, false) + 20.0).ceil();
    let mut button = crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .frame(row())
        .checked(checked)
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .radius(RADIUS_SM)
        .fill(if checked {
            over(crate::view::theme::wash(t().accent, 34), t().surface_raised)
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .border(over(control_border(), t().surface_raised), 1.0)
        .center()
        .child(line_label(
            label,
            FS_CAPTION,
            if !enabled {
                dim()
            } else if checked {
                fg_text()
            } else {
                muted()
            },
        ));
    if enabled {
        button = button.on_press(press);
    } else {
        button = button
            .focusable(false)
            .access(lumen_framework::AccessInfo::default().with_disabled(true));
    }
    button
}
