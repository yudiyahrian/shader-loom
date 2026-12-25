//! Checks the compiler with thousands of random graphs.

use shader_loom::eval::{self, Pixel};
use shader_loom::glsl;
use shader_loom::graph::Graph;
use shader_loom::ir::{Program, Type};
use shader_loom::kind::{Kind, Slot};
use shader_loom::lower::{Numbers, lower};
use shader_loom::optimize::optimize;

/// A small generator, so that every run tests the same graphs.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) % sides as u64) as usize
    }

    fn between(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.roll(1000) as f32 / 999.0
    }
}

/// Up to `size` nodes, tied together at random. Many numbers are 0 or 1, because that is where the
/// optimizer has the most ideas.
fn random_graph(dice: &mut Dice, size: usize) -> Graph {
    let mut graph = Graph::new();
    let mut ids = Vec::new();
    for _ in 0..size {
        let kind = Kind::ALL[1 + dice.roll(Kind::ALL.len() - 1)];
        let id = graph.add(kind, 0.0, 0.0).unwrap();
        for (n, input) in kind.inputs().iter().enumerate() {
            if !ids.is_empty() && dice.roll(100) < 60 {
                graph.connect(ids[dice.roll(ids.len())], id, n).unwrap();
            }
            let value = match (input.slot, dice.roll(4)) {
                (_, 0) => [0.0; 3],
                (_, 1) => [1.0; 3],
                (Slot::Number(_, min, max) | Slot::Any(_, min, max), _) => [dice.between(min, max); 3],
                _ => [dice.between(0.0, 1.0), dice.between(0.0, 1.0), dice.between(0.0, 1.0)],
            };
            graph.set(id, n, value);
        }
        ids.push(id);
    }
    graph.connect(ids[ids.len() - 1], Graph::PICTURE, 0).unwrap();
    graph
}

fn pixel(dice: &mut Dice) -> Pixel {
    Pixel {
        position: [dice.between(-1.6, 1.6), dice.between(-1.0, 1.0)],
        pointer: [dice.between(-1.0, 1.0), dice.between(-1.0, 1.0)],
        time: dice.between(0.0, 20.0),
    }
}

/// Asks a second, independent GLSL compiler (naga) whether the program is valid.
fn validate(source: &str, rows: usize) -> Result<(), String> {
    // naga wants uniforms in a block, and there is no block in WebGL. Everything else stays.
    let lines = source.lines().filter(|line| !line.starts_with("uniform "));
    let body: String = lines.flat_map(|line| [line, "\n"]).collect();
    let text = format!(
        "#version 450\nlayout(location = 0) in vec2 at;\nlayout(location = 0) out vec4 color;\n\
         layout(set = 0, binding = 0) uniform Numbers {{ vec2 size; vec2 pointer; float time; int probe; vec4 u[{}]; }};\n{body}",
        rows.max(1)
    );
    let options = naga::front::glsl::Options::from(naga::ShaderStage::Fragment);
    let module = naga::front::glsl::Frontend::default()
        .parse(&options, &text)
        .map_err(|error| format!("{}\n{text}", error.emit_to_string(&text)))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .map(|_| ())
        .map_err(|error| format!("{}\n{text}", error.emit_to_string(&text)))
}

