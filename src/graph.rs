//! Nodes and the threads between them.

use crate::ir::Type;
use crate::kind::{Kind, Slot};
use std::collections::{BTreeMap, BTreeSet};

/// More would be slow on a phone, and nobody could find their way around.
pub const MOST_NODES: usize = 120;

/// One input of a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plug {
    pub from: Option<u32>,
    /// Counts while there is no thread. Kept meanwhile, so that pulling out a thread brings it back.
    pub value: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub plugs: Vec<Plug>,
}

/// Why a thread cannot be tied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The node would depend on itself.
    Circle,
    /// There is no such node or input.
    Nowhere,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    nodes: BTreeMap<u32, Node>,
}

impl Graph {
    /// The picture always has this number.
    pub const PICTURE: u32 = 0;

    /// Only a picture, nothing else.
    pub fn new() -> Self {
        let mut graph = Self { nodes: BTreeMap::new() };
        graph.insert(Self::PICTURE, Kind::Picture, 0.0, 0.0);
        graph
    }

    fn insert(&mut self, id: u32, kind: Kind, x: f32, y: f32) {
        let plugs = kind.inputs().iter().map(|input| Plug { from: None, value: input.slot.start() }).collect();
        self.nodes.insert(id, Node { kind, x, y, plugs });
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }

    pub fn nodes(&self) -> impl DoubleEndedIterator<Item = (u32, &Node)> {
        self.nodes.iter().map(|(&id, node)| (id, node))
    }

    pub fn get(&self, id: u32) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn place(&mut self, id: u32, x: f32, y: f32) {
        if let Some(node) = self.nodes.get_mut(&id) {
            (node.x, node.y) = (x, y);
        }
    }

    /// Adds a node. There is only one picture, and there is a limit.
    pub fn add(&mut self, kind: Kind, x: f32, y: f32) -> Option<u32> {
        if kind == Kind::Picture || self.nodes.len() >= MOST_NODES {
            return None;
        }
        let id = self.nodes.keys().last().map_or(1, |last| last + 1);
        self.insert(id, kind, x, y);
        Some(id)
    }

    /// Removes a node and every thread to it. The picture stays.
    pub fn remove(&mut self, id: u32) -> bool {
        if id == Self::PICTURE || self.nodes.remove(&id).is_none() {
            return false;
        }
        for plug in self.nodes.values_mut().flat_map(|node| &mut node.plugs) {
            if plug.from == Some(id) {
                plug.from = None;
            }
        }
        true
    }

    pub fn set(&mut self, id: u32, input: usize, value: [f32; 3]) {
        if let Some(node) = self.nodes.get_mut(&id)
            && let Some(plug) = node.plugs.get_mut(input)
        {
            plug.value = node.kind.inputs()[input].slot.limit(value);
        }
    }

    /// Ties a thread from the end of one node to an input of another.
    pub fn connect(&mut self, from: u32, to: u32, input: usize) -> Result<(), Refusal> {
        self.check(from, to, input)?;
        self.nodes.get_mut(&to).ok_or(Refusal::Nowhere)?.plugs[input].from = Some(from);
        Ok(())
    }

    pub fn check(&self, from: u32, to: u32, input: usize) -> Result<(), Refusal> {
        let there = self.get(to).is_some_and(|node| input < node.plugs.len());
        if !there || self.get(from).is_none() || from == Self::PICTURE {
            return Err(Refusal::Nowhere);
        }
        if self.needed_for(from).contains(&to) { Err(Refusal::Circle) } else { Ok(()) }
    }

    pub fn disconnect(&mut self, id: u32, input: usize) {
        if let Some(plug) = self.nodes.get_mut(&id).and_then(|node| node.plugs.get_mut(input)) {
            plug.from = None;
        }
    }

