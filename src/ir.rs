//! The language between the graph and GLSL.
//!
//! A program is a list of instructions. Each one has exactly one value and only uses values from
//! further up, so there is nothing to sort and nothing that could run in a circle.

use std::fmt;

/// Ordered by size: a smaller type can always become a bigger one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Type {
    Float,
    Vec2,
    Vec3,
}

impl Type {
    pub const fn size(self) -> usize {
        match self {
            Self::Float => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
        }
    }

    pub const fn glsl(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
        }
    }
}

/// The place of a value in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Value(pub u32);

/// Something that belongs to a node and can be changed without compiling again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Param {
    pub node: u32,
    pub input: u8,
}

/// Functions that take each component on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Each {
    Add,
    Subtract,
    Multiply,
    /// Dividing by almost nothing gives a big number, not a hole in the picture.
    Divide,
    Min,
    Max,
    Power,
    Mix,
    Sine,
    Cosine,
    Fract,
    Floor,
    Absolute,
    Clamp01,
}

/// Functions with their own idea of what goes in and what comes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Whole {
    /// value, edge, softness: 0 below the edge, 1 above it
    Step,
    Length,
    /// The angle of a place, from 0 to 1 for a whole turn
    Angle,
    /// A number that looks random, but is always the same for the same place
    Hash,
    Noise,
    Clouds,
    /// The distance to the nearest of many scattered points
    Cells,
    /// The distance to the wall between two of these points
    Walls,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Constant([f32; 3]),
    Param(Param),
    /// Where the pixel is: 0, 0 is the middle, and the shorter side goes from -1 to 1
    Position,
    Pointer,
    Time,
    /// Makes a value bigger (0.5 becomes 0.5, 0.5) or smaller
    Convert,
    /// One component: 0, 1 or 2
    Part(u8),
    /// Builds a vector from single numbers
    Join,
    Each(Each),
    Whole(Whole),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instruction {
    pub op: Op,
    pub ty: Type,
    pub args: Vec<Value>,
    /// The node whose result this is, if any. Gives the value its name.
    pub node: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub code: Vec<Instruction>,
    /// The values somebody asked for.
    pub results: Vec<Value>,
}

impl Program {
    pub fn get(&self, value: Value) -> &Instruction {
        &self.code[value.0 as usize]
    }

    pub fn ty(&self, value: Value) -> Type {
        self.get(value).ty
    }

    pub fn push(&mut self, op: Op, ty: Type, args: Vec<Value>) -> Value {
        debug_assert!(args.iter().all(|arg| (arg.0 as usize) < self.code.len()));
        self.code.push(Instruction { op, ty, args, node: None });
        Value(self.code.len() as u32 - 1)
    }

    /// How many instructions really do something on the graphics card.
    pub fn work(&self) -> usize {
        let free = |op: &Op| matches!(op, Op::Constant(_) | Op::Param(_) | Op::Position | Op::Pointer | Op::Time);
        self.code.iter().filter(|instruction| !free(&instruction.op)).count()
    }

    /// For every value, how often it is used.
    pub fn uses(&self) -> Vec<u32> {
        let mut uses = vec![0; self.code.len()];
        for arg in self.code.iter().flat_map(|instruction| &instruction.args) {
            uses[arg.0 as usize] += 1;
        }
        uses
    }

    // The rest makes building programs short to write.

    pub fn number(&mut self, value: f32) -> Value {
        self.push(Op::Constant([value; 3]), Type::Float, Vec::new())
    }

    pub fn convert(&mut self, value: Value, ty: Type) -> Value {
        if self.ty(value) == ty { value } else { self.push(Op::Convert, ty, vec![value]) }
    }

    /// Applies a function to each component. Smaller values grow to the size of the biggest one.
    pub fn each(&mut self, function: Each, args: &[Value]) -> Value {
        let ty = args.iter().map(|&arg| self.ty(arg)).max().unwrap_or(Type::Float);
        let args = args.iter().map(|&arg| self.convert(arg, ty)).collect();
        self.push(Op::Each(function), ty, args)
    }

    pub fn whole(&mut self, function: Whole, args: &[Value]) -> Value {
        self.push(Op::Whole(function), Type::Float, args.to_vec())
    }

    pub fn part(&mut self, value: Value, n: u8) -> Value {
        if self.ty(value) == Type::Float { value } else { self.push(Op::Part(n), Type::Float, vec![value]) }
    }

    pub fn join(&mut self, parts: &[Value]) -> Value {
        let ty = if parts.len() == 2 { Type::Vec2 } else { Type::Vec3 };
        self.push(Op::Join, ty, parts.to_vec())
    }

    pub fn add(&mut self, a: Value, b: Value) -> Value {
        self.each(Each::Add, &[a, b])
    }

    pub fn sub(&mut self, a: Value, b: Value) -> Value {
        self.each(Each::Subtract, &[a, b])
    }

    pub fn mul(&mut self, a: Value, b: Value) -> Value {
        self.each(Each::Multiply, &[a, b])
    }

    pub fn add_number(&mut self, a: Value, b: f32) -> Value {
        let b = self.number(b);
        self.add(a, b)
    }

    pub fn mul_number(&mut self, a: Value, b: f32) -> Value {
        let b = self.number(b);
        self.mul(a, b)
    }

    /// `number - a`
    pub fn number_minus(&mut self, number: f32, a: Value) -> Value {
        let number = self.number(number);
        self.sub(number, a)
    }

    /// Turns a place around the middle. The angle is in whole turns.
    pub fn rotate(&mut self, place: Value, turns: Value) -> Value {
        let angle = self.mul_number(turns, std::f32::consts::TAU);
        let (sine, cosine) = (self.each(Each::Sine, &[angle]), self.each(Each::Cosine, &[angle]));
        let (x, y) = (self.part(place, 0), self.part(place, 1));
        let (a, b, c, d) = (self.mul(x, cosine), self.mul(y, sine), self.mul(x, sine), self.mul(y, cosine));
        let (x, y) = (self.sub(a, b), self.add(c, d));
        self.join(&[x, y])
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, instruction) in self.code.iter().enumerate() {
            write!(f, "%{n}: {} = {:?}", instruction.ty.glsl(), instruction.op)?;
            for arg in &instruction.args {
                write!(f, " %{}", arg.0)?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}
