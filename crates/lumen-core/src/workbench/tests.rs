use super::*;
use serde_json::json;

const SESSIONS: [&str; 4] = ["s1", "s2", "s3", "s4"];

fn session(id: &str) -> TabKind {
    TabKind::Session(id.to_owned())
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn bench_with(sessions: &[&str]) -> Workbench {
    let mut bench = Workbench::empty();
    for id in sessions {
        bench.ensure_session(id);
    }
    if let Some(first) = sessions.first() {
        bench.show_in_primary(session(first));
    }
    bench
}

/// A tiny deterministic generator (no dependency): xorshift64*.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn any_tab(rng: &mut Rng) -> TabKind {
    let pool = [
        session("s1"),
        session("s2"),
        session("s3"),
        session("s4"),
        TabKind::Settings,
        TabKind::Inbox,
        TabKind::Terminal,
        TabKind::Diff,
        TabKind::Browser,
        TabKind::Editor("a.rs".into()),
        TabKind::Editor("b.rs".into()),
    ];
    rng.pick(&pool)
}

fn any_group(rng: &mut Rng) -> u32 {
    // Group ids that exist, ones that never did, and the primary.
    rng.below(9) as u32
}

fn any_edge(rng: &mut Rng) -> DockEdge {
    rng.pick(&[
        DockEdge::Left,
        DockEdge::Right,
        DockEdge::Top,
        DockEdge::Bottom,
    ])
}

/// One random operation with the post-condition it promises. Returns its description.
fn step(bench: &mut Workbench, rng: &mut Rng) -> String {
    let op = rng.below(18);
    match op {
        0 => {
            let tab = any_tab(rng);
            bench.show_in_primary(tab.clone());
            let shown = !matches!(&tab, TabKind::Session(id) if id.is_empty());
            if shown {
                assert_eq!(bench.center(), &tab);
                assert_eq!(bench.group_of(&tab), Some(PRIMARY_GROUP));
                assert_eq!(bench.focused_group(), PRIMARY_GROUP);
            }
            format!("show_in_primary({tab:?})")
        }
        1 => {
            let tab = any_tab(rng);
            bench.reveal(tab.clone());
            assert!(bench.contains(&tab), "reveal opens {tab:?}");
            assert_eq!(bench.group_of(&tab), Some(bench.focused_group()));
            assert_eq!(
                bench.group(bench.focused_group()).map(|m| &m.active),
                Some(&tab)
            );
            format!("reveal({tab:?})")
        }
        2 => {
            let id = rng.pick(&SESSIONS);
            bench.ensure_session(id);
            assert!(bench.contains(&session(id)));
            format!("ensure_session({id})")
        }
        3 => {
            let (group, tab) = (any_group(rng), any_tab(rng));
            let selected = bench.select(group, &tab);
            if selected {
                assert_eq!(bench.focused_group(), group);
            }
            format!("select({group},{tab:?}) = {selected}")
        }
        4 => {
            let tab = any_tab(rng);
            bench.close(&tab);
            assert!(!bench.contains(&tab), "close removes {tab:?}");
            format!("close({tab:?})")
        }
        5 => {
            let (group, tab) = (any_group(rng), any_tab(rng));
            bench.close_in(group, &tab);
            if let Some(model) = bench.group(group) {
                assert!(!model.tabs.contains(&tab));
            }
            format!("close_in({group},{tab:?})")
        }
        6 => {
            let group = any_group(rng);
            bench.close_group(group);
            assert!(group == PRIMARY_GROUP || bench.group(group).is_none());
            format!("close_group({group})")
        }
        7 => {
            let group = any_group(rng);
            bench.merge_group(group);
            assert!(group == PRIMARY_GROUP || bench.group(group).is_none());
            format!("merge_group({group})")
        }
        8 => {
            bench.merge_all();
            assert!(!bench.dock().is_split());
            "merge_all".to_owned()
        }
        9 => {
            let (tab, group) = (any_tab(rng), any_group(rng));
            let moved = bench.move_to(&tab, group);
            if moved {
                assert_eq!(bench.group_of(&tab), Some(group));
            }
            format!("move_to({tab:?},{group}) = {moved}")
        }
        10 | 11 => {
            let (tab, group, edge) = (any_tab(rng), any_group(rng), any_edge(rng));
            let made = bench.split(tab.clone(), group, edge);
            if let Some(new_group) = made {
                assert_eq!(bench.group_of(&tab), Some(new_group));
                assert_eq!(bench.focused_group(), new_group);
            }
            format!("split({tab:?},{group},{edge:?}) = {made:?}")
        }
        12 => {
            let group = any_group(rng);
            let (from, to) = (rng.below(5), rng.below(5));
            bench.reorder(group, from, to);
            format!("reorder({group},{from},{to})")
        }
        13 => {
            let keep: Vec<String> = SESSIONS
                .iter()
                .filter(|_| rng.below(3) != 0)
                .map(|id| (*id).to_owned())
                .collect();
            bench.sync_sessions(&keep);
            for tab in bench.primary().tabs.iter() {
                if let TabKind::Session(id) = tab {
                    assert!(keep.contains(id));
                }
            }
            format!("sync_sessions({keep:?})")
        }
        14 => {
            let group = any_group(rng);
            bench.focus_group(group);
            format!("focus_group({group})")
        }
        15 => {
            let area = rng.pick(&[
                FocusArea::Chat,
                FocusArea::Files,
                FocusArea::Viewer,
                FocusArea::Terminal,
            ]);
            let set = bench.set_area(area);
            if area == FocusArea::Terminal && !bench.terminal_visible() {
                assert_eq!(set, FocusArea::Chat);
            }
            format!("set_area({area:?})")
        }
        16 => {
            let group = any_group(rng);
            let toggled = bench.toggle_axis(group);
            format!("toggle_axis({group}) = {toggled:?}")
        }
        _ => {
            let leaves = bench.dock().layout().leaf_groups();
            let target = rng.pick(&leaves);
            if let Some(id) = bench.dock().parent_split(target).map(|(id, _)| id) {
                bench.set_split_ratio(id, rng.below(100) as f32 / 100.0);
            }
            format!("set_split_ratio({target})")
        }
    }
}

