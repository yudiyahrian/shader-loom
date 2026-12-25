//! The catalogue of all nodes: what they are called, what goes in and what they do.

use crate::ir::Type;

/// The numbers are part of every shared link. Never change them, only add new ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Kind {
    Picture = 0,
    Position = 1,
    Time = 2,
    Pointer = 3,
    Number = 4,
    Color = 5,
    Tile = 10,
    Cell = 11,
    Rotate = 12,
    Move = 13,
    Zoom = 14,
    Mirror = 15,
    Kaleidoscope = 16,
    Twist = 17,
    Warp = 18,
    Polar = 19,
    Ripple = 20,
    Circle = 30,
    Box = 31,
    Ring = 32,
    Polygon = 33,
    Petal = 34,
    Stripes = 35,
    Checker = 36,
    Glow = 37,
    Noise = 40,
    Clouds = 41,
    Cells = 42,
    Walls = 43,
    Random = 44,
    Add = 50,
    Subtract = 51,
    Multiply = 52,
    Divide = 53,
    Smaller = 54,
    Larger = 55,
    Mix = 56,
    Threshold = 57,
    Wave = 58,
    Steps = 59,
    Fraction = 60,
    Absolute = 61,
    Power = 62,
    Invert = 63,
    X = 64,
    Y = 65,
    Length = 66,
    Pair = 67,
    Palette = 80,
    Blend = 81,
    Hue = 82,
    Light = 83,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Start,
    Space,
    Shapes,
    Textures,
    Math,
    Colors,
    /// Only the picture. There is always exactly one, so it is not on the shelf.
    End,
}

impl Group {
    pub const SHELF: [Self; 6] = [Self::Start, Self::Space, Self::Shapes, Self::Textures, Self::Math, Self::Colors];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Space => "Bend space",
            Self::Shapes => "Shapes",
            Self::Textures => "Textures",
            Self::Math => "Math",
            Self::Colors => "Colors",
            Self::End => "End",
        }
    }
}

/// What an input takes, and what it is while no thread goes in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    /// A place. Without a thread it is the place of the pixel itself.
    Place,
    /// A color that can be picked.
    Color([f32; 3]),
    /// A number with its start value, its smallest and its biggest value.
    Number(f32, f32, f32),
    /// Like a number, but a thread can bring any type.
    Any(f32, f32, f32),
}

impl Slot {
    /// The type that is needed, if it is always the same.
    pub const fn ty(self) -> Option<Type> {
        match self {
            Self::Place => Some(Type::Vec2),
            Self::Color(_) => Some(Type::Vec3),
            Self::Number(..) => Some(Type::Float),
            Self::Any(..) => None,
        }
    }

    pub const fn start(self) -> [f32; 3] {
        match self {
            Self::Place => [0.0; 3],
            Self::Color(color) => color,
            Self::Number(start, ..) | Self::Any(start, ..) => [start; 3],
        }
    }

