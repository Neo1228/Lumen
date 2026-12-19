//! Commit graph layout: assigns every commit of a topologically ordered log a lane and works
//! out the line pieces each row draws. Pure and deterministic; the view draws the pieces as
//! rectangles (vertical runs and horizontal elbows), so no curve primitive is needed.

/// Colours a lane cycles through (an index into the view's palette).
pub const LANE_COLORS: usize = 6;

/// One commit as the layout needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraphInput {
    pub id: String,
    pub parents: Vec<String>,
}

/// A line piece in the upper half of a row: from the top edge of `from` down to the middle
/// of the row, ending at the node when `to_node` is set (a branch joining the commit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopPiece {
    pub lane: usize,
    pub color: usize,
    /// The line ends at this row's commit (it bends horizontally into the node).
    pub to_node: bool,
}

/// A line piece in the lower half of a row: from the middle of the row to the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BottomPiece {
    /// Lane the piece starts in (the node's lane for a parent link).
    pub from: usize,
    /// Lane the piece reaches at the bottom edge.
    pub to: usize,
    pub color: usize,
}

/// The drawing of one row of the graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphRow {
    pub lane: usize,
    pub color: usize,
    /// More than one parent: the node is a merge.
    pub merge: bool,
    pub top: Vec<TopPiece>,
    pub bottom: Vec<BottomPiece>,
    /// Lanes in use anywhere in this row (for the column count).
    pub width: usize,
}

#[derive(Clone)]
struct Lane {
    expects: String,
    color: usize,
}

/// Lay out `commits` (children before parents, as `git log --topo-order` prints them).
#[allow(
    clippy::too_many_lines,
    reason = "one pass over the commits that assigns lanes; splitting it would thread the lane table through helpers"
)]
pub(crate) fn layout(commits: &[GraphInput]) -> Vec<GraphRow> {
    let mut lanes: Vec<Option<Lane>> = Vec::new();
    let mut next_color = 0usize;
    let mut rows = Vec::with_capacity(commits.len());
    let fresh_color = |n: &mut usize| {
        let color = *n % LANE_COLORS;
        *n += 1;
        color
    };
    for commit in commits {
        let waiting: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.as_ref().is_some_and(|l| l.expects == commit.id))
            .map(|(i, _)| i)
            .collect();
        // Lines that reach this row from above exist before the commit takes a lane: a branch
        // tip has nothing above it.
        let top: Vec<TopPiece> = lanes
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                l.as_ref().map(|l| TopPiece {
                    lane: i,
                    color: l.color,
                    to_node: l.expects == commit.id,
                })
            })
            .collect();
        let lane = match waiting.first() {
            Some(&i) => i,
            None => {
                let slot = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                    lanes.push(None);
                    lanes.len() - 1
                });
                lanes[slot] = Some(Lane {
                    expects: commit.id.clone(),
                    color: fresh_color(&mut next_color),
                });
                slot
            }
        };
        let color = lanes[lane].as_ref().map_or(0, |l| l.color);
        let mut row = GraphRow {
            lane,
            color,
            merge: commit.parents.len() > 1,
            top,
            ..GraphRow::default()
        };
        // Every lane that waited for this commit ends here.
        for &i in &waiting {
            if i != lane {
                lanes[i] = None;
            }
        }
        // First parent continues in the node's lane.
        match commit.parents.first() {
            Some(first) => {
                // A lane that already expects this parent absorbs the link (a join below).
                let existing = lanes
                    .iter()
                    .enumerate()
                    .find(|(i, l)| *i != lane && l.as_ref().is_some_and(|l| l.expects == *first))
                    .map(|(i, _)| i);
                match existing {
                    Some(target) => {
                        let tcolor = lanes[target].as_ref().map_or(color, |l| l.color);
                        row.bottom.push(BottomPiece {
                            from: lane,
                            to: target,
                            color: tcolor,
                        });
                        lanes[lane] = None;
                    }
                    None => {
                        lanes[lane] = Some(Lane {
                            expects: first.clone(),
                            color,
                        });
                        row.bottom.push(BottomPiece {
                            from: lane,
                            to: lane,
                            color,
                        });
                    }
                }
            }
            None => lanes[lane] = None,
        }
        for parent in commit.parents.iter().skip(1) {
            let existing = lanes
                .iter()
                .position(|l| l.as_ref().is_some_and(|l| l.expects == *parent));
            let (target, pcolor) = match existing {
                Some(i) => (i, lanes[i].as_ref().map_or(0, |l| l.color)),
                None => {
                    let slot = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                        lanes.push(None);
                        lanes.len() - 1
                    });
                    let pcolor = fresh_color(&mut next_color);
                    lanes[slot] = Some(Lane {
                        expects: parent.clone(),
                        color: pcolor,
                    });
                    (slot, pcolor)
                }
            };
            row.bottom.push(BottomPiece {
                from: lane,
                to: target,
                color: pcolor,
            });
        }
        // Lanes that pass through untouched.
        for (i, l) in lanes.iter().enumerate() {
            let Some(l) = l else { continue };
            let touched = row.bottom.iter().any(|b| b.to == i);
            if i != lane && !touched && row.top.iter().any(|t| t.lane == i && !t.to_node) {
                row.bottom.push(BottomPiece {
                    from: i,
                    to: i,
                    color: l.color,
                });
            }
        }
        let widest = row
            .top
            .iter()
            .map(|t| t.lane)
            .chain(row.bottom.iter().flat_map(|b| [b.from, b.to]))
            .chain([lane])
            .max()
            .unwrap_or(0);
        row.width = widest + 1;
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(row);
    }
    rows
}

