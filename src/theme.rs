//! The look: cotton labels on indigo cloth, tied together with colored threads.

use crate::ir::Type;
use crate::kind::Group;
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, FontTweak,
    Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Visuals, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

pub const CLOTH: Color32 = Color32::from_rgb(0x1C, 0x23, 0x50);
pub const WEAVE: Color32 = Color32::from_rgb(0x25, 0x2D, 0x62);
pub const DEEP: Color32 = Color32::from_rgb(0x12, 0x17, 0x38);
pub const PATCH: Color32 = Color32::from_rgb(0x2B, 0x34, 0x70);
pub const COTTON: Color32 = Color32::from_rgb(0xF6, 0xED, 0xDB);
pub const COTTON_DARK: Color32 = Color32::from_rgb(0xE4, 0xD5, 0xB7);
pub const COTTON_DEEP: Color32 = Color32::from_rgb(0xD0, 0xB9, 0x8C);
pub const INK: Color32 = Color32::from_rgb(0x2B, 0x1B, 0x12);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x74, 0x5C, 0x46);
pub const TURMERIC: Color32 = Color32::from_rgb(0xEE, 0xB1, 0x36);
pub const MADDER: Color32 = Color32::from_rgb(0xE2, 0x5A, 0x48);

pub const fn group_color(group: Group) -> Color32 {
    match group {
        Group::Start => Color32::from_rgb(0xE6, 0xA7, 0x2C),
        Group::Space => Color32::from_rgb(0x35, 0xA3, 0x9A),
        Group::Shapes => Color32::from_rgb(0xD3, 0x55, 0x43),
        Group::Textures => Color32::from_rgb(0x78, 0xA0, 0x4A),
        Group::Math => Color32::from_rgb(0x7D, 0x8F, 0xCB),
        Group::Colors => Color32::from_rgb(0xBD, 0x5C, 0x98),
        Group::End => Color32::from_rgb(0x6B, 0x42, 0x26),
    }
}

/// A thread shows what runs through it: numbers, places or colors.
pub const fn thread_color(ty: Type) -> Color32 {
    match ty {
        Type::Float => Color32::from_rgb(0xF3, 0xE6, 0xC8),
        Type::Vec2 => Color32::from_rgb(0x55, 0xC4, 0xB8),
        Type::Vec3 => Color32::from_rgb(0xF2, 0x8A, 0x5B),
    }
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn code(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    let mut add = |name: &str, family: FontFamily, bytes: &'static [u8]| {
        // Alegreya sits a little too high in its line.
        let tweak = FontTweak {
            y_offset_factor: if family == FontFamily::Monospace { 0.0 } else { 0.06 },
            ..Default::default()
        };
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes).tweak(tweak)));
        fonts.families.entry(family).or_default().push(name.to_owned());
    };
    let bold = include_bytes!("../assets/fonts/AlegreyaSans-ExtraBold.ttf");
    add("Alegreya Sans", FontFamily::Proportional, include_bytes!("../assets/fonts/AlegreyaSans-Medium.ttf"));
    add("Alegreya Sans Bold", FontFamily::Name("bold".into()), bold);
    add("Fira Mono", FontFamily::Monospace, include_bytes!("../assets/fonts/FiraMono-Regular.ttf"));
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.window_fill = DEEP;
    visuals.window_stroke = Stroke::new(1.0, PATCH);
    visuals.panel_fill = DEEP;
    visuals.extreme_bg_color = CLOTH;
    visuals.override_text_color = Some(COTTON);
    visuals.selection.bg_fill = Color32::from_rgb(0x4A, 0x57, 0xA8);
    ctx.set_visuals(visuals);
}

/// Takes pieces off a rectangle.
pub trait Cut {
    fn cut_top(&mut self, height: f32) -> Rect;
    fn cut_bottom(&mut self, height: f32) -> Rect;
    fn cut_left(&mut self, width: f32) -> Rect;
    fn cut_right(&mut self, width: f32) -> Rect;
}

impl Cut for Rect {
    fn cut_top(&mut self, height: f32) -> Rect {
        let (piece, rest) = self.split_top_bottom_at_y(self.top() + height);
        *self = rest;
        piece
    }

    fn cut_bottom(&mut self, height: f32) -> Rect {
        let (rest, piece) = self.split_top_bottom_at_y(self.bottom() - height);
        *self = rest;
        piece
    }

