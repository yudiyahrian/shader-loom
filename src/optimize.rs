//! Makes a program shorter without changing what it draws.
//!
//! One walk from the top to the bottom is enough, because an instruction only uses values from
//! further up, and those are already as simple as they can be. For every instruction:
//!
//! 1. **Fold**: if everything that goes in is known, work it out now.
//! 2. **Simplify**: `x * 1` is `x`, one part of a vector is the number it was built from, and so on.
//! 3. **Share**: if the same thing was calculated before, use that.
//!
//! What nobody uses in the end is left out.

use crate::eval;
use crate::ir::{Each, Instruction, Op, Program, Type, Value};
use std::collections::HashMap;

/// What the optimizer did, for the person who wants to know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub before: usize,
    pub after: usize,
}

pub fn optimize(program: &Program) -> (Program, Report) {
    let mut builder = Builder::default();
    let mut new: Vec<Value> = Vec::with_capacity(program.code.len());
    for instruction in &program.code {
        let args = instruction.args.iter().map(|arg| new[arg.0 as usize]).collect();
        let value = builder.build(instruction.op, instruction.ty, args);
        // The first node that has a value gives it its name.
        let names = &mut builder.program.code[value.0 as usize].node;
        *names = names.or(instruction.node);
        new.push(value);
    }
    let mut program_out = builder.program;
    program_out.results = program.results.iter().map(|result| new[result.0 as usize]).collect();
    let program_out = sweep(&program_out);
    let report = Report { before: program.work(), after: program_out.work() };
    (program_out, report)
}

/// An instruction as something that can be looked up. Numbers count as equal if their bits are.
type Key = (u8, [u32; 3], Type, Vec<Value>);

fn key(op: Op, ty: Type, args: &[Value]) -> Key {
    let (class, detail) = match op {
        Op::Constant(value) => (0, value.map(f32::to_bits)),
        Op::Param(param) => (1, [param.node, u32::from(param.input), 0]),
        Op::Position => (2, [0; 3]),
        Op::Pointer => (3, [0; 3]),
        Op::Time => (4, [0; 3]),
        Op::Convert => (5, [0; 3]),
        Op::Part(n) => (6, [u32::from(n), 0, 0]),
        Op::Join => (7, [0; 3]),
        Op::Each(function) => (8, [function as u32, 0, 0]),
        Op::Whole(function) => (9, [function as u32, 0, 0]),
    };
    let mut args = args.to_vec();
    // a + b is b + a
    if matches!(op, Op::Each(Each::Add | Each::Multiply | Each::Min | Each::Max)) {
        args.sort();
    }
    (class, detail, ty, args)
}

#[derive(Default)]
struct Builder {
    program: Program,
    known: HashMap<Key, Value>,
}

impl Builder {
    /// Returns a value that is the same as this instruction, and as cheap as possible.
    fn build(&mut self, op: Op, ty: Type, args: Vec<Value>) -> Value {
        if let Some(value) = self.fold(op, ty, &args) {
            return self.intern(Op::Constant(value), ty, Vec::new());
        }
        if let Some(value) = self.simplify(op, ty, &args) {
            return value;
        }
        self.intern(op, ty, args)
    }

    fn intern(&mut self, op: Op, ty: Type, args: Vec<Value>) -> Value {
        let key = key(op, ty, &args);
        if let Some(&value) = self.known.get(&key) {
            return value;
        }
        let value = self.program.push(op, ty, args);
        self.known.insert(key, value);
        value
    }

    fn constant(&self, value: Value) -> Option<[f32; 3]> {
        match self.program.get(value).op {
            Op::Constant(number) => Some(number),
            _ => None,
        }
    }

    /// The number, if every component is this same known number.
    fn same(&self, value: Value) -> Option<f32> {
        let number = self.constant(value)?;
        let size = self.program.ty(value).size();
        number[..size].iter().all(|&n| n == number[0]).then_some(number[0])
    }

    fn fold(&self, op: Op, ty: Type, args: &[Value]) -> Option<[f32; 3]> {
        if matches!(op, Op::Param(_) | Op::Position | Op::Pointer | Op::Time) {
            return None;
        }
        let args: Option<Vec<_>> = args.iter().map(|&arg| Some((self.constant(arg)?, self.program.ty(arg)))).collect();
        let value = eval::apply(op, ty, &args?);
        let size = ty.size();
        // The cosine of a quarter turn is zero. A computer gets something like -0.00000004, because
        // it cannot write down all of pi.
        let is_wave = matches!(op, Op::Each(Each::Sine | Each::Cosine));
        let is_zero = |n: usize| n >= size || is_wave && value[n].abs() < 1e-6;
        let value = std::array::from_fn(|n| if is_zero(n) { 0.0 } else { value[n] });
        value.iter().all(|n| n.is_finite()).then_some(value)
    }

    fn simplify(&mut self, op: Op, ty: Type, args: &[Value]) -> Option<Value> {
        match op {
            Op::Convert => {
                // Bigger and back again.
                let inner = self.program.get(args[0]);
                let back = inner.op == Op::Convert && ty == Type::Float && self.program.ty(inner.args[0]) == ty;
                back.then(|| inner.args[0])
            }
            Op::Part(n) => {
                let inner = self.program.get(args[0]);
                match inner.op {
                    Op::Join => Some(inner.args[usize::from(n)]),
                    Op::Convert if self.program.ty(inner.args[0]) == Type::Float => Some(inner.args[0]),
                    _ => None,
                }
            }
            Op::Join => {
                // Taken apart and put together again.
                let first = self.program.get(args[0]);
                let whole = *first.args.first()?;
                let intact = self.program.ty(whole) == ty
                    && args.iter().enumerate().all(|(n, &arg)| {
                        let part = self.program.get(arg);
                        part.op == Op::Part(n as u8) && part.args[0] == whole
                    });
                intact.then_some(whole)
            }
            Op::Each(function) => self.simplify_each(function, ty, args),
            _ => None,
        }
    }

