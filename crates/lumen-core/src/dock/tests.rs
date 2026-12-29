use super::*;
use crate::tabs::{TabKind, TabModel};
use serde_json::json;
use std::collections::BTreeMap;

fn session(id: &str) -> TabKind {
    TabKind::Session(id.to_string())
}

#[test]
fn open_secondary_moves_existing_tab_and_dedups() {
    let mut primary = TabModel::new("a".to_string());
    primary.open_special(TabKind::Settings);
    primary.open_session("b");
    let mut dock = SplitDock::default();

    dock.open_secondary(TabKind::Settings, &mut primary);
    assert!(dock.is_split());
    assert!(!primary.tabs.contains(&TabKind::Settings));
    assert_eq!(primary.active, session("b"));
    assert_eq!(dock.secondary().unwrap().tabs, vec![TabKind::Settings]);
    assert_eq!(dock.secondary().unwrap().active, TabKind::Settings);

    dock.open_secondary(TabKind::Settings, &mut primary);
    assert_eq!(dock.secondary().unwrap().tabs, vec![TabKind::Settings]);

    primary.open_special(TabKind::Inbox);
    dock.open_secondary(session("a"), &mut primary);
    let secondary = dock.secondary().unwrap();
    assert_eq!(secondary.tabs, vec![TabKind::Settings, session("a")]);
    assert_eq!(secondary.active, session("a"));
}

#[test]
fn nested_three_group_split_and_geometry() {
    let mut primary = TabModel::new("a".to_string());
    primary.open_session("b");
    let mut dock = SplitDock::default();
    // Split primary right with Terminal.
    let group1 = dock
        .split_group(
            TabKind::Terminal,
            &mut primary,
            PRIMARY_GROUP,
            DockEdge::Right,
        )
        .unwrap();
    // Split that terminal group bottom with Settings -> three groups.
    let group2 = dock
        .split_group(TabKind::Settings, &mut primary, group1, DockEdge::Bottom)
        .unwrap();
    assert_ne!(group1, group2);
    assert_eq!(dock.leaf_groups().len(), 3);
    let geometry = dock.group_rects(
        DockRect {
            x: 0.0,
            y: 0.0,
            w: 1000.0,
            h: 600.0,
        },
        crate::layout::PANE_CARD_GAP,
    );
    assert_eq!(geometry.groups.len(), 3);
    assert_eq!(geometry.seams.len(), 2);
    let r0 = geometry.group(PRIMARY_GROUP).unwrap();
    let r1 = geometry.group(group1).unwrap();
    let r2 = geometry.group(group2).unwrap();
    assert!((r0.x + r0.w).abs() < 1000.0 && r0.h > 500.0);
    assert!(r1.x > r0.x + r0.w);
    assert!(r2.y > r1.y + r1.h);
    assert!(r0.w > 0.0 && r1.w > 0.0 && r2.h > 50.0);
    // Drop zone detection sees edges and centers.
    assert_eq!(
        geometry.drop_zone(r1.x + r1.w - 4.0, r1.y + r1.h * 0.5, 28.0),
        Some(DockDropZone::Edge(group1, DockEdge::Right))
    );
    assert_eq!(
        geometry.drop_zone(r2.x + r2.w * 0.5, r2.y + r2.h * 0.5, 28.0),
        Some(DockDropZone::Center(group2))
    );
}

#[test]
fn move_between_nested_groups_and_close_collapses() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    let g2 = dock
        .split_group(TabKind::Settings, &mut primary, g1, DockEdge::Bottom)
        .unwrap();
    assert!(dock.move_tab_to_group(&session("a"), &mut primary, g2));
    assert!(!primary.tabs.contains(&session("a")));
    assert!(dock.group(g2).unwrap().tabs.contains(&session("a")));
    assert!(dock.move_tab_to_group(&session("a"), &mut primary, PRIMARY_GROUP));
    assert!(primary.tabs.contains(&session("a")));
    assert!(primary.active == session("a"));

    assert!(dock.close_group(g2, &mut primary));
    assert_eq!(dock.leaf_groups().len(), 2);
    assert!(primary.tabs.contains(&TabKind::Settings));
    assert!(dock.close_group(g1, &mut primary));
    assert!(!dock.is_split());
    assert_eq!(dock.leaf_groups(), vec![PRIMARY_GROUP]);
}

