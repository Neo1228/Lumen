//! The stateful tree: hierarchy from the scene, stable ids, incremental updates.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use accesskit::{Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate};
use lumen_ui::{HitTarget, Scene};

use super::nodes::{Container, container_for, hit_node, push_text_run};

/// Stable node id of the window root.
pub(super) const ROOT_NODE_ID: NodeId = NodeId(0);

/// Everything one tree build reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TreeInput<'a> {
    pub(crate) scene: &'a Scene,
    pub(crate) focused_key: Option<&'a str>,
    pub(crate) window_px: (u32, u32),
    pub(crate) scale: f32,
    pub(crate) title: Option<&'a str>,
}

/// What was last sent to the platform, plus the key <-> id tables.
#[derive(Debug, Default)]
pub(crate) struct AccessTree {
    sent: HashMap<NodeId, Node>,
    sent_focus: Option<NodeId>,
    ids: HashMap<Arc<str>, NodeId>,
    keys: HashMap<NodeId, Arc<str>>,
    announcement: Option<(bool, lumen_ui::Announcement)>,
}

/// One visible hit with its place in the scene.
pub(super) struct Entry<'a> {
    pub(super) hit: &'a HitTarget,
    pub(super) key: &'a str,
}

/// A node under construction: its AccessKit node and the children it owns
/// outright (a text input's text run); element children are wired later.
pub(super) struct Built {
    pub(super) id: NodeId,
    pub(super) node: Node,
    pub(super) own: Vec<NodeId>,
}

impl AccessTree {
    /// Key of the element behind `id` (a synthetic grouping or text-run node
    /// resolves to nothing, except a text run, which resolves to its input).
    pub(crate) fn key_of(&self, id: NodeId) -> Option<&str> {
        let key = self.keys.get(&id)?.split('\u{0}').next()?;
        (!key.is_empty()).then_some(key)
    }

    /// Queue a screen-reader announcement (shown by the next update).
    pub(crate) fn announce(&mut self, text: &str, assertive: bool) {
        let flip = self.announcement.as_ref().is_none_or(|(flip, _)| !flip);
        self.announcement = Some((
            flip,
            lumen_ui::Announcement {
                text: text.to_owned(),
                assertive,
            },
        ));
    }

    /// The whole tree (initial request from the platform, or after a reset).
    pub(crate) fn full(&mut self, input: &TreeInput<'_>) -> TreeUpdate {
        self.sent.clear();
        self.sent_focus = None;
        self.update(input)
    }

    /// The nodes that changed since the last update (none when only the focus
    /// moved or nothing did). The first update carries the whole tree.
    pub(crate) fn update(&mut self, input: &TreeInput<'_>) -> TreeUpdate {
        let first = self.sent.is_empty();
        let (built, focus) = self.build(input);
        let mut next: HashMap<NodeId, Node> = HashMap::with_capacity(built.len());
        let mut nodes = Vec::new();
        for item in built {
            if first || self.sent.get(&item.id) != Some(&item.node) {
                nodes.push((item.id, item.node.clone()));
            }
            next.insert(item.id, item.node);
        }
        self.sent = next;
        self.sent_focus = Some(focus);
        let tree = first.then(|| {
            let mut info = TreeInfo::new(ROOT_NODE_ID);
            info.toolkit_name = Some("Lumen".to_owned());
            info
        });
        TreeUpdate {
            nodes,
            tree,
            tree_id: TreeId::ROOT,
            focus,
        }
    }

    /// Id of the text run inside the text input `key`.
    pub(super) fn id_for_run(&mut self, key: &str) -> NodeId {
        self.id_for(&format!("{key}\u{0}run"))
    }

    fn id_for(&mut self, key: &str) -> NodeId {
        if let Some(id) = self.ids.get(key) {
            return *id;
        }
        let mut raw = fnv(key);
        while raw == 0 || self.keys.contains_key(&NodeId(raw)) {
            raw = raw.wrapping_add(1);
        }
        let (key, id): (Arc<str>, NodeId) = (Arc::from(key), NodeId(raw));
        self.ids.insert(Arc::clone(&key), id);
        self.keys.insert(id, key);
        id
    }

