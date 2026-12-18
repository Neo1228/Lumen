//! The tree is a hierarchy: parents come from the layout containers.

use super::{by_key, exposed_keys, id_by_key, node};
use accesskit::{Action, NodeId, Role, TextPosition};
use lumen_ui::{AccessInfo, El, Live, Runtime, Size, col, row};

use crate::accessibility::{AccessTree, TreeInput};

fn tree_of<S: 'static>(rt: &Runtime<S>) -> (accesskit::TreeUpdate, AccessTree) {
    let mut tree = AccessTree::default();
    let update = tree.full(&TreeInput {
        scene: rt.scene(),
        focused_key: rt.focused_key(),
        window_px: (400, 300),
        scale: 1.0,
        title: Some("Test"),
    });
    (update, tree)
}

fn runtime<S: 'static>(state: S, view: fn(&S, &mut lumen_ui::Cx<S>) -> El) -> Runtime<S> {
    let mut rt = Runtime::new(state, view, (400.0, 300.0), lumen_ui::Env::default());
    rt.frame(0.0);
    rt
}

fn children_of(update: &accesskit::TreeUpdate, key: &str) -> Vec<NodeId> {
    by_key(update, key).children().to_vec()
}

fn item(key: &str, role: &str) -> El {
    row().key(key).role(role).label(key).size_px(100.0, 20.0)
}

#[test]
fn containers_with_roles_become_parents_of_their_content() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("window")
            .role("group")
            .size_px(400.0, 300.0)
            .child(
                col()
                    .key("sidebar")
                    .role("navigation")
                    .label("Sessions")
                    .size_px(200.0, 200.0)
                    .child(item("sidebar.first", "button").focusable(true))
                    .child(item("sidebar.second", "button").focusable(true)),
            )
            .child(item("main", "main"))
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    let root = node(&update, NodeId(0));
    assert_eq!(root.role(), Role::Window);
    assert_eq!(root.label(), Some("Test"));
    assert_eq!(root.children(), &[id_by_key(&update, "window")]);
    assert_eq!(
        children_of(&update, "window"),
        [id_by_key(&update, "sidebar"), id_by_key(&update, "main")]
    );
    assert_eq!(by_key(&update, "sidebar").role(), Role::Navigation);
    assert_eq!(
        children_of(&update, "sidebar"),
        [
            id_by_key(&update, "sidebar.first"),
            id_by_key(&update, "sidebar.second")
        ]
    );
}

#[test]
fn a_hidden_wrapper_does_not_break_the_parent_chain() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().key("list").role("list").size_px(200.0, 100.0).child(
            // No role, no label, not focusable: input plumbing, not exposed.
            row()
                .key("plumbing")
                .size_px(200.0, 40.0)
                .child(item("row.1", "listitem")),
        )
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    assert_eq!(exposed_keys(&update), ["list", "row.1"]);
    assert_eq!(children_of(&update, "list"), [id_by_key(&update, "row.1")]);
}

#[test]
fn options_without_a_listbox_get_one() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("picker")
            .role("dialog")
            .label("Pick a model")
            .size_px(300.0, 200.0)
            .child(item("opt.a", "option").checked(true).focusable(true))
            .child(item("opt.b", "option").focusable(true))
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    let dialog = children_of(&update, "picker");
    assert_eq!(
        dialog.len(),
        1,
        "both options sit under one synthetic listbox"
    );
    let listbox = node(&update, dialog[0]);
    assert_eq!(listbox.role(), Role::ListBox);
    assert_eq!(
        listbox.children(),
        &[id_by_key(&update, "opt.a"), id_by_key(&update, "opt.b")]
    );
    assert!(listbox.bounds().is_some());
    assert_eq!(by_key(&update, "opt.a").is_selected(), Some(true));
}

#[test]
fn an_explicit_listbox_is_used_as_is() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("lb")
            .role("listbox")
            .label("Models")
            .size_px(100.0, 100.0)
            .child(item("o1", "option"))
            .child(item("o2", "option"))
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    assert_eq!(
        update.nodes.len(),
        4,
        "root, listbox, two options: no extra group"
    );
    assert_eq!(by_key(&update, "lb").role(), Role::ListBox);
}

