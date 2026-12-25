//! Runs a program on the processor instead of the graphics card, for one pixel.
//!
//! The optimizer uses it to work out constants, and the tests use it to check that a program means
//! the same before and after. Every function here has a twin in `glsl.rs`.

use crate::ir::{Each, Op, Param, Program, Type, Whole};
use std::f32::consts::TAU;

pub type Number = [f32; 3];

/// What a pixel knows about the world.
#[derive(Clone, Copy, Debug)]
pub struct Pixel {
    pub position: [f32; 2],
    pub pointer: [f32; 2],
    pub time: f32,
}

/// Calculates every value of the program. Unused components are 0.
pub fn run(program: &Program, pixel: Pixel, param: impl Fn(Param) -> Number) -> Vec<Number> {
    let mut values: Vec<Number> = Vec::with_capacity(program.code.len());
    for instruction in &program.code {
        let args: Vec<(Number, Type)> =
            instruction.args.iter().map(|&arg| (values[arg.0 as usize], program.ty(arg))).collect();
        let value = match instruction.op {
            Op::Param(which) => param(which),
            Op::Position => [pixel.position[0], pixel.position[1], 0.0],
            Op::Pointer => [pixel.pointer[0], pixel.pointer[1], 0.0],
            Op::Time => [pixel.time; 3],
            op => apply(op, instruction.ty, &args),
        };
        values.push(only(value, instruction.ty));
    }
    values
}

/// Sets the components that a type does not have to 0.
fn only(value: Number, ty: Type) -> Number {
    std::array::from_fn(|n| if n < ty.size() { value[n] } else { 0.0 })
}

/// Everything that depends on nothing but its arguments.
pub fn apply(op: Op, ty: Type, args: &[(Number, Type)]) -> Number {
    let a = |n: usize| args[n].0;
    match op {
        Op::Constant(value) => value,
        Op::Convert => convert(a(0), args[0].1, ty),
        Op::Part(n) => [a(0)[usize::from(n)]; 3],
        Op::Join => std::array::from_fn(|n| args.get(n).map_or(0.0, |arg| arg.0[0])),
        Op::Each(function) => std::array::from_fn(|n| {
            let get = |k: usize| args.get(k).map_or(0.0, |arg| arg.0[n]);
            each(function, get(0), get(1), get(2))
        }),
        Op::Whole(function) => {
            let place = [a(0)[0], a(0)[1]];
            let number = match function {
                Whole::Step => step(a(0)[0], a(1)[0], a(2)[0]),
                Whole::Length => (0..args[0].1.size()).map(|n| a(0)[n] * a(0)[n]).sum::<f32>().sqrt(),
                Whole::Angle => place[1].atan2(place[0]) / TAU + 0.5,
                Whole::Hash => hash(place),
                Whole::Noise => noise(place),
                Whole::Clouds => clouds(place),
                Whole::Cells => cells(place)[0],
                Whole::Walls => cells(place)[1],
            };
            [number; 3]
        }
        Op::Param(_) | Op::Position | Op::Pointer | Op::Time => unreachable!("these need a pixel"),
    }
}

pub fn convert(value: Number, from: Type, to: Type) -> Number {
    match (from, to) {
        (Type::Float, _) => [value[0]; 3],
        (Type::Vec3, Type::Float) => [value[0] * 0.299 + value[1] * 0.587 + value[2] * 0.114; 3],
        _ => value,
    }
}

fn each(function: Each, a: f32, b: f32, c: f32) -> f32 {
    match function {
        Each::Add => a + b,
        Each::Subtract => a - b,
        Each::Multiply => a * b,
        Each::Divide => a / if b.abs() < 1e-4 { 1e-4 } else { b },
        Each::Min => a.min(b),
        Each::Max => a.max(b),
        Each::Power => a.abs().max(1e-6).powf(b),
        Each::Mix => a + (b - a) * c,
        Each::Sine => a.sin(),
        Each::Cosine => a.cos(),
        Each::Fract => a - a.floor(),
        Each::Floor => a.floor(),
        Each::Absolute => a.abs(),
        Each::Clamp01 => a.clamp(0.0, 1.0),
    }
}

fn step(value: f32, edge: f32, softness: f32) -> f32 {
    let half = softness.abs().max(0.004) * 0.5;
    let t = ((value - edge + half) / (2.0 * half)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whole numbers in, a number from 0 to 1 out. Uses integers, because the sine trick that is often
/// used for this looks different on every graphics card.
fn hash(place: [f32; 2]) -> f32 {
    let [x, y] = place.map(|v| v.floor() as i32 as u32);
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

fn noise(place: [f32; 2]) -> f32 {
    let cell = place.map(f32::floor);
    let part = [place[0] - cell[0], place[1] - cell[1]];
    let ease = part.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    // A slope in a random direction at every corner, mixed smoothly.
    let corner = |dx: f32, dy: f32| {
        let angle = hash([cell[0] + dx, cell[1] + dy]) * TAU;
        angle.cos() * (part[0] - dx) + angle.sin() * (part[1] - dy)
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let low = mix(corner(0.0, 0.0), corner(1.0, 0.0), ease[0]);
    let high = mix(corner(0.0, 1.0), corner(1.0, 1.0), ease[0]);
    0.5 + 0.7 * mix(low, high, ease[1])
}

fn clouds(mut place: [f32; 2]) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.5);
    for _ in 0..5 {
        sum += weight * noise(place);
        let [x, y] = place;
        place = [1.6 * x - 1.2 * y + 7.3, 1.2 * x + 1.6 * y + 3.1];
        weight *= 0.5;
    }
    sum / 0.968_75
}

/// The distance to the nearest point and to the nearest wall.
fn cells(place: [f32; 2]) -> [f32; 2] {
    let cell = place.map(f32::floor);
    let part = [place[0] - cell[0], place[1] - cell[1]];
    let (mut first, mut second) = (8.0_f32, 8.0_f32);
    for dy in [-1.0, 0.0, 1.0] {
        for dx in [-1.0, 0.0, 1.0] {
            let at = [cell[0] + dx, cell[1] + dy];
            let x = dx + hash(at) - part[0];
            let y = dy + hash([at[0] + 57.0, at[1] + 113.0]) - part[1];
            let distance = (x * x + y * y).sqrt();
            if distance < first {
                second = first;
                first = distance;
            } else {
                second = second.min(distance);
            }
        }
    }
    [first, second - first]
}