    fn cut_left(&mut self, width: f32) -> Rect {
        let (piece, rest) = self.split_left_right_at_x(self.left() + width);
        *self = rest;
        piece
    }

    fn cut_right(&mut self, width: f32) -> Rect {
        let (rest, piece) = self.split_left_right_at_x(self.right() - width);
        *self = rest;
        piece
    }
}

pub fn text_width(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter.layout_no_wrap(text.to_owned(), font, COTTON).size().x
}

/// How a button should look.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    Chosen,
    /// Cannot be used right now.
    Off,
}

pub fn button(ui: &Ui, rect: Rect, text: &str, look: Look) -> Response {
    let sense = if look == Look::Off { Sense::hover() } else { Sense::click() };
    let response = ui.interact(rect, ui.scope_id().with(("button", text)), sense);
    response.widget_info(|| WidgetInfo::selected(Role::Button, look != Look::Off, look == Look::Chosen, text));
    let (fill, ink) = match look {
        Look::Chosen => (TURMERIC, INK),
        Look::Plain if response.hovered() => (Color32::from_rgb(0x3B, 0x46, 0x8E), COTTON),
        Look::Plain => (PATCH, COTTON),
        Look::Off => (Color32::from_rgb(0x1B, 0x21, 0x4A), Color32::from_rgb(0x72, 0x78, 0xA6)),
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 5.0, Stroke::new(2.0, COTTON), StrokeKind::Outside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, body(16.0), ink);
    if look == Look::Off { response } else { response.on_hover_cursor(CursorIcon::PointingHand) }
}

/// The name of a node on the shelf, with a strip in the color of its group.
pub fn chip(ui: &Ui, rect: Rect, text: &str, group: Group) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("chip", text)), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let fill = if response.hovered() || response.has_focus() { Color32::WHITE } else { COTTON };
    ui.painter().rect_filled(rect, 3.0, fill);
    let strip = rect.with_max_x(rect.left() + 4.0);
    ui.painter().rect_filled(strip, CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }, group_color(group));
    let at = pos2(rect.left() + 9.0, rect.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, text, body(14.5), INK);
    response.on_hover_cursor(CursorIcon::Grab)
}

/// The cloth everything lies on.
pub fn cloth(painter: &Painter, rect: Rect, origin: Pos2, zoom: f32) {
    painter.rect_filled(rect, 0.0, CLOTH);
    let step = 22.0 * zoom;
    let stroke = Stroke::new(1.0, WEAVE);
    let mut x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
    while x < rect.right() {
        painter.vline(x, rect.y_range(), stroke);
        x += step;
    }
    let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
    while y < rect.bottom() {
        painter.hline(rect.x_range(), y, stroke);
        y += step;
    }
}

/// A twisted thread from one point to another.
pub fn thread(painter: &Painter, from: Pos2, to: Pos2, color: Color32, zoom: f32) {
    let pull = ((to.x - from.x).abs() * 0.5).max(30.0 * zoom).min(160.0 * zoom);
    let (a, b) = (from + vec2(pull, 0.0), to - vec2(pull, 0.0));
    let points: Vec<Pos2> = (0..=28)
        .map(|n| {
            let t = n as f32 / 28.0;
            let s = 1.0 - t;
            let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
            let mut point = vec2(0.0, 0.0);
            for (weight, corner) in weights.into_iter().zip([from, a, b, to]) {
                point += corner.to_vec2() * weight;
            }
            point.to_pos2()
        })
        .collect();
    painter.add(Shape::line(points.clone(), Stroke::new(6.0 * zoom, DEEP)));
    painter.add(Shape::line(points.clone(), Stroke::new(3.6 * zoom, color)));
    let twist = color.lerp_to_gamma(DEEP, 0.32);
    painter.extend(Shape::dashed_line(&points, Stroke::new(3.6 * zoom, twist), 2.2 * zoom, 5.0 * zoom));
}

/// A short message that goes away on its own.
pub fn note(painter: &Painter, center: Pos2, width: f32, text: &str, opacity: f32) {
    let galley = painter.layout(text.to_owned(), body(17.0), INK, width - 40.0);
    let rect = Rect::from_center_size(center, galley.size() + vec2(28.0, 16.0));
    painter.rect_filled(rect, 4.0, TURMERIC.gamma_multiply(opacity));
    painter.galley_with_override_text_color(rect.min + vec2(14.0, 8.0), galley, INK.gamma_multiply(opacity));
}