    /// All nodes in document order (root first) and the focused id.
    fn build(&mut self, input: &TreeInput<'_>) -> (Vec<Built>, NodeId) {
        let scene = input.scene;
        let scale = if input.scale.is_finite() && input.scale > 0.0 {
            input.scale
        } else {
            1.0
        };
        let entries = visible_entries(scene);
        let slot_of: HashMap<&str, usize> = entries
            .iter()
            .enumerate()
            .map(|(slot, entry)| (entry.key, slot))
            .collect();
        let (children, top) = hierarchy(scene, &entries, &slot_of);

        let mut out: Vec<Built> = Vec::with_capacity(entries.len() + 2);
        out.push(Built {
            id: ROOT_NODE_ID,
            node: root_node(input),
            own: Vec::new(),
        });
        let mut at: Vec<usize> = Vec::with_capacity(entries.len());
        for entry in &entries {
            let id = self.id_for(entry.key);
            let mut node = hit_node(entry.hit, entry.key, scale, scene);
            let own = push_text_run(self, entry.hit, entry.key, scale, &mut node, &mut out);
            at.push(out.len());
            out.push(Built {
                id,
                node,
                own: own.into_iter().collect(),
            });
        }
        // Wire element children, adding list/menu/tab-list groups where the
        // markup left out the container a child needs.
        let mut groups = Vec::new();
        let mut wired: Vec<(usize, Vec<NodeId>)> = Vec::with_capacity(entries.len() + 1);
        for (slot, list) in children.iter().enumerate() {
            let parent = Parent {
                role: out[at[slot]].node.role(),
                key: entries[slot].key,
            };
            wired.push((
                at[slot],
                self.group(&entries, &at, &out, list, &parent, &mut groups),
            ));
        }
        let root = Parent {
            role: Role::Window,
            key: "",
        };
        wired.push((0, self.group(&entries, &at, &out, &top, &root, &mut groups)));
        for (index, ids) in wired {
            let built = &mut out[index];
            let mut all = std::mem::take(&mut built.own);
            all.extend(ids);
            if !all.is_empty() {
                built.node.set_children(all);
            }
        }
        out.extend(groups);
        self.push_announcement(&mut out);
        let focus = input
            .focused_key
            .and_then(|key| slot_of.get(key))
            .map_or(ROOT_NODE_ID, |slot| out[at[*slot]].id);
        self.prune(&out);
        (out, focus)
    }