#[test]
fn menu_items_and_tabs_get_their_containers() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("root")
            .role("group")
            .size_px(300.0, 200.0)
            .child(item("menu.cut", "menuitem"))
            .child(item("menu.copy", "menuitem"))
            .child(item("divider", "separator"))
            .child(item("tab.a", "tab"))
            .child(item("tab.b", "tab"))
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    let kids: Vec<_> = children_of(&update, "root")
        .into_iter()
        .map(|id| node(&update, id).role())
        .collect();
    assert_eq!(kids, [Role::Menu, Role::Splitter, Role::TabList]);
}

#[test]
fn text_input_exposes_value_selection_and_a_text_run() {
    use lumen_input::KeyInput;
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().size_px(300.0, 100.0).child(
            El::text_input("name", "", 14.0, lumen_ui::Color::rgb(1, 1, 1)).placeholder("Name"),
        )
    }
    // The app keeps its initial value: typed text is not reset by the view.
    let mut rt = runtime((), view);
    assert!(rt.request_focus("name"));
    rt.frame(0.0);
    rt.input_key(&KeyInput::Text("a한e\u{301}b".to_owned()));
    rt.input_key(&KeyInput::Left);
    rt.frame(0.0);
    let (update, tree) = tree_of(&rt);
    let field = by_key(&update, "name");
    assert_eq!(field.role(), Role::TextInput);
    assert_eq!(field.label(), Some("Name"));
    assert_eq!(field.value(), Some("a한e\u{301}b"));
    assert!(field.supports_action(Action::SetValue));
    let run_id = field.children()[0];
    let run = node(&update, run_id);
    assert_eq!(run.role(), Role::TextRun);
    assert_eq!(run.character_lengths(), &[1, 3, 3, 1]);
    assert_eq!(run.word_starts(), &[0]);
    let selection = field.text_selection().expect("selection");
    assert_eq!(
        selection.focus,
        TextPosition {
            node: run_id,
            character_index: 3
        }
    );
    assert_eq!(selection.anchor, selection.focus);
    // The run resolves to its input for action dispatch.
    assert_eq!(tree.key_of(run_id), Some("name"));
    assert_eq!(update.focus, id_by_key(&update, "name"));
}

#[test]
fn slider_scrollview_and_live_region_carry_their_values() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .size_px(300.0, 200.0)
            .child(
                row()
                    .key("volume")
                    .role("slider")
                    .label("Volume")
                    .focusable(true)
                    .size_px(100.0, 20.0)
                    .access(AccessInfo::default().with_numeric(30.0, 0.0, 100.0, 5.0)),
            )
            .child(
                row()
                    .key("strip")
                    .scroll_x()
                    .scroll_content_width(600.0)
                    .size(Size::Fixed(200.0), Size::Fixed(40.0)),
            )
            .child(
                row()
                    .key("status")
                    .role("status")
                    .label("3 results")
                    .size_px(100.0, 20.0),
            )
            .child(
                row()
                    .key("error")
                    .label("Disk full")
                    .size_px(100.0, 20.0)
                    .access(
                        AccessInfo::default()
                            .with_live(Live::Assertive)
                            .with_expanded(false),
                    ),
            )
    }
    let mut rt = runtime((), view);
    rt.set_scroll_x("strip", 120.0);
    rt.frame(0.0);
    let (update, _) = tree_of(&rt);
    let volume = by_key(&update, "volume");
    assert_eq!(volume.numeric_value(), Some(30.0));
    assert_eq!(volume.min_numeric_value(), Some(0.0));
    assert_eq!(volume.max_numeric_value(), Some(100.0));
    assert_eq!(volume.numeric_value_step(), Some(5.0));
    assert!(volume.supports_action(Action::Increment) && volume.supports_action(Action::Decrement));

    let strip = by_key(&update, "strip");
    assert_eq!(strip.role(), Role::ScrollView);
    assert_eq!(strip.scroll_x(), Some(120.0));
    assert_eq!(strip.scroll_x_min(), Some(0.0));
    assert_eq!(strip.scroll_x_max(), Some(400.0));
    assert!(
        strip.supports_action(Action::ScrollLeft) && strip.supports_action(Action::ScrollRight)
    );

    assert_eq!(
        by_key(&update, "status").live(),
        Some(accesskit::Live::Polite)
    );
    let error = by_key(&update, "error");
    assert_eq!(error.live(), Some(accesskit::Live::Assertive));
    assert_eq!(error.is_expanded(), Some(false));
}

