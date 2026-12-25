//! Graphs to start from.

use crate::graph::Graph;
use crate::kind::Kind;
use crate::layout::Measure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Batik,
    Silk,
    Rain,
    Kaleidoscope,
    Tunnel,
    Sunset,
    Blank,
}

/// What goes into an input.
#[derive(Clone, Copy)]
enum In {
    /// What the node starts with.
    Keep,
    Is(f32),
    Rgb(f32, f32, f32),
    From(u32),
}

use In::{From, Is, Keep, Rgb};

struct Loom(Graph);

impl Loom {
    fn node(&mut self, kind: Kind, inputs: &[In]) -> u32 {
        let id = self.0.add(kind, 0.0, 0.0).unwrap_or(Graph::PICTURE);
        self.fill(id, inputs);
        id
    }

    fn fill(&mut self, id: u32, inputs: &[In]) {
        for (n, input) in inputs.iter().enumerate() {
            match *input {
                Keep => {}
                Is(number) => self.0.set(id, n, [number; 3]),
                Rgb(r, g, b) => self.0.set(id, n, [r, g, b]),
                From(from) => {
                    let tied = self.0.connect(from, id, n);
                    debug_assert!(tied.is_ok());
                }
            }
        }
    }

    fn picture(mut self, color: u32) -> Graph {
        self.fill(Graph::PICTURE, &[From(color)]);
        Measure::WIDE.tidy(&mut self.0);
        self.0
    }
}