    fn push_announcement(&mut self, out: &mut Vec<Built>) {
        let Some((flip, note)) = self.announcement.clone() else {
            return;
        };
        // Two alternating nodes: a repeated message is a new live region each time.
        let id = self.id_for(if flip {
            "\u{0}announce\u{0}a"
        } else {
            "\u{0}announce\u{0}b"
        });
        let mut node = Node::new(Role::Status);
        node.set_label(note.text.as_str());
        node.set_live(if note.assertive {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
        node.set_live_atomic();
        node.set_bounds(Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        });
        out.push(Built {
            id,
            node,
            own: Vec::new(),
        });
        if let Some(root) = out.first_mut() {
            let mut ids = root.node.children().to_vec();
            ids.push(id);
            root.node.set_children(ids);
        }
    }

    /// Ids to attach to a parent for its element children `list`; consecutive
    /// children that need a container the parent is not (options outside a
    /// listbox, items outside a menu ...) go under one synthetic group node.
    fn group(
        &mut self,
        entries: &[Entry<'_>],
        at: &[usize],
        built: &[Built],
        list: &[usize],
        parent: &Parent<'_>,
        groups: &mut Vec<Built>,
    ) -> Vec<NodeId> {
        let mut ids = Vec::with_capacity(list.len());
        let mut run: Vec<usize> = Vec::new();
        let mut run_for: Option<Container> = None;
        for &slot in list {
            let role = built[at[slot]].node.role();
            let needs = container_for(role).filter(|container| !container.accepts(parent.role));
            if needs.is_none() || needs != run_for {
                self.flush_group(
                    entries,
                    at,
                    built,
                    &mut run,
                    run_for.take(),
                    parent,
                    &mut ids,
                    groups,
                );
            }
            match needs {
                Some(container) => {
                    run_for = Some(container);
                    run.push(slot);
                }
                None => ids.push(built[at[slot]].id),
            }
        }
        self.flush_group(
            entries, at, built, &mut run, run_for, parent, &mut ids, groups,
        );
        ids
    }

    #[allow(clippy::too_many_arguments, reason = "internal helper of `group`")]
    fn flush_group(
        &mut self,
        entries: &[Entry<'_>],
        at: &[usize],
        built: &[Built],
        run: &mut Vec<usize>,
        container: Option<Container>,
        parent: &Parent<'_>,
        ids: &mut Vec<NodeId>,
        groups: &mut Vec<Built>,
    ) {
        let (Some(container), Some(first)) = (container, run.first().copied()) else {
            return;
        };
        let id = self.id_for(&format!(
            "\u{0}group\u{0}{}\u{0}{}",
            parent.key, entries[first].key
        ));
        let mut node = Node::new(container.role());
        let mut bounds: Option<Rect> = None;
        let mut kids = Vec::with_capacity(run.len());
        for slot in run.drain(..) {
            let child = &built[at[slot]];
            kids.push(child.id);
            if let Some(b) = child.node.bounds() {
                bounds = Some(bounds.map_or(b, |union| union.union(b)));
            }
        }
        if let Some(bounds) = bounds {
            node.set_bounds(bounds);
        }
        node.set_children(kids);
        ids.push(id);
        groups.push(Built {
            id,
            node,
            own: Vec::new(),
        });
    }

    /// Sizes of the id tables (bounded-growth tests).
    #[cfg(test)]
    pub(super) fn table_lens(&self) -> (usize, usize) {
        (self.ids.len(), self.keys.len())
    }

    /// Forget ids of nodes that left the tree.
    fn prune(&mut self, built: &[Built]) {
        let live: HashSet<NodeId> = built.iter().map(|b| b.id).collect();
        self.keys.retain(|id, _| live.contains(id));
        self.ids.retain(|_, id| live.contains(id));
    }
}

/// The parent of a list of children while grouping.
struct Parent<'a> {
    role: Role,
    key: &'a str,
}

/// Children per visible entry and the entries with no visible ancestor.
/// The parent of an entry is its nearest ancestor *hit* that is visible, so a
/// hidden (anonymous or lower-layer) wrapper does not break the chain.
fn hierarchy(
    scene: &Scene,
    entries: &[Entry<'_>],
    slot_of: &HashMap<&str, usize>,
) -> (Vec<Vec<usize>>, Vec<usize>) {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    let mut top: Vec<usize> = Vec::new();
    for (slot, entry) in entries.iter().enumerate() {
        let mut next = entry.hit.parent;
        let mut parent = None;
        while let Some(index) = next {
            let Some(ancestor) = scene.hits.get(index as usize) else {
                break;
            };
            if let Some(key) = ancestor.key.as_deref()
                && key != entry.key
                && let Some(found) = slot_of.get(key)
            {
                parent = Some(*found);
                break;
            }
            next = ancestor.parent;
        }
        match parent {
            Some(parent) => children[parent].push(slot),
            None => top.push(slot),
        }
    }
    (children, top)
}

fn root_node(input: &TreeInput<'_>) -> Node {
    let mut root = Node::new(Role::Window);
    if let Some(title) = input.title.map(str::trim).filter(|t| !t.is_empty()) {
        root.set_label(title);
    }
    root.set_bounds(Rect {
        x0: 0.0,
        y0: 0.0,
        x1: f64::from(input.window_px.0),
        y1: f64::from(input.window_px.1),
    });
    root
}

fn fnv(key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Visible, de-duplicated hits in accessibility order.
///
/// Mirrors runtime focus isolation: when an overlay layer holds any
/// interactive target, lower layers are hidden from assistive tech. For a
/// duplicated key, the first occurrence keeps its slot unless a higher-layer
/// copy replaces its data.
pub(super) fn visible_entries(scene: &Scene) -> Vec<Entry<'_>> {
    let active_layer = scene
        .hits
        .iter()
        .filter(|hit| hit.press || hit.focusable)
        .map(|hit| hit.layer)
        .max()
        .unwrap_or(0);
    let mut entries: Vec<Entry<'_>> = Vec::new();
    let scrolling: HashSet<&str> = scene
        .scrolls
        .iter()
        .filter_map(|region| region.key.as_deref())
        .collect();
    // Slot of each key's first occurrence: dedupe is O(n), not a scan per hit.
    let mut slots: HashMap<&str, usize> = HashMap::with_capacity(scene.hits.len());
    for hit in &scene.hits {
        if hit.layer < active_layer {
            continue;
        }
        let Some(key) = hit.key.as_deref() else {
            continue;
        };
        if key.is_empty() || (is_anonymous_hit(hit) && !scrolling.contains(key)) {
            continue;
        }
        match slots.get(key) {
            Some(slot) => {
                let existing = &mut entries[*slot];
                if hit.layer > existing.hit.layer {
                    existing.hit = hit;
                }
            }
            None => {
                slots.insert(key, entries.len());
                entries.push(Entry { hit, key });
            }
        }
    }
    entries
}

/// A hit region with no label, no role and no focus: pure input plumbing
/// (transcript line hit areas, drag regions). Exposing it would announce a
/// button named after its internal key, so it stays out of the tree.
fn is_anonymous_hit(hit: &HitTarget) -> bool {
    hit.label.as_deref().is_none_or(str::is_empty) && hit.role.is_none() && !hit.focusable
}
