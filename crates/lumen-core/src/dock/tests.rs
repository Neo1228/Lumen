use super::*;
use crate::tabs::{TabKind, TabModel};
use serde_json::json;
use std::collections::BTreeMap;

fn session(id: &str) -> TabKind {
    TabKind::Session(id.to_string())
}

#[test]
fn defaults() {
    let dock = SplitDock::default();
    assert!(!dock.is_split());
    assert_eq!(dock.leaf_groups(), vec![PRIMARY_GROUP]);
    assert!(dock.groups().is_empty());
    assert_eq!(dock.root_ratio(), 0.5);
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
    let root_id = match dock.layout() {
        DockLayout::Split { id, .. } => *id,
        _ => unreachable!(),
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
fn sanitize_repairs_duplicate_split_ids() {
    let mut live = TabModel::default();
    live.set_active(TabKind::Terminal);
    let mut live2 = TabModel::default();
    live2.set_active(TabKind::Settings);
    let mut groups = BTreeMap::new();
    groups.insert(1u32, live);
    groups.insert(2u32, live2);
    let payload = json!({
        "layout": {
            "kind": "split",
            "id": 7,
            "axis": "horizontal",
            "ratio": 0.5,
            "first": {"kind": "leaf", "group": 0},
            "second": {"kind": "split", "id": 7, "axis": "vertical", "ratio": 0.5,
                "first": {"kind": "leaf", "group": 1},
                "second": {"kind": "leaf", "group": 2}}
        },
        "groups": groups,
        "next_id": 1
    });
    let dock: SplitDock = serde_json::from_value(payload).unwrap();
    let mut ids = Vec::new();
    fn collect(layout: &DockLayout, ids: &mut Vec<u32>) {
        if let DockLayout::Split {
            id, first, second, ..
        } = layout
        {
            ids.push(*id);
            collect(first, ids);
            collect(second, ids);
        }
    }
    collect(dock.layout(), &mut ids);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 2, "ids={ids:?}");
}

#[test]
fn stale_group_tab_operations_return_false() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    assert!(!dock.select_tab_in_group(g1, &session("missing"), &mut primary));
    assert!(!dock.close_tab_in_group(g1, &session("missing"), &mut primary));
    assert!(!dock.select_tab_in_group(PRIMARY_GROUP, &TabKind::Inbox, &mut primary));
    assert!(!dock.close_tab_in_group(PRIMARY_GROUP, &TabKind::Inbox, &mut primary));
    assert!(dock.group(g1).is_some());
}

#[test]
fn drop_zone_tolerates_small_edge_band_without_panicking() {
    let geometry = DockGeometry {
        groups: vec![(
            PRIMARY_GROUP,
            DockRect {
                x: 0.0,
                y: 0.0,
                w: 200.0,
                h: 120.0,
            },
        )],
        seams: Vec::new(),
    };
    assert_eq!(
        geometry.drop_zone(2.0, 60.0, 4.0),
        Some(DockDropZone::Edge(PRIMARY_GROUP, DockEdge::Left))
    );
    assert_eq!(
        geometry.drop_zone(100.0, 60.0, 4.0),
        Some(DockDropZone::Center(PRIMARY_GROUP))
    );
    assert_eq!(
        geometry.drop_zone(0.5, 60.0, 0.0),
        Some(DockDropZone::Edge(PRIMARY_GROUP, DockEdge::Left))
    );
}

#[test]
fn tiny_rect_geometry_stays_inside_node() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    dock.split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    let rect = DockRect {
        x: 0.0,
        y: 0.0,
        w: 4.0,
        h: 4.0,
    };
    let geometry = dock.group_rects(rect, 12.0);
    for (_, group) in &geometry.groups {
        assert!(group.x >= rect.x - 0.01 && group.y >= rect.y - 0.01);
        assert!(group.x + group.w <= rect.x + rect.w + 0.01);
        assert!(group.y + group.h <= rect.y + rect.h + 0.01);
        assert!(group.w >= 0.0 && group.h >= 0.0);
    }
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

