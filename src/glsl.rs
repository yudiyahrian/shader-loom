//! Writes a program as GLSL that a person would want to read.

use crate::graph::Graph;
use crate::ir::{Each, Instruction, Op, Param, Program, Type, Value, Whole};
use crate::kind::Kind;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Where a changeable number lives: which vector of `u`, and its first component.
pub type Seats = BTreeMap<Param, (usize, usize)>;

/// Gives every changeable number a seat. Small ones share a vector, because phones do not have many.
pub fn seats(program: &Program) -> (Seats, usize) {
    let (mut seats, mut free) = (Seats::new(), Vec::<usize>::new());
    for instruction in &program.code {
        if let Op::Param(param) = instruction.op {
            let size = instruction.ty.size();
            let row = free.iter().position(|&used| used + size <= 4).unwrap_or_else(|| {
                free.push(0);
                free.len() - 1
            });
            seats.entry(param).or_insert_with(|| {
                let seat = (row, free[row]);
                free[row] += size;
                seat
            });
        }
    }
    (seats, free.len())
}

const DECLARE: &str = "uniform vec2 size;\nuniform vec2 pointer;\nuniform float time;\nuniform int probe;\n";

/// The big picture: the first result, for every pixel.
pub fn screen(program: &Program, graph: &Graph) -> String {
    let writer = Writer::new(program, graph, false);
    let body = writer.body(|_, _| String::new());
    let color = &body.names[program.results[0].0 as usize].0;
    let main = format!("{}    color = vec4({color}, 1.0);\n", body.text);
    assemble(&writer, DECLARE, "void main() {\n    vec2 position = at * size / min(size.x, size.y);\n", &main)
}

/// The small pictures: `probe` says which of the wanted nodes to show. Stops as soon as it is done,
/// so a node at the start of the graph costs less than one at the end.
pub fn probe(program: &Program, graph: &Graph, wanted: &[u32]) -> String {
    let writer = Writer::new(program, graph, false);
    let body = writer.body(|value, text| {
        let mut lines = String::new();
        for (id, result) in wanted.iter().zip(&program.results) {
            if *result == value {
                // Time only ever grows, so it is shown as a pulse.
                let clock = graph.get(*id).is_some_and(|node| node.kind == Kind::Time);
                let text = if clock { format!("fract({text})") } else { text.to_owned() };
                let _ = writeln!(lines, "    if (probe == {id}) {{ color = vec4(show({text}), 1.0); return; }}");
            }
        }
        lines
    });
    let show = "
// Numbers go from indigo to white, and below zero to red. Places show x as red and y as green.
vec3 show(float v) {
    vec3 tone = mix(vec3(0.07, 0.09, 0.24), vec3(0.98, 0.94, 0.85), clamp(v, 0.0, 1.0));
    return mix(tone, vec3(0.86, 0.28, 0.20), clamp(-v, 0.0, 1.0));
}
vec3 show(vec2 v) { return vec3(0.5 + 0.5 * v, 0.35); }
vec3 show(vec3 v) { return clamp(v, 0.0, 1.0); }
";
    let main = format!("{}    color = vec4(0.0);\n", body.text);
    let declare = format!("{DECLARE}{show}");
    assemble(&writer, &declare, "void main() {\n    vec2 position = at * size / min(size.x, size.y);\n", &main)
}

/// The program as something to paste into shadertoy.com.
pub fn shadertoy(program: &Program, graph: &Graph) -> String {
    let writer = Writer::new(program, graph, true);
    let body = writer.body(|_, _| String::new());
    let mut start = String::from("void mainImage(out vec4 fragColor, in vec2 fragCoord) {\n");
    let mut place = |name: &str, from: &str| {
        let _ =
            writeln!(start, "    vec2 {name} = (2.0 * {from} - iResolution.xy) / min(iResolution.x, iResolution.y);");
    };
    if program.code.iter().any(|instruction| instruction.op == Op::Position) {
        place("position", "fragCoord");
    }
    if program.code.iter().any(|instruction| instruction.op == Op::Pointer) {
        place("pointer", "iMouse.xy");
    }
    let color = &body.names[program.results[0].0 as usize].0;
    let main = format!("{}    fragColor = vec4({color}, 1.0);\n", body.text);
    assemble(&writer, "", &start, &main)
}