#[test]
fn announcements_become_alternating_live_nodes() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().size_px(100.0, 100.0)
    }
    let rt = runtime((), view);
    let mut tree = AccessTree::default();
    let at = |tree: &mut AccessTree| {
        tree.update(&TreeInput {
            scene: rt.scene(),
            focused_key: None,
            window_px: (100, 100),
            scale: 1.0,
            title: None,
        })
    };
    at(&mut tree);
    tree.announce("File saved", false);
    let first = at(&mut tree);
    let note = first
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Status)
        .expect("live node");
    assert_eq!(note.1.label(), Some("File saved"));
    assert_eq!(note.1.live(), Some(accesskit::Live::Polite));
    tree.announce("File saved", true);
    let second = at(&mut tree);
    let again = second
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Status)
        .expect("live node");
    assert_ne!(again.0, note.0, "the same text is a fresh live region");
    assert_eq!(again.1.live(), Some(accesskit::Live::Assertive));
}

#[test]
fn an_accessible_tree_groups_its_children_under_one_node() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().key("root").size_px(300.0, 200.0).child(
            El::accessible_tree(vec![
                item("inside.one", "button").focusable(true),
                item("inside.two", "button").focusable(true),
            ])
            .key("group")
            .label("Grouped controls"),
        )
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    assert_eq!(by_key(&update, "group").role(), Role::Group);
    assert_eq!(by_key(&update, "group").label(), Some("Grouped controls"));
    let children = children_of(&update, "group");
    assert!(
        children.contains(&id_by_key(&update, "inside.one")),
        "{children:?}"
    );
    assert!(
        children.contains(&id_by_key(&update, "inside.two")),
        "{children:?}"
    );
    assert_eq!(
        node(&update, id_by_key(&update, "inside.one")).role(),
        Role::Button
    );
}

#[test]
fn an_unkeyed_accessible_tree_gets_a_stable_structural_group() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("root")
            .size_px(300.0, 200.0)
            .child(El::accessible_tree(vec![
                item("wrapped", "button").focusable(true),
            ]))
    }
    let rt = runtime((), view);
    let mut tree = AccessTree::default();
    let at = |tree: &mut AccessTree| {
        tree.update(&TreeInput {
            scene: rt.scene(),
            focused_key: None,
            window_px: (300, 200),
            scale: 1.0,
            title: None,
        })
    };
    let first = at(&mut tree);
    let group = first
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Group)
        .map(|(id, _)| *id)
        .expect("an unlabeled group node is exposed");
    let mut again = AccessTree::default();
    let second = again.full(&TreeInput {
        scene: rt.scene(),
        focused_key: None,
        window_px: (300, 200),
        scale: 1.0,
        title: None,
    });
    assert!(
        second.nodes.iter().any(|(id, _)| *id == group),
        "id is stable across trees"
    );
    assert_eq!(
        node(&first, id_by_key(&first, "wrapped")).role(),
        Role::Button
    );
}

#[test]
fn heading_builder_exposes_role_and_level_and_keeps_other_access() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col()
            .key("window")
            .size_px(400.0, 300.0)
            .child(
                item("title", "group")
                    .access(AccessInfo::default().with_description("About"))
                    .heading(1),
            )
            .child(item("section", "group").heading(9))
    }
    let rt = runtime((), view);
    let (update, _) = tree_of(&rt);
    let title = by_key(&update, "title");
    assert_eq!(title.role(), Role::Heading);
    assert_eq!(title.level(), Some(1));
    assert_eq!(title.description(), Some("About"));
    assert_eq!(by_key(&update, "section").level(), Some(6));
}
