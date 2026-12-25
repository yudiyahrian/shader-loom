//! Turns a graph into a program. This is where the nodes get their meaning.

use crate::graph::{Graph, Node};
use crate::ir::{Each, Op, Param, Program, Type, Value, Whole};
use crate::kind::{Kind, Slot};
use std::collections::BTreeMap;

/// What happens to the numbers on the nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbers {
    /// They stay changeable, so a slider needs no new program.
    Live,
    /// They become part of the program, so the optimizer can work with them.
    Baked,
}

#[derive(Clone, Debug)]
pub struct Lowered {
    pub program: Program,
    /// Which value belongs to which node.
    pub values: BTreeMap<u32, Value>,
}

/// Translates the nodes that `wanted` depends on. Their values are the results of the program, in
/// the same order.
pub fn lower(graph: &Graph, wanted: &[u32], numbers: Numbers) -> Lowered {
    let mut program = Program::default();
    let position = program.push(Op::Position, Type::Vec2, Vec::new());
    let needed: std::collections::BTreeSet<u32> = wanted.iter().flat_map(|&id| graph.needed_for(id)).collect();
    let mut values: BTreeMap<u32, Value> = BTreeMap::new();
    for id in graph.order() {
        let Some(node) = graph.get(id).filter(|_| needed.contains(&id)) else { continue };
        let args = arguments(&mut program, id, node, position, &values, numbers);
        let value = translate(&mut program, node.kind, &args);
        if program.get(value).node.is_none() && value != position {
            program.code[value.0 as usize].node = Some(id);
        }
        values.insert(id, value);
    }
    program.results = wanted.iter().map(|id| values[id]).collect();
    Lowered { program, values }
}

fn arguments(
    program: &mut Program,
    id: u32,
    node: &Node,
    position: Value,
    values: &BTreeMap<u32, Value>,
    numbers: Numbers,
) -> Vec<Value> {
    let mut args = Vec::with_capacity(node.plugs.len());
    for (n, (plug, input)) in node.plugs.iter().zip(node.kind.inputs()).enumerate() {
        let value = match (plug.from, input.slot) {
            (Some(from), slot) => {
                let value = values[&from];
                slot.ty().map_or(value, |ty| program.convert(value, ty))
            }
            (None, Slot::Place) => position,
            (None, slot) => {
                let ty = slot.ty().unwrap_or(Type::Float);
                let op = match numbers {
                    Numbers::Live => Op::Param(Param { node: id, input: n as u8 }),
                    Numbers::Baked => Op::Constant(plug.value),
                };
                program.push(op, ty, Vec::new())
            }
        };
        args.push(value);
    }
    args
}

