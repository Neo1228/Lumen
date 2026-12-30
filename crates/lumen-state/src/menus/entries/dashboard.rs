//! Menus of the dashboard lanes.

use super::*;

impl State {
    /// "Move to…" rows of a dashboard card: the other lanes, then back to the live state.
    pub(super) fn dashboard_lane_menu_entries(&self, path: &str) -> Option<Vec<MenuEntry>> {
        let card = self
            .dashboard_cards()
            .into_iter()
            .find(|card| card.path == path)?;
        let mut rows: Vec<MenuEntry> = DashboardLane::ALL
            .into_iter()
            .map(|lane| {
                let label = lumen_i18n::tr(&format!("dashboard.lane.{}", lane.key()));
                let action = MenuAction::MoveDashboardCard {
                    path: card.path.clone(),
                    lane,
                };
                disabled_unless(entry(&label, action), lane != card.lane)
            })
            .collect();
        if card.moved {
            rows.push(after_separator(entry(
                &lumen_i18n::tr("dashboard.reset"),
                MenuAction::ResetDashboardCard(card.path),
            )));
        }
        Some(rows)
    }
}
