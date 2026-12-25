# Shader Loom

A visual shader editor. Tie nodes together with threads, and watch the picture change.

**[Try it in your browser](https://www.yudiya.my.id/demos/shader-loom)**

![Nodes on dark blue cloth, tied together with colored threads. The big picture at the end shows a batik pattern with four petals around every crossing](docs/screenshot.png)

- **51 nodes** that bend space, draw shapes, make textures, do math and mix colors. Every node shows its own result, live.
- **Drag a number** and the picture follows at once.
- **Pull a thread** out of any dot. Let go over the empty cloth, and you get a list of the nodes that fit.
- **Share it as a link.** The whole graph is in the address, so there is no account and no server.
- **See the code** that your graph turns into, and copy it to [Shadertoy](https://www.shadertoy.com).
- **Seven patterns** to start from: batik kawung, silk, rain, a paper star, a tunnel, a sunset and a blank cloth.

Keys: `A` add a node, `Delete` remove it, `Ctrl+Z` and `Ctrl+Y` undo and redo, `F` full picture, `Shift` while dragging a number for small steps.

## How it works

A graph cannot run on a graphics card, so there is a small compiler in between:

```
graph  →  program  →  shorter program  →  GLSL  →  graphics card
         lower.rs      optimize.rs       glsl.rs      gpu.rs
```

1. **Lowering** walks through the graph and writes one long list of simple instructions, such as "add these two" or "how far is this place from the middle". Every instruction has a type: a number, a place or a color.
2. **The optimizer** calculates what is already known, removes what changes nothing (`x + 0`), and does the same work only once, even if two nodes ask for it. The batik goes from 62 instructions to 48.
3. **The writer** turns the rest into GLSL that a person can read, with names like `petal1` instead of `t37`.

**Sliders cost nothing.** The numbers on the nodes are not part of the program. They are sent along with every frame, so a new program is only needed when a thread changes.

**One program for all the small pictures.** It can stop after any node, and a number tells it which one to show. So 20 nodes with 20 live pictures need two programs, not 21.

**A link comes from strangers.** The decoder checks every node, every number and every thread, refuses circles, and stops at a size limit. A test cuts a link off at every letter and replaces every single byte, and nothing crashes.

### How do I know that the compiler is right?

There is a second way to run a program: a small evaluator in plain Rust (`src/eval.rs`). It does the same as the graphics card, only slowly. The tests use it to compare:

- 6,000 random graphs give the same colors before and after the optimizer.
- Every node and 400 random graphs become GLSL that [naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga), an independent shader compiler, accepts.
- The UI tests use the app like a person does, on five screen sizes.

I also compared both on a real page. On every pattern, the picture from WebGL and the one from the evaluator are never more than 2 of 255 steps apart.

| File | What it does |
| ---- | ------------ |
| `src/graph.rs`, `src/kind.rs` | The nodes, their inputs and the threads |
| `src/ir.rs`, `src/lower.rs`, `src/optimize.rs`, `src/glsl.rs` | The compiler |
| `src/eval.rs` | The same programs on the processor |
| `src/gpu.rs` | The same programs on the graphics card |
| `src/share.rs` | A graph as a link, and back |
| `src/layout.rs` | "Tidy up": puts the nodes in columns |
| `src/app.rs`, `src/canvas.rs`, `src/theme.rs` | The window, the cloth and how it looks |

## Run it

You need [Rust](https://rustup.rs).

```sh
cargo run --release              # as a desktop app
cargo test                       # all tests
```

For the web version you also need [Trunk](https://trunkrs.dev):

```sh
rustup target add wasm32-unknown-unknown
trunk serve --release            # then open http://127.0.0.1:8080
```

## Built with

[egui](https://github.com/emilk/egui) for the interface, OpenGL and WebGL for the pictures, [miniz_oxide](https://github.com/Frommi/miniz_oxide) to compress the links. The typefaces are [Alegreya Sans](https://github.com/huertatipografica/Alegreya-Sans) by Huerta Tipográfica and [Fira Mono](https://github.com/mozilla/Fira) by Mozilla, both under the [Open Font License](assets/fonts/OFL.txt).
