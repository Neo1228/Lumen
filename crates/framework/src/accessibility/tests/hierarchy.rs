//! The tree is a hierarchy: parents come from the layout containers.

use super::{by_key, id_by_key, node};
use accesskit::{NodeId, Role};
use lumen_ui::{El, Runtime, col, row};

use crate::accessibility::{AccessTree, TreeInput};

/// Non-`Copy` state for views that read none.
struct Stateless;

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
    fn view(_: &Stateless, _: &mut lumen_ui::Cx<Stateless>) -> El {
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
    let rt = runtime(Stateless, view);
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
fn an_accessible_tree_groups_its_children_under_one_node() {
    fn view(_: &Stateless, _: &mut lumen_ui::Cx<Stateless>) -> El {
        col().key("root").size_px(300.0, 200.0).child(
            El::accessible_tree(vec![
                item("inside.one", "button").focusable(true),
                item("inside.two", "button").focusable(true),
            ])
            .key("group")
            .label("Grouped controls"),
        )
    }
    let rt = runtime(Stateless, view);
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