fn check_glsl(graph: &Graph) {
    let live = |wanted: &[u32]| optimize(&lower(graph, wanted, Numbers::Live).program).0;
    let program = live(&[Graph::PICTURE]);
    let rows = glsl::seats(&program).1;
    validate(&glsl::screen(&program, graph), rows).unwrap_or_else(|error| panic!("{error}"));

    let all: Vec<u32> = graph.nodes().map(|(id, _)| id).collect();
    let program = live(&all);
    let rows = glsl::seats(&program).1;
    validate(&glsl::probe(&program, graph, &all), rows).unwrap_or_else(|error| panic!("{error}"));

    let (program, _) = optimize(&lower(graph, &[Graph::PICTURE], Numbers::Baked).program);
    let toy = glsl::shadertoy(&program, graph)
        .replace("iResolution", "size")
        .replace("iMouse.xy", "pointer")
        .replace("iTime", "time");
    let toy = format!("{toy}void main() {{ mainImage(color, at); }}\n");
    validate(&toy, 0).unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn every_node_is_valid_glsl() {
    for kind in Kind::ALL.into_iter().skip(1) {
        let mut graph = Graph::new();
        let id = graph.add(kind, 0.0, 0.0).unwrap();
        graph.connect(id, Graph::PICTURE, 0).unwrap();
        check_glsl(&graph);
        // Once more, with a vector on every input that takes one.
        let (place, color) = (graph.add(Kind::Position, 0.0, 0.0).unwrap(), graph.add(Kind::Color, 0.0, 0.0).unwrap());
        for (n, _) in kind.inputs().iter().enumerate() {
            graph.connect(if n % 2 == 0 { place } else { color }, id, n).unwrap();
        }
        check_glsl(&graph);
    }
}

#[test]
fn random_graphs_are_valid_glsl() {
    let mut dice = Dice(1);
    for n in 0..400 {
        let graph = random_graph(&mut dice, 2 + n % 24);
        check_glsl(&graph);
    }
}

fn result(program: &Program, pixel: Pixel) -> [f32; 3] {
    eval::run(program, pixel, |_| unreachable!("all numbers are baked in"))[program.results[0].0 as usize]
}

#[test]
fn the_optimizer_does_not_change_the_picture() {
    let mut dice = Dice(2);
    let (mut before, mut after, mut far) = (0, 0, 0);
    let rounds = 6000;
    for n in 0..rounds {
        let graph = random_graph(&mut dice, 2 + n % 24);
        let long = lower(&graph, &[Graph::PICTURE], Numbers::Baked).program;
        let (short, report) = optimize(&long);
        assert!(report.after <= report.before);
        before += report.before;
        after += report.after;
        for _ in 0..4 {
            let pixel = pixel(&mut dice);
            let (a, b) = (result(&long, pixel), result(&short, pixel));
            // A tiny difference in rounding can jump over a hard edge, but that has to stay rare.
            if a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.01) {
                far += 1;
            }
        }
    }
    assert!(far * 200 < rounds * 4, "{far} of {} pixels differ", rounds * 4);
    assert!(after * 10 < before * 9, "{before} instructions became {after}");
}

#[test]
fn the_types_of_the_graph_and_the_program_agree() {
    let mut dice = Dice(3);
    for n in 0..500 {
        let graph = random_graph(&mut dice, 2 + n % 24);
        let all: Vec<u32> = graph.nodes().map(|(id, _)| id).collect();
        let lowered = lower(&graph, &all, Numbers::Live);
        for (id, ty) in graph.types() {
            assert_eq!(lowered.program.ty(lowered.values[&id]), ty, "{:?}", graph.get(id).unwrap().kind);
        }
        let (short, _) = optimize(&lowered.program);
        for (long, short_value) in lowered.program.results.iter().zip(&short.results) {
            assert_eq!(lowered.program.ty(*long), short.ty(*short_value));
        }
    }
}

#[test]
fn numbers_share_vectors_without_overlapping() {
    let mut dice = Dice(4);
    for n in 0..200 {
        let graph = random_graph(&mut dice, 2 + n % 40);
        let all: Vec<u32> = graph.nodes().map(|(id, _)| id).collect();
        let program = lower(&graph, &all, Numbers::Live).program;
        let (seats, rows) = glsl::seats(&program);
        let mut used = vec![[false; 4]; rows];
        for (param, (row, first)) in seats {
            let slot = graph.get(param.node).unwrap().kind.inputs()[usize::from(param.input)].slot;
            let size = slot.ty().unwrap_or(Type::Float).size();
            for taken in &mut used[row][first..first + size] {
                assert!(!std::mem::replace(taken, true), "two numbers in one place");
            }
        }
    }
}
