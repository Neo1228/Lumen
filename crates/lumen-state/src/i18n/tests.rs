//! Catalog checks that need application state: pane references, ids built from state enums and
//! the language preference. The catalog's own gates are in `lumen-i18n`.

use super::*;
use crate::Lang;
use lumen_i18n::*;

#[test]
fn settings_references_name_their_pane_and_skip_system_settings() {
    use crate::settings::SettingsPane;
    assert_eq!(
        referenced_pane("connect it under Settings > Integrations, or set a key"),
        Some(SettingsPane::Integrations)
    );
    assert_eq!(
        referenced_pane("System Settings > Privacy & security"),
        None
    );
    assert_eq!(referenced_pane("Settings are saved"), None);
}

#[test]
fn locale_tags_and_preferences_resolve() {
    assert_eq!(resolve(Lang::En), Language::En);
    assert_eq!(resolve(Lang::Ko), Language::Ko);
    for language in Language::ALL {
        assert_eq!(resolve(preference(language)), language);
    }
    assert_eq!(Lang::ALL.len(), 12);
    set_current(Language::Ko);
    assert_eq!(current(), Language::Ko);
    assert_eq!(tr("time.just_now"), "방금 전");
    set_current(Language::En);
    assert_eq!(tr("time.just_now"), "just now");
    assert_eq!(tr("time.unknown_key"), "time.unknown_key");
}

/// Ids assembled with `format!` have no literal reference, so a dead-entry sweep cannot see them.
#[test]
fn every_id_built_at_runtime_resolves() {
    let mut ids = Vec::new();
    for milestone in crate::SetupMilestone::ALL {
        ids.extend(["title", "desc", "action"].map(|part| milestone.text_id(part)));
    }
    ids.extend(crate::dashboard::DashboardLane::ALL.map(|l| format!("dashboard.lane.{}", l.key())));
    ids.extend((0..7).map(|day| format!("automations.weekday.{day}")));
    ids.extend(["all", "once", "skip"].map(|v| format!("automations.schedule.catchup.{v}")));
    for tool in [
        "command", "read", "edit", "search", "list", "fetch", "web", "subagent",
    ] {
        let phases = ["running", "completed", "failed"];
        ids.extend(phases.map(|phase| format!("chat.tools.verb.{tool}.{phase}")));
    }
    let merge = "merged closed draft conflicts behind checks_failing changes_requested \
                 review_required checks_running blocked unstable checking optional_failing ready";
    for status in merge.split_whitespace() {
        ids.push(format!("forge.pr.merge.status.{status}"));
        ids.push(format!("forge.pr.merge.tip.{status}"));
    }
    for why in ["draft", "conflicts", "behind", "checks_failing"] {
        ids.push(format!("forge.pr.auto_merge.tip_{why}"));
    }
    for code in ["windows_mica", "kde_wayland", "kde_x11"] {
        ids.push(format!("settings.window_translucency_via_{code}"));
    }
    let blockers = "opaque_window no_alpha_surface windows_too_old windows_unknown \
                    wayland_ext_only wayland_no_blur x11_no_blur_hint no_session apply_failed";
    for code in blockers.split_whitespace() {
        ids.push(format!("settings.window_translucency_blocked_{code}"));
    }
    let missing: Vec<&String> = ids.iter().filter(|id| lookup(id).is_none()).collect();
    assert!(missing.is_empty(), "unknown runtime ids: {missing:?}");
}