    /// The nearest value that this slot allows.
    pub fn limit(self, value: [f32; 3]) -> [f32; 3] {
        let (min, max) = match self {
            Self::Place => return [0.0; 3],
            Self::Color(_) => (0.0, 1.0),
            Self::Number(_, min, max) | Self::Any(_, min, max) => (min, max),
        };
        let value = value.map(|v| if v.is_nan() { min } else { v.clamp(min, max) });
        if matches!(self, Self::Color(_)) { value } else { [value[0]; 3] }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub name: &'static str,
    pub slot: Slot,
}

const fn place() -> Input {
    Input { name: "place", slot: Slot::Place }
}

const fn number(name: &'static str, start: f32, min: f32, max: f32) -> Input {
    Input { name, slot: Slot::Number(start, min, max) }
}

const fn any(name: &'static str, start: f32) -> Input {
    Input { name, slot: Slot::Any(start, -4.0, 4.0) }
}

const fn color(name: &'static str, color: [f32; 3]) -> Input {
    Input { name, slot: Slot::Color(color) }
}

const SOFT: Input = number("soft", 0.02, 0.0, 1.0);
const DRIFT: Input = number("drift", 0.0, -10.0, 10.0);

impl Kind {
    /// In the order of the shelf.
    pub const ALL: [Self; 52] = [
        Self::Picture,
        Self::Position,
        Self::Time,
        Self::Pointer,
        Self::Number,
        Self::Color,
        Self::Tile,
        Self::Cell,
        Self::Rotate,
        Self::Move,
        Self::Zoom,
        Self::Mirror,
        Self::Kaleidoscope,
        Self::Twist,
        Self::Warp,
        Self::Polar,
        Self::Ripple,
        Self::Circle,
        Self::Box,
        Self::Ring,
        Self::Polygon,
        Self::Petal,
        Self::Stripes,
        Self::Checker,
        Self::Glow,
        Self::Noise,
        Self::Clouds,
        Self::Cells,
        Self::Walls,
        Self::Random,
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Divide,
        Self::Smaller,
        Self::Larger,
        Self::Mix,
        Self::Threshold,
        Self::Wave,
        Self::Steps,
        Self::Fraction,
        Self::Absolute,
        Self::Power,
        Self::Invert,
        Self::X,
        Self::Y,
        Self::Length,
        Self::Pair,
        Self::Palette,
        Self::Blend,
        Self::Hue,
        Self::Light,
    ];

    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|&kind| kind as u8 == number)
    }

    pub const fn group(self) -> Group {
        match self as u8 {
            0 => Group::End,
            1..10 => Group::Start,
            10..30 => Group::Space,
            30..40 => Group::Shapes,
            40..50 => Group::Textures,
            50..80 => Group::Math,
            _ => Group::Colors,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Picture => "Picture",
            Self::Position => "Position",
            Self::Time => "Time",
            Self::Pointer => "Pointer",
            Self::Number => "Number",
            Self::Color => "Color",
            Self::Tile => "Tile",
            Self::Cell => "Cell",
            Self::Rotate => "Rotate",
            Self::Move => "Move",
            Self::Zoom => "Zoom",
            Self::Mirror => "Mirror",
            Self::Kaleidoscope => "Kaleidoscope",
            Self::Twist => "Twist",
            Self::Warp => "Warp",
            Self::Polar => "Polar",
            Self::Ripple => "Ripple",
            Self::Circle => "Circle",
            Self::Box => "Box",
            Self::Ring => "Ring",
            Self::Polygon => "Polygon",
            Self::Petal => "Petal",
            Self::Stripes => "Stripes",
            Self::Checker => "Checker",
            Self::Glow => "Glow",
            Self::Noise => "Noise",
            Self::Clouds => "Clouds",
            Self::Cells => "Cells",
            Self::Walls => "Cell walls",
            Self::Random => "Random",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Multiply => "Multiply",
            Self::Divide => "Divide",
            Self::Smaller => "Smaller",
            Self::Larger => "Larger",
            Self::Mix => "Mix",
            Self::Threshold => "Threshold",
            Self::Wave => "Wave",
            Self::Steps => "Steps",
            Self::Fraction => "Fraction",
            Self::Absolute => "Absolute",
            Self::Power => "Power",
            Self::Invert => "Invert",
            Self::X => "Only x",
            Self::Y => "Only y",
            Self::Length => "Length",
            Self::Pair => "Pair",
            Self::Palette => "Palette",
            Self::Blend => "Blend",
            Self::Hue => "Hue",
            Self::Light => "Light",
        }
    }

    /// One sentence for the shelf.
    pub const fn about(self) -> &'static str {
        match self {
            Self::Picture => "What you see in the end.",
            Self::Position => "Where the pixel is. The middle is 0, 0.",
            Self::Time => "Seconds since the start. Makes things move.",
            Self::Pointer => "Where the mouse or the finger is.",
            Self::Number => "One number for several nodes.",
            Self::Color => "One color for several nodes.",
            Self::Tile => "Repeats everything after it, like tiles on a wall.",
            Self::Cell => "The number of the tile. Together with Random, every tile is different.",
            Self::Rotate => "Turns space around the middle. 1 is a whole turn.",
            Self::Move => "Moves everything after it.",
            Self::Zoom => "Makes everything after it bigger.",
            Self::Mirror => "Mirrors one corner to all four.",
            Self::Kaleidoscope => "Folds space like a paper star.",
            Self::Twist => "Turns more, the further out.",
            Self::Warp => "Pushes space around with noise.",
            Self::Polar => "Bends space into a ring: angle and distance.",
            Self::Ripple => "Waves around the middle.",
            Self::Circle => "1 inside, 0 outside.",
            Self::Box => "A rectangle.",
            Self::Ring => "A circle without its inside.",
            Self::Polygon => "Three sides, five, or more.",
            Self::Petal => "A pointed oval that starts in the middle. Fold space first, and it becomes a flower.",
            Self::Stripes => "Stripes from top to bottom.",
            Self::Checker => "A chessboard.",
            Self::Glow => "Bright in the middle, and fades.",
            Self::Noise => "Smooth random hills.",
            Self::Clouds => "Five layers of noise.",
            Self::Cells => "The distance to the nearest of many points.",
            Self::Walls => "Thin lines between the cells, like dry earth.",
            Self::Random => "A random number for every whole number.",
            Self::Add => "a + b",
            Self::Subtract => "a - b",
            Self::Multiply => "a times b. For shapes: where both are.",
            Self::Divide => "a divided by b",
            Self::Smaller => "The smaller one of two.",
            Self::Larger => "The larger one of two. For shapes: both of them.",
            Self::Mix => "From a to b.",
            Self::Threshold => "0 below the edge, 1 above it.",
            Self::Wave => "Swings between 0 and 1.",
            Self::Steps => "Stairs instead of a ramp.",
            Self::Fraction => "Only what comes after the point. Repeats 0 to 1.",
            Self::Absolute => "Without the minus sign.",
            Self::Power => "More contrast above 1, less below.",
            Self::Invert => "1 - value",
            Self::X => "The first number of a place.",
            Self::Y => "The second number of a place.",
            Self::Length => "How far a place is from the middle.",
            Self::Pair => "Two numbers become a place.",
            Self::Palette => "A number becomes a color of the rainbow.",
            Self::Blend => "From one color to another.",
            Self::Hue => "Turns the color wheel.",
            Self::Light => "Brighter, darker, more contrast.",
        }
    }

    pub const fn inputs(self) -> &'static [Input] {
        const NONE: &[Input] = &[];
        const PLACE: &[Input] = &[place()];
        const AB: &[Input] = &[any("a", 0.0), any("b", 0.0)];
        const VALUE: &[Input] = &[any("value", 0.5)];
        match self {
            Self::Picture => const { &[color("color", [0.09, 0.11, 0.27])] },
            Self::Position | Self::Pointer => NONE,
            Self::Time => const { &[number("speed", 1.0, -4.0, 4.0)] },
            Self::Number => const { &[number("value", 0.5, -10.0, 10.0)] },
            Self::Color => const { &[color("color", [0.82, 0.36, 0.22])] },
            Self::Tile | Self::Cell => const { &[place(), number("count", 2.0, 0.25, 20.0)] },
            Self::Rotate => const { &[place(), number("turns", 0.125, -2.0, 2.0)] },
            Self::Move => const { &[place(), number("x", 0.0, -2.0, 2.0), number("y", 0.0, -2.0, 2.0)] },
            Self::Zoom => const { &[place(), number("size", 2.0, 0.05, 10.0)] },
            Self::Mirror | Self::Polar => PLACE,
            Self::Kaleidoscope => const { &[place(), number("sides", 6.0, 1.0, 24.0)] },
            Self::Twist => const { &[place(), number("amount", 0.3, -3.0, 3.0)] },
            Self::Warp => const { &[place(), number("amount", 0.5, 0.0, 3.0), number("scale", 1.5, 0.1, 12.0), DRIFT] },
            Self::Ripple => {
                const { &[place(), number("count", 3.0, 0.0, 20.0), number("height", 0.1, 0.0, 1.0), DRIFT] }
            }
            Self::Circle => const { &[place(), number("radius", 0.5, 0.0, 2.0), SOFT] },
            Self::Box => const { &[place(), number("width", 0.5, 0.0, 2.0), number("height", 0.3, 0.0, 2.0), SOFT] },
            Self::Ring => const { &[place(), number("radius", 0.5, 0.0, 2.0), number("width", 0.1, 0.0, 1.0), SOFT] },
            Self::Polygon => {
                const { &[place(), number("sides", 5.0, 3.0, 12.0), number("radius", 0.5, 0.0, 2.0), SOFT] }
            }
            Self::Petal => const { &[place(), number("length", 0.7, 0.0, 2.0), number("width", 0.2, 0.0, 1.0), SOFT] },
            Self::Stripes => {
                const { &[place(), number("count", 3.0, 0.1, 40.0), number("width", 0.5, 0.0, 1.0), SOFT] }
            }
            Self::Checker => const { &[place(), number("count", 3.0, 0.1, 40.0)] },
            Self::Glow => const { &[place(), number("size", 0.15, 0.0, 1.0)] },
            Self::Noise | Self::Clouds | Self::Cells | Self::Walls => {
                const { &[place(), number("scale", 3.0, 0.1, 30.0), DRIFT] }
            }
            Self::Random => const { &[any("value", 0.0)] },
            Self::Add | Self::Subtract => AB,
            Self::Multiply | Self::Divide => const { &[any("a", 1.0), any("b", 1.0)] },
            Self::Smaller | Self::Larger => AB,
            Self::Mix => const { &[any("a", 0.0), any("b", 1.0), number("amount", 0.5, 0.0, 1.0)] },
            Self::Threshold => const { &[number("value", 0.5, -4.0, 4.0), number("edge", 0.5, -2.0, 2.0), SOFT] },
            Self::Wave => const { &[number("value", 0.0, -4.0, 4.0), number("count", 1.0, 0.0, 20.0)] },
            Self::Steps => const { &[any("value", 0.5), number("count", 4.0, 1.0, 32.0)] },
            Self::Fraction | Self::Absolute | Self::Invert | Self::X | Self::Y | Self::Length => VALUE,
            Self::Pair => const { &[number("x", 0.0, -4.0, 4.0), number("y", 0.0, -4.0, 4.0)] },
            Self::Power => const { &[any("value", 0.5), number("exponent", 2.0, 0.1, 8.0)] },
            Self::Palette => {
                const { &[number("value", 0.5, -4.0, 4.0), number("shift", 0.0, 0.0, 1.0), number("spread", 0.1, -0.5, 0.5)] }
            }
            Self::Blend => {
                const { &[color("a", [0.13, 0.16, 0.38]), color("b", [0.96, 0.89, 0.74]), number("amount", 0.5, 0.0, 1.0)] }
            }
            Self::Hue => const { &[color("color", [0.82, 0.36, 0.22]), number("turn", 0.0, -1.0, 1.0)] },
            Self::Light => {
                const {
                    &[
                        color("color", [0.5, 0.5, 0.5]),
                        number("bright", 0.0, -1.0, 1.0),
                        number("contrast", 1.0, 0.0, 4.0),
                    ]
                }
            }
        }
    }
}