fn assemble(writer: &Writer<'_>, declare: &str, start: &str, main: &str) -> String {
    let mut text = String::from(declare);
    if writer.rows > 0 {
        let _ = writeln!(text, "uniform vec4 u[{}];", writer.rows);
    }
    for (needed, helper) in writer.helpers().into_iter().zip(HELPERS) {
        if needed {
            text.push_str(helper);
        }
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text + start + main + "}\n"
}

/// How tightly an expression holds together, to put as few brackets as possible.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Grip {
    Sum,
    Product,
    Tight,
}

struct Body {
    text: String,
    /// How to refer to each value.
    names: Vec<(String, Grip)>,
}

struct Writer<'p> {
    program: &'p Program,
    graph: &'p Graph,
    seats: Seats,
    rows: usize,
    shadertoy: bool,
}

/// Longer expressions get a line of their own.
const LONGEST: usize = 64;

impl<'p> Writer<'p> {
    fn new(program: &'p Program, graph: &'p Graph, shadertoy: bool) -> Self {
        let (seats, rows) = seats(program);
        Self { program, graph, seats, rows, shadertoy }
    }

    fn body(&self, after: impl Fn(Value, &str) -> String) -> Body {
        let uses = self.program.uses();
        let mut body = Body { text: String::new(), names: Vec::with_capacity(self.program.code.len()) };
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        for (n, instruction) in self.program.code.iter().enumerate() {
            let (mut text, mut grip) = self.expression(instruction, &body.names);
            let simple = matches!(
                instruction.op,
                Op::Constant(_) | Op::Param(_) | Op::Position | Op::Pointer | Op::Time | Op::Part(_)
            );
            let once = uses[n] < 2 && instruction.node.is_none() && text.len() <= LONGEST;
            if !simple && !once {
                let base = instruction.node.and_then(|id| self.graph.get(id)).map_or("value", |node| node.kind.name());
                let base: String = base.to_lowercase().split(' ').collect::<Vec<_>>().join("_");
                let count = counts.entry(base.clone()).or_default();
                *count += 1;
                let name = format!("{base}{count}");
                let _ = writeln!(body.text, "    {} {name} = {text};", instruction.ty.glsl());
                (text, grip) = (name, Grip::Tight);
            }
            body.text += &after(Value(n as u32), &text);
            body.names.push((text, grip));
        }
        body
    }

