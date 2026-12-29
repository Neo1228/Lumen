//! The inspector activity bar and its overflow tab.

use super::*;
use crate::view::panes::inspector_view;

/// Which of `count` tabs get a slot in a bar `room` wide, and whether the rest need the overflow
/// button. The active tab always keeps a slot.
pub(super) fn tab_slots(count: usize, active: Option<usize>, room: f32) -> (Vec<usize>, bool) {
    let fits = (room / TAB_HIT_W_PX).floor().max(0.0) as usize;
    if count <= fits {
        return ((0..count).collect(), false);
    }
    // One slot goes to the overflow button.
    let mut shown: Vec<usize> = (0..fits.saturating_sub(1).max(1).min(count)).collect();
    if let Some(active) = active
        && !shown.contains(&active)
        && let Some(last) = shown.last_mut()
    {
        *last = active;
    }
    (shown, true)
}

/// The tab pills of the right inspector's activity bar (`activity-bar-buttons.tsx`: a 36x36 hit
/// area around a 28px `rounded-md` pill and a 14px icon), `room` wide at most: tabs that do not
/// fit move into an overflow menu.
pub(in crate::view) fn activity_tabs(state: &State, active: InspectorTab, room: f32) -> El {
    // `None` is the checks panel, which lies over whichever tab was showing.
    let mut tabs: Vec<(Option<InspectorTab>, String, String, AppIcon)> = Vec::new();
    for tab in InspectorTab::ALL {
        if tab.available(state) {
            tabs.push((
                Some(tab),
                format!("inspector.tab.{}", tab.key()),
                tr(tab.label_id()),
                inspector_view(tab).icon,
            ));
        }
        // Checks sit beside Source Control and, like it, need a repository.
        if tab == InspectorTab::SourceControl && state.workspace_has_repo() {
            tabs.push((
                None,
                "inspector.tab.checks".to_owned(),
                tr("forge.checks.checks"),
                AppIcon::ListChecks,
            ));
        }
    }
    let active = (!state.forge_checks().open).then_some(active);
    let at = tabs.iter().position(|(tab, ..)| *tab == active);
    let (shown, overflow) = tab_slots(tabs.len(), at, room);
    let hidden: Vec<&'static str> = tabs
        .iter()
        .enumerate()
        .filter(|(index, _)| !shown.contains(index))
        .map(|(_, (tab, ..))| tab.map_or("checks", InspectorTab::key))
        .collect();
    let mut bar = row().size(
        Size::Fixed(TAB_HIT_W_PX * (shown.len() + usize::from(overflow)) as f32),
        Size::Fixed(TAB_HIT_H_PX),
    );
    for (tab, key, label, icon) in shown.iter().filter_map(|&index| tabs.get(index).cloned()) {
        let is_active = tab == active;
        let hovered = is_hovered(state, &key);
        let fill = if is_active {
            mix(t().foreground, sidebar_surface(), 7.0)
        } else if hovered {
            mix(t().foreground, sidebar_surface(), 4.0)
        } else {
            Color::TRANSPARENT
        };
        let color = if is_active || hovered {
            t().tab_active_foreground
        } else {
            t().tab_inactive_foreground
        };
        let hit = crate::view::widgets::press::Pressable::new(&key, &label).build(
            row()
                .checked(is_active)
                .size(Size::Fixed(TAB_HIT_W_PX), Size::Fixed(TAB_HIT_H_PX))
                .center()
                .child(
                    row()
                        .size(Size::Fixed(TAB_PILL_PX), Size::Fixed(TAB_PILL_PX))
                        .fill(fill)
                        .radius(RADIUS_MD)
                        .center()
                        .child(El::icon(icons::svg(icon), TAB_ICON_PX, color)),
                ),
            move |s: &mut State| match tab {
                Some(tab) => s.set_inspector_tab(tab),
                None => s.show_checks_tab(),
            },
        );
        bar = bar.child(hit);
    }
    if overflow {
        bar = bar.child(overflow_tab(state, hidden));
    }
    bar
}

/// The button listing the tabs that did not fit.
pub(super) fn overflow_tab(state: &State, hidden: Vec<&'static str>) -> El {
    let key = "inspector.tab.more";
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(key, tr("overlays.more_tabs")).build(
        row()
            .size(Size::Fixed(TAB_HIT_W_PX), Size::Fixed(TAB_HIT_H_PX))
            .center()
            .child(
                row()
                    .size(Size::Fixed(TAB_PILL_PX), Size::Fixed(TAB_PILL_PX))
                    .fill(if hovered {
                        mix(t().foreground, sidebar_surface(), 4.0)
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_MD)
                    .center()
                    .child(El::icon(
                        glyphs::ELLIPSIS,
                        TAB_ICON_PX,
                        if hovered {
                            t().tab_active_foreground
                        } else {
                            t().tab_inactive_foreground
                        },
                    )),
            ),
        move |s: &mut State| s.open_inspector_tabs_menu(&hidden),
    )
}