    fn simplify_each(&mut self, function: Each, ty: Type, args: &[Value]) -> Option<Value> {
        let is = |builder: &Self, n: usize, number: f32| builder.same(args[n]) == Some(number);
        match function {
            Each::Add if is(self, 0, 0.0) => return Some(args[1]),
            Each::Add | Each::Subtract if is(self, 1, 0.0) => return Some(args[0]),
            Each::Multiply if is(self, 0, 1.0) => return Some(args[1]),
            Each::Multiply | Each::Divide if is(self, 1, 1.0) => return Some(args[0]),
            Each::Multiply if is(self, 0, 0.0) || is(self, 1, 0.0) => {
                return Some(self.intern(Op::Constant([0.0; 3]), ty, Vec::new()));
            }
            Each::Mix if is(self, 2, 0.0) || args[0] == args[1] => return Some(args[0]),
            Each::Mix if is(self, 2, 1.0) => return Some(args[1]),
            _ => {}
        }

        // x / 4 is x * 0.25, which is faster and can be combined with the next multiplication.
        if function == Each::Divide
            && let Some(number) = self.same(args[1]).filter(|number| number.abs() >= 1e-4)
        {
            let inverse = self.intern(Op::Constant([1.0 / number; 3]), ty, Vec::new());
            return Some(self.build(Op::Each(Each::Multiply), ty, vec![args[0], inverse]));
        }

        // (x * 2) * 3 is x * 6, and the same for +.
        if matches!(function, Each::Add | Each::Multiply) {
            for (outer, inner) in [(args[1], args[0]), (args[0], args[1])] {
                let within = self.program.get(inner);
                if within.op != Op::Each(function) || self.constant(outer).is_none() {
                    continue;
                }
                let (a, b) = (within.args[0], within.args[1]);
                for (number, rest) in [(b, a), (a, b)] {
                    if self.constant(number).is_some() {
                        let number = self.build(Op::Each(function), ty, vec![number, outer]);
                        return Some(self.build(Op::Each(function), ty, vec![rest, number]));
                    }
                }
            }
        }

        // The same number in every component: calculate it once and copy it.
        if ty != Type::Float {
            let single: Option<Vec<Value>> = args.iter().map(|&arg| self.single(arg)).collect();
            if let Some(single) = single {
                let value = self.build(Op::Each(function), Type::Float, single);
                return Some(self.build(Op::Convert, ty, vec![value]));
            }
        }
        None
    }

    /// The one number a vector was made from.
    fn single(&mut self, value: Value) -> Option<Value> {
        let instruction = self.program.get(value);
        if instruction.op == Op::Convert && self.program.ty(instruction.args[0]) == Type::Float {
            return Some(instruction.args[0]);
        }
        let number = self.same(value)?;
        Some(self.intern(Op::Constant([number, 0.0, 0.0]), Type::Float, Vec::new()))
    }
}

/// Leaves out everything that no result needs.
fn sweep(program: &Program) -> Program {
    let mut needed = vec![false; program.code.len()];
    for result in &program.results {
        needed[result.0 as usize] = true;
    }
    for (n, instruction) in program.code.iter().enumerate().rev() {
        if needed[n] {
            for arg in &instruction.args {
                needed[arg.0 as usize] = true;
            }
        }
    }
    let mut new = vec![Value(0); program.code.len()];
    let mut out = Program::default();
    for (n, instruction) in program.code.iter().enumerate().filter(|&(n, _)| needed[n]) {
        let args = instruction.args.iter().map(|arg| new[arg.0 as usize]).collect();
        new[n] = Value(out.code.len() as u32);
        out.code.push(Instruction { args, ..instruction.clone() });
    }
    out.results = program.results.iter().map(|result| new[result.0 as usize]).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_numbers_disappear() {
        let mut program = Program::default();
        let place = program.push(Op::Position, Type::Vec2, Vec::new());
        let two = program.number(2.0);
        let three = program.number(3.0);
        let six = program.mul(two, three);
        let scaled = program.mul(place, six);
        let zero = program.sub(six, six);
        let sum = program.add(scaled, zero);
        program.results = vec![sum];
        let (short, report) = optimize(&program);
        assert_eq!(report.after, 1, "only position * 6 is left:\n{short}");
    }

    #[test]
    fn a_quarter_turn_only_swaps_the_axes() {
        let mut program = Program::default();
        let place = program.push(Op::Position, Type::Vec2, Vec::new());
        let quarter = program.number(std::f32::consts::FRAC_PI_2);
        let (sine, cosine) = (program.each(Each::Sine, &[quarter]), program.each(Each::Cosine, &[quarter]));
        let (x, y) = (program.part(place, 0), program.part(place, 1));
        let (a, b) = (program.mul(x, cosine), program.mul(y, sine));
        program.results = vec![program.add(a, b)];
        let (short, report) = optimize(&program);
        assert_eq!(report.after, 1, "only position.y is left:\n{short}");
    }

    #[test]
    fn the_same_thing_is_calculated_once() {
        let mut program = Program::default();
        let place = program.push(Op::Position, Type::Vec2, Vec::new());
        let (x, y) = (program.part(place, 0), program.part(place, 1));
        let (a, b) = (program.add(x, y), program.add(y, x));
        let product = program.mul(a, b);
        let whole = program.join(&[x, y]);
        let sum = program.add(whole, product);
        program.results = vec![sum];
        let (short, _) = optimize(&program);
        assert_eq!(short.work(), 6, "two parts, one sum, one product, one copy, one sum:\n{short}");
    }
}