impl Preset {
    pub const ALL: [Self; 7] =
        [Self::Batik, Self::Silk, Self::Rain, Self::Kaleidoscope, Self::Tunnel, Self::Sunset, Self::Blank];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Batik => "Batik kawung",
            Self::Silk => "Silk",
            Self::Rain => "Rain",
            Self::Kaleidoscope => "Paper star",
            Self::Tunnel => "Tunnel",
            Self::Sunset => "Sunset",
            Self::Blank => "Blank",
        }
    }

    pub fn graph(self) -> Graph {
        let mut loom = Loom(Graph::new());
        let l = &mut loom;
        let last = match self {
            Self::Batik => {
                // Every tile holds a flower with four petals. They reach the corners, where they meet
                // the petals of the neighbors and make another flower.
                let tile = l.node(Kind::Tile, &[Keep, Is(1.6)]);
                let fold = l.node(Kind::Kaleidoscope, &[From(tile), Is(4.0)]);
                let time = l.node(Kind::Time, &[Is(0.25)]);
                let wind = l.node(Kind::Noise, &[Keep, Is(0.8), From(time)]);
                let width = l.node(Kind::Mix, &[Is(0.02), Is(0.3), From(wind)]);
                let petal = l.node(Kind::Petal, &[From(fold), Is(0.69), From(width), Is(0.014)]);
                let inner = l.node(Kind::Move, &[From(fold), Is(0.2)]);
                let inner = l.node(Kind::Petal, &[From(inner), Is(0.3), Is(0.025), Is(0.012)]);
                let cloth = l.node(Kind::Blend, &[Rgb(0.13, 0.09, 0.08), Rgb(0.94, 0.85, 0.68), From(petal)]);
                l.node(Kind::Blend, &[From(cloth), Rgb(0.60, 0.32, 0.13), From(inner)])
            }
            Self::Silk => {
                let time = l.node(Kind::Time, &[Is(0.08)]);
                let fold = l.node(Kind::Warp, &[Keep, Is(1.4), Is(0.9), From(time)]);
                let fold = l.node(Kind::Warp, &[From(fold), Is(1.0), Is(1.4), From(time)]);
                let height = l.node(Kind::Clouds, &[From(fold), Is(1.1)]);
                let color = l.node(Kind::Palette, &[From(height), Is(0.62), Is(0.09)]);
                l.node(Kind::Light, &[From(color), Is(-0.06), Is(1.15)])
            }
            Self::Rain => {
                // Every tile gets its own drop, at its own time and not quite in the middle.
                let tile = l.node(Kind::Tile, &[Keep, Is(2.3)]);
                let cell = l.node(Kind::Cell, &[Keep, Is(2.3)]);
                let chance = l.node(Kind::Random, &[From(cell)]);
                let aside = l.node(Kind::Mix, &[Is(-0.17), Is(0.17), From(chance)]);
                let place = l.node(Kind::Move, &[From(tile), From(aside), From(aside)]);
                let time = l.node(Kind::Time, &[Is(0.35)]);
                let clock = l.node(Kind::Add, &[From(chance), From(time)]);
                let age = l.node(Kind::Fraction, &[From(clock)]);
                let radius = l.node(Kind::Multiply, &[From(age), Is(0.31)]);
                let ring = l.node(Kind::Ring, &[From(place), From(radius), Is(0.035), Is(0.05)]);
                let left = l.node(Kind::Invert, &[From(age)]);
                let ring = l.node(Kind::Multiply, &[From(ring), From(left)]);
                l.node(Kind::Blend, &[Rgb(0.04, 0.22, 0.33), Rgb(0.90, 1.0, 0.95), From(ring)])
            }
            Self::Kaleidoscope => {
                let time = l.node(Kind::Time, &[Is(0.03)]);
                let turned = l.node(Kind::Rotate, &[Keep, From(time)]);
                let folded = l.node(Kind::Kaleidoscope, &[From(turned), Is(8.0)]);
                let slow = l.node(Kind::Time, &[Is(0.06)]);
                let away = l.node(Kind::Wave, &[From(slow), Is(1.0)]);
                let moved = l.node(Kind::Move, &[From(folded), From(away), Is(0.0)]);
                let cells = l.node(Kind::Cells, &[From(moved), Is(3.2)]);
                l.node(Kind::Palette, &[From(cells), Is(0.45), Is(0.12)])
            }
            Self::Tunnel => {
                // Far away is where the distance to the middle is small.
                let polar = l.node(Kind::Polar, &[Keep]);
                let radius = l.node(Kind::Y, &[From(polar)]);
                let depth = l.node(Kind::Divide, &[Is(0.12), From(radius)]);
                let time = l.node(Kind::Time, &[Is(0.12)]);
                let depth = l.node(Kind::Add, &[From(depth), From(time)]);
                let turn = l.node(Kind::X, &[From(polar)]);
                let wall = l.node(Kind::Pair, &[From(turn), From(depth)]);
                let tiles = l.node(Kind::Checker, &[From(wall), Is(10.0)]);
                let paint = l.node(Kind::Blend, &[Rgb(0.76, 0.20, 0.27), Rgb(0.99, 0.82, 0.45), From(tiles)]);
                l.node(Kind::Multiply, &[From(paint), From(radius)])
            }
            Self::Sunset => {
                let here = l.node(Kind::Position, &[]);
                let height = l.node(Kind::Y, &[From(here)]);
                let sky = l.node(Kind::Blend, &[Rgb(0.36, 0.13, 0.36), Rgb(0.08, 0.07, 0.22), From(height)]);
                let shine = l.node(Kind::Blend, &[Rgb(0.93, 0.22, 0.42), Rgb(1.0, 0.80, 0.34), From(height)]);
                let time = l.node(Kind::Time, &[Is(-0.05)]);
                let moved = l.node(Kind::Move, &[Keep, Is(0.0), From(time)]);
                let lying = l.node(Kind::Rotate, &[From(moved), Is(0.25)]);
                let stripes = l.node(Kind::Stripes, &[From(lying), Is(4.0), Is(0.72), Is(0.03)]);
                let sun = l.node(Kind::Circle, &[Keep, Is(0.62), Is(0.01)]);
                let sun = l.node(Kind::Multiply, &[From(sun), From(stripes)]);
                l.node(Kind::Blend, &[From(sky), From(shine), From(sun)])
            }
            Self::Blank => l.node(Kind::Position, &[]),
        };
        loom.picture(last)
    }
}