fn translate(p: &mut Program, kind: Kind, a: &[Value]) -> Value {
    match kind {
        Kind::Picture => p.each(Each::Clamp01, &[a[0]]),
        Kind::Position => Value(0),
        Kind::Time => {
            let time = p.push(Op::Time, Type::Float, Vec::new());
            p.mul(time, a[0])
        }
        Kind::Pointer => p.push(Op::Pointer, Type::Vec2, Vec::new()),
        Kind::Number | Kind::Color => a[0],

        Kind::Tile => {
            let scaled = p.mul(a[0], a[1]);
            let part = p.each(Each::Fract, &[scaled]);
            p.add_number(part, -0.5)
        }
        Kind::Cell => {
            let scaled = p.mul(a[0], a[1]);
            p.each(Each::Floor, &[scaled])
        }
        Kind::Rotate => p.rotate(a[0], a[1]),
        Kind::Move => {
            let by = p.join(&[a[1], a[2]]);
            p.sub(a[0], by)
        }
        Kind::Zoom => p.each(Each::Divide, &[a[0], a[1]]),
        Kind::Mirror | Kind::Absolute => p.each(Each::Absolute, &[a[0]]),
        Kind::Kaleidoscope => {
            let (angle, length) = (p.whole(Whole::Angle, &[a[0]]), p.whole(Whole::Length, &[a[0]]));
            let sector = p.mul(angle, a[1]);
            let sector = p.each(Each::Fract, &[sector]);
            let sector = p.add_number(sector, -0.5);
            let folded = p.each(Each::Absolute, &[sector]);
            let turns = p.each(Each::Divide, &[folded, a[1]]);
            let angle = p.mul_number(turns, std::f32::consts::TAU);
            let (x, y) = (p.each(Each::Cosine, &[angle]), p.each(Each::Sine, &[angle]));
            let direction = p.join(&[x, y]);
            p.mul(direction, length)
        }
        Kind::Twist => {
            let length = p.whole(Whole::Length, &[a[0]]);
            let turns = p.mul(length, a[1]);
            p.rotate(a[0], turns)
        }
        Kind::Warp => {
            let at = scaled(p, a[0], a[2], a[3]);
            let x = p.whole(Whole::Noise, &[at]);
            let far = p.add_number(at, 31.7);
            let y = p.whole(Whole::Noise, &[far]);
            let push = p.join(&[x, y]);
            let push = p.add_number(push, -0.5);
            let push = p.mul(push, a[1]);
            p.add(a[0], push)
        }
        Kind::Polar => {
            let (angle, length) = (p.whole(Whole::Angle, &[a[0]]), p.whole(Whole::Length, &[a[0]]));
            p.join(&[angle, length])
        }
        Kind::Ripple => {
            let length = p.whole(Whole::Length, &[a[0]]);
            let phase = p.mul(length, a[1]);
            let phase = p.sub(phase, a[3]);
            let phase = p.mul_number(phase, std::f32::consts::TAU);
            let wave = p.each(Each::Sine, &[phase]);
            let wave = p.mul(wave, a[2]);
            let stretch = p.add_number(wave, 1.0);
            p.mul(a[0], stretch)
        }

        Kind::Circle => {
            let length = p.whole(Whole::Length, &[a[0]]);
            inside(p, length, a[1], a[2])
        }
        Kind::Box => {
            let folded = p.each(Each::Absolute, &[a[0]]);
            let half = p.join(&[a[1], a[2]]);
            let over = p.sub(folded, half);
            let (x, y) = (p.part(over, 0), p.part(over, 1));
            let over = p.each(Each::Max, &[x, y]);
            let edge = p.number(0.0);
            inside(p, over, edge, a[3])
        }
        Kind::Ring => {
            let length = p.whole(Whole::Length, &[a[0]]);
            let away = p.sub(length, a[1]);
            let away = p.each(Each::Absolute, &[away]);
            let half = p.mul_number(a[2], 0.5);
            inside(p, away, half, a[3])
        }
        Kind::Polygon => {
            let (angle, length) = (p.whole(Whole::Angle, &[a[0]]), p.whole(Whole::Length, &[a[0]]));
            // A quarter turn, so that one corner points up.
            let angle = p.add_number(angle, 0.25);
            let side = p.mul(angle, a[1]);
            let side = p.each(Each::Fract, &[side]);
            let side = p.add_number(side, -0.5);
            let turns = p.each(Each::Divide, &[side, a[1]]);
            let angle = p.mul_number(turns, std::f32::consts::TAU);
            let cosine = p.each(Each::Cosine, &[angle]);
            let away = p.mul(length, cosine);
            inside(p, away, a[2], a[3])
        }
        Kind::Petal => {
            // From the middle to the right. It is where two circles overlap, and their radius follows
            // from the length and the width.
            let half = p.mul_number(a[1], 0.5);
            let (long, wide) = (p.mul(half, half), p.mul(a[2], a[2]));
            let sum = p.add(long, wide);
            let double = p.mul_number(a[2], 2.0);
            let radius = p.each(Each::Divide, &[sum, double]);
            let shift = p.sub(radius, a[2]);
            let (x, y) = (p.part(a[0], 0), p.part(a[0], 1));
            let x = p.sub(x, half);
            let y = p.each(Each::Absolute, &[y]);
            let y = p.add(y, shift);
            let to = p.join(&[x, y]);
            let away = p.whole(Whole::Length, &[to]);
            inside(p, away, radius, a[3])
        }
        Kind::Stripes => {
            let x = p.part(a[0], 0);
            let x = p.mul(x, a[1]);
            let x = p.each(Each::Fract, &[x]);
            let x = p.add_number(x, -0.5);
            let away = p.each(Each::Absolute, &[x]);
            let half = p.mul_number(a[2], 0.5);
            inside(p, away, half, a[3])
        }
        Kind::Checker => {
            let cell = p.mul(a[0], a[1]);
            let cell = p.each(Each::Floor, &[cell]);
            let (x, y) = (p.part(cell, 0), p.part(cell, 1));
            let sum = p.add(x, y);
            let half = p.mul_number(sum, 0.5);
            let odd = p.each(Each::Fract, &[half]);
            p.mul_number(odd, 2.0)
        }
        Kind::Glow => {
            let length = p.whole(Whole::Length, &[a[0]]);
            let light = p.each(Each::Divide, &[a[1], length]);
            let limit = p.number(4.0);
            p.each(Each::Min, &[light, limit])
        }

        Kind::Noise => textured(p, Whole::Noise, a),
        Kind::Clouds => textured(p, Whole::Clouds, a),
        Kind::Cells => textured(p, Whole::Cells, a),
        Kind::Walls => textured(p, Whole::Walls, a),
        Kind::Random => {
            let place = if p.ty(a[0]) == Type::Vec3 {
                let (x, y) = (p.part(a[0], 0), p.part(a[0], 1));
                p.join(&[x, y])
            } else {
                p.convert(a[0], Type::Vec2)
            };
            p.whole(Whole::Hash, &[place])
        }

        Kind::Add => p.add(a[0], a[1]),
        Kind::Subtract => p.sub(a[0], a[1]),
        Kind::Multiply => p.mul(a[0], a[1]),
        Kind::Divide => p.each(Each::Divide, &[a[0], a[1]]),
        Kind::Smaller => p.each(Each::Min, &[a[0], a[1]]),
        Kind::Larger => p.each(Each::Max, &[a[0], a[1]]),
        Kind::Mix | Kind::Blend => p.each(Each::Mix, &[a[0], a[1], a[2]]),
        Kind::Threshold => p.whole(Whole::Step, &[a[0], a[1], a[2]]),
        Kind::Wave => {
            let phase = p.mul(a[0], a[1]);
            let phase = p.mul_number(phase, std::f32::consts::TAU);
            let wave = p.each(Each::Sine, &[phase]);
            let wave = p.mul_number(wave, 0.5);
            p.add_number(wave, 0.5)
        }
        Kind::Steps => {
            let scaled = p.mul(a[0], a[1]);
            let step = p.each(Each::Floor, &[scaled]);
            p.each(Each::Divide, &[step, a[1]])
        }
        Kind::Fraction => p.each(Each::Fract, &[a[0]]),
        Kind::Power => p.each(Each::Power, &[a[0], a[1]]),
        Kind::Invert => p.number_minus(1.0, a[0]),
        Kind::X => p.part(a[0], 0),
        Kind::Y => p.part(a[0], 1),
        Kind::Length => p.whole(Whole::Length, &[a[0]]),
        Kind::Pair => p.join(&[a[0], a[1]]),

        Kind::Palette => {
            let zero = p.number(0.0);
            let double = p.mul_number(a[2], 2.0);
            let offset = p.join(&[zero, a[2], double]);
            let base = p.add(a[0], a[1]);
            let phase = p.add(offset, base);
            let phase = p.mul_number(phase, std::f32::consts::TAU);
            let wave = p.each(Each::Cosine, &[phase]);
            let wave = p.mul_number(wave, 0.5);
            p.add_number(wave, 0.5)
        }
        Kind::Hue => {
            // A turn around the line from black to white.
            let angle = p.mul_number(a[1], std::f32::consts::TAU);
            let (sine, cosine) = (p.each(Each::Sine, &[angle]), p.each(Each::Cosine, &[angle]));
            let [r, g, b] = [0, 1, 2].map(|n| p.part(a[0], n));
            let sum = p.add(r, g);
            let sum = p.add(sum, b);
            let grey = p.mul_number(sum, 1.0 / 3.0);
            let across = [(b, g), (r, b), (g, r)].map(|(x, y)| p.sub(x, y));
            let across = p.join(&across);
            let across = p.mul_number(across, 1.0 / 3.0_f32.sqrt());
            let turned = p.mul(across, sine);
            let kept = p.mul(a[0], cosine);
            let rest = p.number_minus(1.0, cosine);
            let rest = p.mul(rest, grey);
            let sum = p.add(kept, turned);
            p.add(sum, rest)
        }
        Kind::Light => {
            let centered = p.add_number(a[0], -0.5);
            let stretched = p.mul(centered, a[2]);
            let back = p.add_number(stretched, 0.5);
            p.add(back, a[1])
        }
    }
}

/// 1 while `away` is smaller than `limit`, then softly 0.
fn inside(p: &mut Program, away: Value, limit: Value, softness: Value) -> Value {
    p.whole(Whole::Step, &[limit, away, softness])
}

/// `place * scale + drift`
fn scaled(p: &mut Program, place: Value, scale: Value, drift: Value) -> Value {
    let at = p.mul(place, scale);
    p.add(at, drift)
}

fn textured(p: &mut Program, texture: Whole, a: &[Value]) -> Value {
    let at = scaled(p, a[0], a[1], a[2]);
    p.whole(texture, &[at])
}