#[test]
fn random_operation_sequences_never_break_an_invariant() {
    let (mut split_steps, mut deep_steps) = (0, 0);
    for seed in 1..=60u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut bench = bench_with(&SESSIONS);
        let mut trail: Vec<String> = Vec::new();
        for _ in 0..300 {
            trail.push(step(&mut bench, &mut rng));
            split_steps += usize::from(bench.dock().is_split());
            deep_steps += usize::from(bench.dock().leaf_groups().len() >= 3);
            if trail.len() > 8 {
                trail.remove(0);
            }
            assert_eq!(
                bench.validate(),
                Ok(()),
                "seed {seed}, last operations: {trail:#?}"
            );
        }
    }
    // The generator really reaches split and nested layouts (a silent no-op run proves nothing).
    assert!(split_steps > 1_500, "split in {split_steps} of 18000 steps");
    assert!(
        deep_steps > 150,
        "three or more panes in {deep_steps} steps"
    );
}

#[test]
fn restore_repairs_a_corrupted_persisted_workbench() {
    // The primary strip repeats a tab and its active tab is not open; the dock has a pane that
    // shows a primary tab, an empty pane, a layout leaf with no group and an orphan group.
    let primary: TabModel = serde_json::from_value(json!({
        "tabs": [{"Session": "s1"}, {"Session": "s1"}, "Settings", {"Session": ""}, {"Session": "gone"}],
        "active": "Terminal",
    }))
    .unwrap();
    let dock: SplitDock = serde_json::from_value(json!({
        "layout": {"kind": "split", "id": 5, "axis": "horizontal", "ratio": 0.5,
            "first": {"kind": "leaf", "group": 0},
            "second": {"kind": "split", "id": 5, "axis": "vertical", "ratio": 9.0,
                "first": {"kind": "leaf", "group": 2},
                "second": {"kind": "leaf", "group": 7}}},
        "groups": {
            "2": {"tabs": [{"Session": "s1"}, {"Session": "s2"}], "active": "Inbox"},
            "9": {"tabs": ["Terminal"], "active": "Terminal"}
        },
        "next_id": 0
    }))
    .unwrap();
    let bench = Workbench::restore(primary, dock, FocusArea::Terminal, &ids(&["s1", "s2"]));
    assert_eq!(bench.validate(), Ok(()));
    assert_eq!(bench.primary().tabs, vec![session("s1"), TabKind::Settings]);
    assert_eq!(bench.center(), &session("s1"));
    // s1 shows in the primary strip, so the pane keeps only s2.
    let pane = bench
        .dock()
        .first_secondary()
        .expect("pane survives with s2");
    assert_eq!(bench.dock().group(pane).unwrap().tabs, vec![session("s2")]);
    assert_eq!(bench.area(), FocusArea::Chat, "no terminal is visible");
}

#[test]
fn file_diff_and_browser_tabs_split_beside_a_chat_and_close_again() {
    for viewer in [
        TabKind::Editor("src/a.rs".into()),
        TabKind::Diff,
        TabKind::Browser,
    ] {
        let mut bench = bench_with(&["s1"]);
        bench.show_in_primary(viewer.clone());
        let pane = bench
            .split(viewer.clone(), PRIMARY_GROUP, DockEdge::Right)
            .expect("a viewer tab splits");
        assert_eq!(bench.center(), &session("s1"), "the chat stays beside it");
        assert_eq!(bench.group_showing(&viewer), Some(pane));
        assert_eq!(bench.focused_group(), pane);

        // The layout round-trips and restores as it was.
        let dock: SplitDock =
            serde_json::from_value(serde_json::to_value(bench.dock()).unwrap()).unwrap();
        let restored = Workbench::restore(
            bench.primary().clone(),
            dock,
            FocusArea::Viewer,
            &ids(&["s1"]),
        );
        assert_eq!(restored.group_showing(&viewer), Some(pane));

        assert!(bench.close(&viewer).removed);
        assert!(!bench.dock().is_split(), "an emptied pane goes away");
        assert_eq!(bench.focused_group(), PRIMARY_GROUP);
    }
}

#[test]
fn a_reused_preview_tab_keeps_its_split_pane() {
    let mut bench = bench_with(&["s1"]);
    let old = TabKind::Editor("a.rs".into());
    let new = TabKind::Editor("b.rs".into());
    bench.show_in_primary(old.clone());
    let pane = bench
        .split(old.clone(), PRIMARY_GROUP, DockEdge::Right)
        .unwrap();
    assert!(bench.replace(&old, new.clone()));
    assert_eq!(bench.group_showing(&new), Some(pane));
    assert!(!bench.contains(&old));
    bench.open_in_group_after(pane, old.clone(), Some(&new));
    assert_eq!(bench.group_of(&old), Some(pane));
}
