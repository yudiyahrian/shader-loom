//! Runs the generated programs on the graphics card.
//!
//! There are only two: one for the big picture, and one that can show the value of any node. The
//! numbers on the nodes are uniforms, so a slider costs nothing. New programs are only needed when
//! the threads change.

#![allow(unsafe_code)] // Every call to OpenGL is unsafe.

use crate::glsl::Seats;
use crate::graph::Graph;
use eframe::glow::{self, HasContext as _};
use egui::mutex::Mutex;
use egui::{PaintCallback, PaintCallbackInfo, Rect};
use std::sync::Arc;

const TRIANGLE: &str = "
out vec2 at;
void main() {
    at = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    gl_Position = vec4(at, 0.0, 1.0);
}
";

/// What to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Screen,
    Node(u32),
}

/// What a program needs to know in this frame.
#[derive(Clone, Debug)]
pub struct Numbers {
    pub time: f32,
    pub pointer: [f32; 2],
    /// Four numbers for every row.
    rows: Vec<f32>,
}

impl Numbers {
    pub fn new(graph: &Graph, seats: &Seats, count: usize, time: f32, pointer: [f32; 2]) -> Self {
        let mut rows = vec![0.0; count * 4];
        for (param, (row, first)) in seats {
            let Some(node) = graph.get(param.node) else { continue };
            let input = usize::from(param.input);
            let size = node.kind.inputs()[input].slot.ty().map_or(1, |ty| ty.size());
            let start = row * 4 + first;
            rows[start..start + size].copy_from_slice(&node.plugs[input].value[..size]);
        }
        Self { time, pointer, rows }
    }
}

struct Program {
    program: glow::Program,
    size: Option<glow::UniformLocation>,
    pointer: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    probe: Option<glow::UniformLocation>,
    rows: Option<glow::UniformLocation>,
}

#[derive(Default)]
struct Loaded {
    screen: Option<Program>,
    nodes: Option<Program>,
    vertices: Option<glow::VertexArray>,
}

#[derive(Clone)]
pub struct Gpu {
    gl: Arc<glow::Context>,
    loaded: Arc<Mutex<Loaded>>,
}

impl Gpu {
    pub fn new(gl: Arc<glow::Context>) -> Self {
        Self { gl, loaded: Arc::default() }
    }

    /// Compiles both programs. The old ones keep running if that fails.
    pub fn load(&self, screen: &str, nodes: &str) -> Result<(), String> {
        let gl = &*self.gl;
        let screen = compile(gl, screen)?;
        let nodes = compile(gl, nodes)?;
        let mut loaded = self.loaded.lock();
        let old = [loaded.screen.replace(screen), loaded.nodes.replace(nodes)];
        for old in old.into_iter().flatten() {
            // SAFETY: the program came from this context, and nobody has it any more.
            unsafe { gl.delete_program(old.program) };
        }
        if loaded.vertices.is_none() {
            // SAFETY: the context is current while the app is updated.
            loaded.vertices = Some(unsafe { gl.create_vertex_array() }?);
        }
        Ok(())
    }

    pub fn paint(&self, rect: Rect, view: View, numbers: &Arc<Numbers>) -> PaintCallback {
        let (loaded, numbers) = (Arc::clone(&self.loaded), Arc::clone(numbers));
        let draw = move |info: PaintCallbackInfo, painter: &egui_glow::Painter| {
            loaded.lock().draw(painter.gl(), &info, view, &numbers);
        };
        PaintCallback { rect, callback: Arc::new(egui_glow::CallbackFn::new(draw)) }
    }
}

impl Loaded {
    fn draw(&self, gl: &glow::Context, info: &PaintCallbackInfo, view: View, numbers: &Numbers) {
        let program = match view {
            View::Screen => &self.screen,
            View::Node(_) => &self.nodes,
        };
        let Some(program) = program else { return };
        let viewport = info.viewport_in_pixels();
        // SAFETY: egui calls this with its context current, and sets up its own state again after it.
        unsafe {
            gl.use_program(Some(program.program));
            gl.uniform_2_f32(program.size.as_ref(), viewport.width_px as f32, viewport.height_px as f32);
            gl.uniform_2_f32(program.pointer.as_ref(), numbers.pointer[0], numbers.pointer[1]);
            gl.uniform_1_f32(program.time.as_ref(), numbers.time);
            if let View::Node(id) = view {
                gl.uniform_1_i32(program.probe.as_ref(), id as i32);
            }
            if !numbers.rows.is_empty() {
                gl.uniform_4_f32_slice(program.rows.as_ref(), &numbers.rows);
            }
            gl.bind_vertex_array(self.vertices);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

fn compile(gl: &glow::Context, fragment: &str) -> Result<Program, String> {
    let (version, head) = if gl.version().is_embedded {
        ("#version 300 es", "precision highp float;\nprecision highp int;\n")
    } else {
        ("#version 330", "")
    };
    let sources = [
        (glow::VERTEX_SHADER, format!("{version}\n{head}{TRIANGLE}")),
        (glow::FRAGMENT_SHADER, format!("{version}\n{head}in vec2 at;\nout vec4 color;\n{fragment}")),
    ];
    // SAFETY: the context is current while the app is updated, and nothing is used after deletion.
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, source) in &sources {
            let shader = gl.create_shader(*kind)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        let linked = gl.get_program_link_status(program);
        let mut log = if linked { String::new() } else { gl.get_program_info_log(program) };
        for shader in shaders {
            if !linked {
                log.push_str(&gl.get_shader_info_log(shader));
            }
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !linked {
            gl.delete_program(program);
            return Err(log);
        }
        let find = |name| gl.get_uniform_location(program, name);
        Ok(Program {
            program,
            size: find("size"),
            pointer: find("pointer"),
            time: find("time"),
            probe: find("probe"),
            rows: find("u"),
        })
    }
}