    /// This node and everything it is made of.
    pub fn needed_for(&self, id: u32) -> BTreeSet<u32> {
        let mut found = BTreeSet::from([id]);
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            for from in self.nodes[&id].plugs.iter().filter_map(|plug| plug.from) {
                if found.insert(from) {
                    open.push(from);
                }
            }
        }
        found
    }

    /// All nodes, every one after the nodes it depends on.
    pub fn order(&self) -> Vec<u32> {
        fn visit(graph: &Graph, id: u32, seen: &mut BTreeSet<u32>, order: &mut Vec<u32>) {
            if seen.insert(id) {
                for from in graph.nodes[&id].plugs.iter().filter_map(|plug| plug.from) {
                    visit(graph, from, seen, order);
                }
                order.push(id);
            }
        }
        let (mut seen, mut order) = (BTreeSet::new(), Vec::with_capacity(self.nodes.len()));
        for &id in self.nodes.keys() {
            visit(self, id, &mut seen, &mut order);
        }
        order
    }

    /// Which type comes out of a node, if this comes in.
    fn result(kind: Kind, plugs: &[Option<Type>]) -> Type {
        use Kind::*;
        let any = || {
            let slots = kind.inputs().iter().zip(plugs);
            let types = slots.filter(|(input, _)| matches!(input.slot, Slot::Any(..))).filter_map(|(_, ty)| *ty);
            types.max().unwrap_or(Type::Float)
        };
        match kind {
            Position | Pointer | Tile | Cell | Rotate | Move | Zoom | Mirror | Kaleidoscope | Twist | Warp | Polar
            | Ripple | Pair => Type::Vec2,
            Picture | Color | Palette | Blend | Hue | Light => Type::Vec3,
            Add | Subtract | Multiply | Divide | Smaller | Larger | Mix | Steps | Fraction | Absolute | Power
            | Invert => any(),
            _ => Type::Float,
        }
    }

    /// The type of every node.
    pub fn types(&self) -> BTreeMap<u32, Type> {
        let mut types = BTreeMap::new();
        for id in self.order() {
            let node = &self.nodes[&id];
            let plugs: Vec<_> = node.plugs.iter().map(|plug| plug.from.map(|from| types[&from])).collect();
            types.insert(id, Self::result(node.kind, &plugs));
        }
        types
    }

    /// Everything about the graph that a program depends on. Two graphs with the same shape only
    /// differ in numbers, so the same program can draw both.
    pub fn same_shape(&self, other: &Self) -> bool {
        self.nodes.len() == other.nodes.len()
            && self.nodes.iter().zip(&other.nodes).all(|((id_a, a), (id_b, b))| {
                id_a == id_b && a.kind == b.kind && a.plugs.iter().zip(&b.plugs).all(|(a, b)| a.from == b.from)
            })
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_is_refused() {
        let mut graph = Graph::new();
        let a = graph.add(Kind::Noise, 0.0, 0.0).unwrap();
        let b = graph.add(Kind::Rotate, 0.0, 0.0).unwrap();
        let c = graph.add(Kind::Circle, 0.0, 0.0).unwrap();
        assert_eq!(graph.connect(a, b, 1), Ok(()));
        assert_eq!(graph.connect(b, c, 0), Ok(()));
        assert_eq!(graph.connect(c, a, 1), Err(Refusal::Circle));
        assert_eq!(graph.connect(a, a, 0), Err(Refusal::Circle));
        assert_eq!(graph.connect(Graph::PICTURE, a, 0), Err(Refusal::Nowhere));
        assert_eq!(graph.connect(a, c, 9), Err(Refusal::Nowhere));
    }

    #[test]
    fn the_biggest_type_wins() {
        let mut graph = Graph::new();
        let place = graph.add(Kind::Position, 0.0, 0.0).unwrap();
        let color = graph.add(Kind::Color, 0.0, 0.0).unwrap();
        let add = graph.add(Kind::Add, 0.0, 0.0).unwrap();
        assert_eq!(graph.types()[&add], Type::Float);
        graph.connect(place, add, 0).unwrap();
        assert_eq!(graph.types()[&add], Type::Vec2);
        graph.connect(color, add, 1).unwrap();
        assert_eq!(graph.types()[&add], Type::Vec3);
    }

    #[test]
    fn a_removed_node_leaves_no_loose_thread() {
        let mut graph = Graph::new();
        let a = graph.add(Kind::Color, 0.0, 0.0).unwrap();
        graph.connect(a, Graph::PICTURE, 0).unwrap();
        assert!(graph.remove(a));
        assert_eq!(graph.get(Graph::PICTURE).unwrap().plugs[0].from, None);
        assert!(!graph.remove(Graph::PICTURE), "the picture stays");
    }
}
