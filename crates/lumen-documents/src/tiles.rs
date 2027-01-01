//! The pixels of a pattern tile, known before one is made.

use tiny_skia::Transform;
use usvg::{Group, ImageKind, Node, Paint, Path, Pattern, Tree};

/// Pixels of one tile, at the size it is drawn, that no helper could hold: each takes four bytes.
const MAX_TILE_PIXELS: f32 = (crate::MEMORY_LIMIT_MIB as u64 * 1024 * 1024 / 4) as f32;
/// Nodes looked at. Patterns inside patterns multiply; beyond this the helper's limits decide.
const MAX_LOOKED_AT: usize = 100_000;

/// Whether every tile of `tree`, drawn under `transform`, is within the limit.
pub(crate) fn fit(tree: &Tree, transform: Transform) -> bool {
    let mut looked_at = 0;
    let mut groups: Vec<(&Group, Transform)> = vec![(tree.root(), transform)];
    while let Some((group, base)) = groups.pop() {
        groups.extend(group.mask().map(|mask| (mask.root(), base)));
        groups.extend(group.clip_path().map(|clip| (clip.root(), base)));
        for node in group.children() {
            looked_at += 1;
            if looked_at > MAX_LOOKED_AT {
                return true;
            }
            match node {
                Node::Group(inner) => groups.push((inner, base)),
                Node::Text(text) => groups.push((text.flattened(), base)),
                Node::Image(image) => {
                    if let ImageKind::SVG(inner) = image.kind() {
                        groups.push((inner.root(), base.pre_concat(image.abs_transform())));
                    }
                }
                Node::Path(path) => {
                    for pattern in patterns(path) {
                        // As `resvg` computes the size of the tile.
                        let (x, y) = base
                            .pre_concat(path.abs_transform())
                            .pre_concat(pattern.transform())
                            .get_scale();
                        let (width, height) = (pattern.rect().width(), pattern.rect().height());
                        let pixels = (width * x) * (height * y);
                        if !pixels.is_finite() || pixels > MAX_TILE_PIXELS {
                            return false;
                        }
                        groups.push((pattern.root(), Transform::from_scale(x, y)));
                    }
                }
            }
        }
    }
    true
}

fn patterns(path: &Path) -> impl Iterator<Item = &Pattern> {
    let fill = path.fill().map(usvg::Fill::paint);
    let stroke = path.stroke().map(usvg::Stroke::paint);
    fill.into_iter()
        .chain(stroke)
        .filter_map(|paint| match paint {
            Paint::Pattern(pattern) => Some(&**pattern),
            _ => None,
        })
}