#[test]
fn close_tab_drops_empty_group_and_clamps_ratio() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    let &DockLayout::Split { id: root_id, .. } = dock.layout() else {
        panic!("split dock has a split root");
    };
    assert!(dock.set_split_ratio(root_id, 0.99));
    assert!((dock.root_ratio() - 0.85).abs() < 0.001);
    assert!(dock.set_split_ratio(root_id, f32::NAN));
    assert!((dock.root_ratio() - 0.5).abs() < 0.001);
    assert!(dock.toggle_parent_axis(g1).is_some());
    assert_eq!(dock.root_axis(), SplitAxis::Vertical);
    assert!(dock.close_tab_in_group(g1, &TabKind::Terminal, &mut primary));
    assert!(!dock.is_split());
    assert!(dock.groups().is_empty());
}

#[test]
fn sync_sessions_prunes_and_drops_empty() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(session("dead"), &mut primary, 0, DockEdge::Right)
        .unwrap();
    assert!(dock.is_split());
    dock.sync_sessions(&["a".to_string()]);
    assert!(!dock.is_split());
    assert!(dock.group(g1).is_none());
}

#[test]
fn sanitize_dedupes_leaves_drops_orphans_and_legacy_groups() {
    let mut primary = TabModel::new("a".to_string());
    let mut live = TabModel::default();
    live.set_active(TabKind::Terminal);
    let mut orphan = TabModel::default();
    orphan.set_active(TabKind::Inbox);
    let mut groups = BTreeMap::new();
    groups.insert(1u32, live);
    groups.insert(2u32, orphan);
    groups.insert(0u32, primary.clone());
    let payload = json!({
        "layout": {
            "kind": "split",
            "id": 9,
            "axis": "horizontal",
            "ratio": 0.5,
            "first": {"kind": "leaf", "group": 1},
            "second": {"kind": "split", "id": 10, "axis": "vertical", "ratio": 0.5,
                "first": {"kind": "leaf", "group": 1},
                "second": {"kind": "leaf", "group": 1}}
        },
        "groups": groups,
        "next_id": 2
    });
    let dock: SplitDock = serde_json::from_value(payload).unwrap();
    assert_eq!(dock.leaf_groups(), vec![0, 1]);
    assert!(dock.groups().contains_key(&1));
    assert!(!dock.groups().contains_key(&2));
    assert!(!dock.groups().contains_key(&0));
    assert!(dock.next_id > 2);
    let _ = &mut primary;
}

#[test]
fn serde_roundtrip_and_legacy_migration() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    let _ = dock.split_group(TabKind::Settings, &mut primary, g1, DockEdge::Bottom);
    let value = serde_json::to_value(&dock).unwrap();
    let restored: SplitDock = serde_json::from_value(value).unwrap();
    assert_eq!(dock, restored);
    assert_eq!(restored.leaf_groups().len(), 3);

    // Legacy two-group payload migrates to a two-leaf tree.
    let mut secondary = TabModel::default();
    secondary.set_active(TabKind::Terminal);
    let legacy = json!({
        "secondary": secondary,
        "axis": "vertical",
        "ratio": 0.4
    });
    let migrated: SplitDock = serde_json::from_value(legacy).unwrap();
    assert!(migrated.is_split());
    assert_eq!(migrated.leaf_groups(), vec![0, 1]);
    assert_eq!(migrated.root_axis(), SplitAxis::Vertical);
    assert!((migrated.root_ratio() - 0.4).abs() < 0.001);
}
