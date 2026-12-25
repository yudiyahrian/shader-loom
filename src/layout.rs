//! How big nodes are, and how to put them in order.

use crate::graph::Graph;
use crate::kind::{Group, Kind};
use std::collections::BTreeMap;

pub const HEAD: f32 = 24.0;
pub const ROW: f32 = 22.0;
const FOOT: f32 = 6.0;
/// Room between two columns of nodes.
const GAP_X: f32 = 38.0;
const GAP_Y: f32 = 18.0;

/// The sizes of nodes. On a phone, the picture is at the top of the screen, so its node is small.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    picture: (f32, f32),
}

impl Measure {
    pub const WIDE: Self = Self { picture: (360.0, 270.0) };
    pub const NARROW: Self = Self { picture: (116.0, 66.0) };

    pub const fn is_wide(self) -> bool {
        self.picture.0 > 200.0
    }

    /// The size of the picture on a node.
    pub const fn picture(self, kind: Kind) -> (f32, f32) {
        if matches!(kind.group(), Group::End) { self.picture } else { (116.0, 66.0) }
    }

    pub fn size(self, kind: Kind) -> (f32, f32) {
        let (width, height) = self.picture(kind);
        (width, HEAD + height + kind.inputs().len() as f32 * ROW + FOOT)
    }

    /// Where threads go in, measured from the top of the node.
    pub fn input_height(self, kind: Kind, input: usize) -> f32 {
        HEAD + self.picture(kind).1 + (input as f32 + 0.5) * ROW + FOOT / 2.0
    }

    /// Where the thread comes out: in the middle of the picture.
    pub fn output_height(self, kind: Kind) -> f32 {
        HEAD + self.picture(kind).1 / 2.0
    }

    /// Puts all nodes into columns, so that every thread runs from left to right. The picture stays
    /// where it is, at the right end.
    pub fn tidy(self, graph: &mut Graph) {
        let order = graph.order();
        let mut column: BTreeMap<u32, usize> = BTreeMap::from([(Graph::PICTURE, 0)]);
        // Backwards, so that everyone who uses a node already has a column.
        for &id in order.iter().rev() {
            let mine = *column.entry(id).or_insert(1);
            for from in graph.get(id).into_iter().flat_map(|node| &node.plugs).filter_map(|plug| plug.from) {
                let there = column.entry(from).or_insert(0);
                *there = (*there).max(mine + 1);
            }
        }
        let Some(picture) = graph.get(Graph::PICTURE) else { return };
        let (right, middle) = (picture.x, picture.y + self.size(picture.kind).1 / 2.0);

        let last = column.values().copied().max().unwrap_or(0);
        for n in 1..=last {
            // Every node wants to be level with the inputs it is tied to.
            let mut wishes: Vec<(f32, f32, u32)> = Vec::new();
            for (&id, _) in column.iter().filter(|&(_, &column)| column == n) {
                let Some(node) = graph.get(id) else { continue };
                let mut wanted = Vec::new();
                for (_, user) in graph.nodes() {
                    for (input, _) in user.plugs.iter().enumerate().filter(|(_, plug)| plug.from == Some(id)) {
                        // The picture is so big that the middle of it looks better.
                        let goal = if user.kind == Kind::Picture {
                            middle
                        } else {
                            user.y + self.input_height(user.kind, input)
                        };
                        wanted.push(goal - self.output_height(node.kind));
                    }
                }
                let height = self.size(node.kind).1;
                let top = if wanted.is_empty() { middle } else { wanted.iter().sum::<f32>() / wanted.len() as f32 };
                wishes.push((top, height, id));
            }
            wishes.sort_by(|a, b| a.0.total_cmp(&b.0));
            let x = right - n as f32 * (self.size(Kind::Noise).0 + GAP_X);
            for (id, y) in without_overlap(&wishes) {
                graph.place(id, x, y);
            }
        }
    }

    /// The corner and the size of everything together.
    pub fn bounds(self, graph: &Graph) -> [f32; 4] {
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (_, node) in graph.nodes() {
            let (width, height) = self.size(node.kind);
            bounds = [
                bounds[0].min(node.x),
                bounds[1].min(node.y),
                bounds[2].max(node.x + width),
                bounds[3].max(node.y + height),
            ];
        }
        bounds
    }
}

/// Moves as little as possible until nothing overlaps. Nodes that touch become a block, and a block
/// goes where its nodes want to be on average.
fn without_overlap(wishes: &[(f32, f32, u32)]) -> Vec<(u32, f32)> {
    struct Block {
        top: f32,
        height: f32,
        /// The sum of what each node wants for the top of the block.
        sum: f32,
        nodes: Vec<(u32, f32)>,
    }
    let mut blocks: Vec<Block> = Vec::new();
    for &(top, height, id) in wishes {
        blocks.push(Block { top, height: height + GAP_Y, sum: top, nodes: vec![(id, 0.0)] });
        while let [.., above, below] = blocks.as_slice()
            && above.top + above.height > below.top
        {
            let Some(below) = blocks.pop() else { break };
            let Some(above) = blocks.last_mut() else { break };
            above.sum += below.sum - above.height * below.nodes.len() as f32;
            above.nodes.extend(below.nodes.iter().map(|(id, offset)| (*id, offset + above.height)));
            above.height += below.height;
            above.top = above.sum / above.nodes.len() as f32;
        }
    }
    blocks.iter().flat_map(|block| block.nodes.iter().map(|(id, offset)| (*id, block.top + offset))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::Preset;

    #[test]
    fn nothing_overlaps_and_threads_run_to_the_right() {
        for preset in Preset::ALL {
            let graph = preset.graph();
            let nodes: Vec<_> = graph.nodes().collect();
            for (n, (_, a)) in nodes.iter().enumerate() {
                for (_, b) in &nodes[n + 1..] {
                    let ((aw, ah), (bw, bh)) = (Measure::WIDE.size(a.kind), Measure::WIDE.size(b.kind));
                    let apart = a.x + aw <= b.x || b.x + bw <= a.x || a.y + ah <= b.y || b.y + bh <= a.y;
                    assert!(apart, "{preset:?}: {:?} and {:?}", a.kind, b.kind);
                }
                for from in a.plugs.iter().filter_map(|plug| plug.from) {
                    let from = graph.get(from).unwrap();
                    assert!(
                        from.x + Measure::WIDE.size(from.kind).0 < a.x,
                        "{preset:?}: {:?} to {:?}",
                        from.kind,
                        a.kind
                    );
                }
            }
        }
    }
}