#[test]
fn missing_tabs_are_never_inserted_by_move() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let g1 = dock
        .split_group(
            TabKind::Terminal,
            &mut primary,
            PRIMARY_GROUP,
            DockEdge::Right,
        )
        .unwrap();
    assert!(!dock.move_tab_to_group(&session("ghost"), &mut primary, g1));
    assert!(!dock.move_tab_to_group(&session("ghost"), &mut primary, PRIMARY_GROUP));
    assert!(!primary.tabs.contains(&session("ghost")));
    assert!(
        dock.group(g1)
            .is_some_and(|model| !model.tabs.contains(&session("ghost")))
    );
}

#[test]
fn deserialize_repairs_duplicate_tabs_and_stale_active() {
    let mut groups = BTreeMap::new();
    groups.insert(
        1,
        TabModel {
            tabs: vec![TabKind::Terminal, TabKind::Terminal, TabKind::Settings],
            active: session("ghost"),
            pinned: Vec::new(),
        },
    );
    groups.insert(
        2,
        TabModel {
            tabs: vec![TabKind::Settings],
            active: TabKind::Settings,
            pinned: Vec::new(),
        },
    );
    let leaf = |group| json!({"kind": "leaf", "group": group});
    let value = json!({
        "layout": {
            "kind": "split", "id": 3, "axis": "horizontal", "ratio": 0.5,
            "first": leaf(0),
            "second": {
                "kind": "split", "id": 4, "axis": "vertical", "ratio": 0.5,
                "first": leaf(1), "second": leaf(2)
            }
        },
        "groups": groups,
        "next_id": 5
    });
    let dock: SplitDock = serde_json::from_value(value).unwrap();
    // A tab lives in one group only (lowest id wins); the emptied group is pruned.
    assert_eq!(dock.leaf_groups(), vec![0, 1]);
    let one = dock.group(1).unwrap();
    assert_eq!(one.tabs, vec![TabKind::Terminal, TabKind::Settings]);
    // A stale `active` that is not one of the tabs falls back to the first tab.
    assert_eq!(one.active, TabKind::Terminal);
}

#[test]
fn split_geometry_places_seams_on_the_split_axis() {
    let mut primary = TabModel::new("a".to_string());
    let mut dock = SplitDock::default();
    let rect = DockRect {
        x: 10.0,
        y: 20.0,
        w: 210.0,
        h: 100.0,
    };
    let g1 = dock
        .split_group(TabKind::Terminal, &mut primary, 0, DockEdge::Right)
        .unwrap();
    let horizontal = dock.group_rects(rect, 10.0);
    assert_eq!(
        horizontal.group(0),
        Some(DockRect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 100.0
        })
    );
    assert_eq!(
        horizontal.group(g1),
        Some(DockRect {
            x: 120.0,
            y: 20.0,
            w: 100.0,
            h: 100.0
        })
    );
    let seam = horizontal.seams[0];
    assert_eq!(seam.axis, SplitAxis::Horizontal);
    assert_eq!(
        seam.rect,
        DockRect {
            x: 110.0,
            y: 20.0,
            w: 10.0,
            h: 100.0
        }
    );
    assert_eq!(seam.node_rect, rect);

    assert!(dock.toggle_parent_axis(g1).is_some());
    let vertical = dock.group_rects(rect, 10.0);
    assert_eq!(
        vertical.group(0),
        Some(DockRect {
            x: 10.0,
            y: 20.0,
            w: 210.0,
            h: 45.0
        })
    );
    assert_eq!(
        vertical.group(g1),
        Some(DockRect {
            x: 10.0,
            y: 75.0,
            w: 210.0,
            h: 45.0
        })
    );
    assert_eq!(
        vertical.seams[0].rect,
        DockRect {
            x: 10.0,
            y: 65.0,
            w: 210.0,
            h: 10.0
        }
    );
}