/// Number of lane columns the whole graph needs.
pub(crate) fn columns<'a>(rows: impl Iterator<Item = &'a GraphRow>) -> usize {
    rows.map(|r| r.width).max().unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, parents: &[&str]) -> GraphInput {
        GraphInput {
            id: id.into(),
            parents: parents.iter().map(|p| (*p).into()).collect(),
        }
    }

    #[test]
    fn linear_history_stays_in_lane_zero() {
        let rows = layout(&[c("c", &["b"]), c("b", &["a"]), c("a", &[])]);
        assert!(rows.iter().all(|r| r.lane == 0 && r.width == 1));
        assert!(rows[0].top.is_empty());
        assert_eq!(rows[2].bottom, vec![]);
        assert_eq!(rows[1].top.len(), 1);
    }

    #[test]
    fn merge_opens_a_second_lane_and_the_branch_rejoins() {
        // m merges a (first parent) and b; both descend from base.
        let rows = layout(&[
            c("m", &["a", "b"]),
            c("a", &["base"]),
            c("b", &["base"]),
            c("base", &[]),
        ]);
        assert!(rows[0].merge);
        assert_eq!(rows[0].bottom.len(), 2);
        assert_eq!(rows[1].lane, 0);
        assert_eq!(rows[2].lane, 1);
        // The branch commit b links to base, which sits in lane 0: an elbow back.
        assert_eq!(
            rows[2].bottom,
            vec![BottomPiece {
                from: 1,
                to: 0,
                color: rows[0].color
            }]
        );
        // base receives lane 0 only; lane 1 ended above it.
        assert_eq!(rows[3].lane, 0);
        assert_eq!(rows[3].top.iter().filter(|t| t.to_node).count(), 1);
        assert_eq!(columns(rows.iter()), 2);
    }

    #[test]
    fn two_children_of_one_parent_join_at_it() {
        let rows = layout(&[c("x", &["p"]), c("y", &["p"]), c("p", &[])]);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(rows[1].lane, 1);
        assert_eq!(rows[1].bottom.len(), 1);
        assert_eq!((rows[1].bottom[0].from, rows[1].bottom[0].to), (1, 0));
        assert_eq!(rows[2].lane, 0);
        assert_eq!(rows[2].top.iter().filter(|t| t.to_node).count(), 1);
    }

    #[test]
    fn colors_are_stable_down_a_lane() {
        let rows = layout(&[c("c", &["b"]), c("b", &["a"]), c("a", &[])]);
        assert!(rows.iter().all(|r| r.color == rows[0].color));
    }

    #[test]
    fn unrelated_tips_get_separate_lanes() {
        let rows = layout(&[
            c("t1", &["r1"]),
            c("t2", &["r2"]),
            c("r1", &[]),
            c("r2", &[]),
        ]);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(rows[1].lane, 1);
        assert_eq!(rows[2].lane, 0);
        assert_eq!(rows[3].lane, 1);
    }
}