    fn expression(&self, instruction: &Instruction, names: &[(String, Grip)]) -> (String, Grip) {
        let args = &instruction.args;
        let name = |n: usize| names[args[n].0 as usize].0.as_str();
        // The argument, in brackets if it would fall apart next to something that holds this tight.
        let hold = |n: usize, grip: Grip| {
            let (text, own) = &names[args[n].0 as usize];
            if *own < grip { format!("({text})") } else { text.clone() }
        };
        let list = || (0..args.len()).map(name).collect::<Vec<_>>().join(", ");
        let call = |function: &str| (format!("{function}({})", list()), Grip::Tight);
        match instruction.op {
            Op::Constant(value) => (constant(value, instruction.ty), Grip::Tight),
            Op::Param(param) => {
                let (row, first) = self.seats[&param];
                let parts = &"xyzw"[first..first + instruction.ty.size()];
                (format!("u[{row}].{parts}"), Grip::Tight)
            }
            Op::Position => ("position".to_owned(), Grip::Tight),
            Op::Pointer => ("pointer".to_owned(), Grip::Tight),
            Op::Time => (if self.shadertoy { "iTime" } else { "time" }.to_owned(), Grip::Tight),
            Op::Convert => {
                let text = match (self.program.ty(args[0]), instruction.ty) {
                    (Type::Vec3, Type::Float) => format!("dot({}, vec3(0.299, 0.587, 0.114))", name(0)),
                    (Type::Vec2, Type::Float) => format!("{}.x", hold(0, Grip::Tight)),
                    (Type::Vec3, Type::Vec2) => format!("{}.xy", hold(0, Grip::Tight)),
                    (Type::Vec2, _) => format!("vec3({}, 0.0)", name(0)),
                    (_, ty) => format!("{}({})", ty.glsl(), name(0)),
                };
                (text, Grip::Tight)
            }
            Op::Part(n) => {
                (format!("{}.{}", hold(0, Grip::Tight), &"xyz"[usize::from(n)..=usize::from(n)]), Grip::Tight)
            }
            Op::Join => call(instruction.ty.glsl()),
            Op::Each(function) => {
                let infix = |sign: &str, left: Grip, right: Grip, own: Grip| {
                    let texts = self.plain_numbers(instruction, names, [hold(0, left), hold(1, right)]);
                    (format!("{} {sign} {}", texts[0], texts[1]), own)
                };
                match function {
                    Each::Add if self.is_negative(args[1]) => {
                        let (text, grip) = infix("-", Grip::Sum, Grip::Product, Grip::Sum);
                        (text.replacen("- -", "- ", 1), grip)
                    }
                    Each::Add => infix("+", Grip::Sum, Grip::Sum, Grip::Sum),
                    // Two of these in a row would be `--`, and that means something else. So it holds
                    // on as loosely as a sum and gets brackets.
                    Each::Subtract if self.is_zero(args[0]) => (format!("-{}", hold(1, Grip::Product)), Grip::Sum),
                    Each::Subtract => infix("-", Grip::Sum, Grip::Product, Grip::Sum),
                    Each::Multiply => infix("*", Grip::Product, Grip::Product, Grip::Product),
                    Each::Divide if self.is_safe_divisor(args[1]) => {
                        infix("/", Grip::Product, Grip::Tight, Grip::Product)
                    }
                    Each::Divide => call("divide"),
                    Each::Min => call("min"),
                    Each::Max => call("max"),
                    Each::Power => (format!("pow(max(abs({}), 1e-6), {})", name(0), name(1)), Grip::Tight),
                    Each::Mix => {
                        let amount = self.single(args[2], names).unwrap_or_else(|| name(2).to_owned());
                        (format!("mix({}, {}, {amount})", name(0), name(1)), Grip::Tight)
                    }
                    Each::Sine => call("sin"),
                    Each::Cosine => call("cos"),
                    Each::Fract => call("fract"),
                    Each::Floor => call("floor"),
                    Each::Absolute => call("abs"),
                    Each::Clamp01 => (format!("clamp({}, 0.0, 1.0)", name(0)), Grip::Tight),
                }
            }
            Op::Whole(function) => call(match function {
                Whole::Step => "softStep",
                Whole::Length => "length",
                Whole::Angle => "angle",
                Whole::Hash => "hash",
                Whole::Noise => "noise",
                Whole::Clouds => "clouds",
                Whole::Cells => return (format!("cells({}).x", name(0)), Grip::Tight),
                Whole::Walls => return (format!("cells({}).y", name(0)), Grip::Tight),
            }),
        }
    }

    fn is_safe_divisor(&self, value: Value) -> bool {
        let size = self.program.ty(value).size();
        matches!(self.program.get(value).op, Op::Constant(number) if number[..size].iter().all(|n| n.abs() >= 1e-4))
    }

    fn is_zero(&self, value: Value) -> bool {
        self.program.get(value).op == Op::Constant([0.0; 3])
    }

    /// Whether this is written as one number with a minus sign in front.
    fn is_negative(&self, value: Value) -> bool {
        let Op::Constant([x, y, z]) = self.program.get(value).op else { return false };
        x < 0.0 && (self.program.ty(value) == Type::Float || x == y && (self.program.ty(value) == Type::Vec2 || y == z))
    }

    /// The single number behind a vector whose components are all the same.
    fn single(&self, value: Value, names: &[(String, Grip)]) -> Option<String> {
        let instruction = self.program.get(value);
        match instruction.op {
            _ if instruction.ty == Type::Float => None,
            Op::Constant([x, y, z]) if x == y && (instruction.ty == Type::Vec2 || y == z) => Some(format!("{x:?}")),
            Op::Convert if self.program.ty(instruction.args[0]) == Type::Float => {
                let (text, grip) = &names[instruction.args[0].0 as usize];
                Some(if *grip < Grip::Tight { format!("({text})") } else { text.clone() })
            }
            _ => None,
        }
    }

    /// GLSL lets a vector and a number work together. `p * 2.0` reads better than `p * vec2(2.0)`.
    fn plain_numbers(&self, of: &Instruction, names: &[(String, Grip)], texts: [String; 2]) -> [String; 2] {
        let single = [0, 1].map(|n| self.single(of.args[n], names));
        match (single, texts) {
            ([Some(a), None], [_, b]) => [a, b],
            ([None, Some(b)], [a, _]) => [a, b],
            (_, texts) => texts,
        }
    }

    /// Which of the `HELPERS` the program calls, directly or through another one.
    fn helpers(&self) -> [bool; HELPERS.len()] {
        let has = |test: &dyn Fn(&Instruction) -> bool| self.program.code.iter().any(test);
        let whole = |function: Whole| has(&|instruction| instruction.op == Op::Whole(function));
        let clouds = whole(Whole::Clouds);
        let noise = clouds || whole(Whole::Noise);
        let cells = whole(Whole::Cells) || whole(Whole::Walls);
        let divide = |instruction: &Instruction| {
            instruction.op == Op::Each(Each::Divide) && !self.is_safe_divisor(instruction.args[1])
        };
        let hash = noise || cells || whole(Whole::Hash);
        [has(&divide), whole(Whole::Step), whole(Whole::Angle), hash, noise, clouds, cells]
    }
}

fn constant(value: [f32; 3], ty: Type) -> String {
    let [x, y, z] = value;
    match ty {
        Type::Float => format!("{x:?}"),
        Type::Vec2 if x == y => format!("vec2({x:?})"),
        Type::Vec2 => format!("vec2({x:?}, {y:?})"),
        Type::Vec3 if x == y && y == z => format!("vec3({x:?})"),
        Type::Vec3 => format!("vec3({x:?}, {y:?}, {z:?})"),
    }
}

/// Every one of these has a twin in `eval.rs`.
const HELPERS: [&str; 7] = [
    "
float divide(float a, float b) { return a / (abs(b) < 1e-4 ? 1e-4 : b); }
vec2 divide(vec2 a, vec2 b) { return vec2(divide(a.x, b.x), divide(a.y, b.y)); }
vec3 divide(vec3 a, vec3 b) { return vec3(divide(a.xy, b.xy), divide(a.z, b.z)); }
",
    "
float softStep(float value, float edge, float softness) {
    float half_width = max(abs(softness), 0.004) * 0.5;
    return smoothstep(edge - half_width, edge + half_width, value);
}
",
    "
float angle(vec2 p) { return atan(p.y, p.x) / 6.2831853 + 0.5; }
",
    "
float hash(vec2 p) {
    uvec2 q = uvec2(ivec2(floor(p)));
    uint h = (q.x * 0x9E3779B1u) ^ (q.y * 0x85EBCA77u);
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    return float((h ^ (h >> 15u)) >> 8u) / 16777216.0;
}
",
    "
float slope(vec2 cell, vec2 offset, vec2 part) {
    float turn = hash(cell + offset) * 6.2831853;
    return dot(vec2(cos(turn), sin(turn)), part - offset);
}

float noise(vec2 p) {
    vec2 cell = floor(p);
    vec2 part = p - cell;
    vec2 ease = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    float low = mix(slope(cell, vec2(0.0, 0.0), part), slope(cell, vec2(1.0, 0.0), part), ease.x);
    float high = mix(slope(cell, vec2(0.0, 1.0), part), slope(cell, vec2(1.0, 1.0), part), ease.x);
    return 0.5 + 0.7 * mix(low, high, ease.y);
}
",
    "
float clouds(vec2 p) {
    float sum = 0.0;
    float weight = 0.5;
    for (int i = 0; i < 5; i++) {
        sum += weight * noise(p);
        p = vec2(1.6 * p.x - 1.2 * p.y + 7.3, 1.2 * p.x + 1.6 * p.y + 3.1);
        weight *= 0.5;
    }
    return sum / 0.96875;
}
",
    "
// x: distance to the nearest point, y: distance to the nearest wall
vec2 cells(vec2 p) {
    vec2 cell = floor(p);
    vec2 part = p - cell;
    float first = 8.0;
    float second = 8.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 offset = vec2(float(x), float(y));
            vec2 point = offset + vec2(hash(cell + offset), hash(cell + offset + vec2(57.0, 113.0)));
            float d = distance(point, part);
            if (d < first) {
                second = first;
                first = d;
            } else {
                second = min(second, d);
            }
        }
    }
    return vec2(first, second - first);
}
",
];
