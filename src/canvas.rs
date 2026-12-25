//! The cloth with the nodes: moving, tying, zooming.

use crate::app::{Change, Menu, ShaderLoom};
use crate::gpu::{Numbers, View};
use crate::graph::{Graph, Refusal};
use crate::ir::Type;
use crate::kind::{Kind, Slot};
use crate::layout::{HEAD, ROW};
use crate::theme;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Which part of the endless cloth is on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// What is in the middle.
    pub center: Vec2,
    pub zoom: f32,
}

impl Camera {
    const ZOOM: std::ops::RangeInclusive<f32> = 0.35..=2.0;

    pub fn to_screen(self, area: Rect, at: Vec2) -> Pos2 {
        area.center() + (at - self.center) * self.zoom
    }

    pub fn to_cloth(self, area: Rect, at: Pos2) -> Vec2 {
        (at - area.center()) / self.zoom + self.center
    }

    /// Zooms while the point under the pointer stays where it is.
    fn zoom_at(&mut self, area: Rect, pointer: Pos2, factor: f32) {
        let before = self.to_cloth(area, pointer);
        self.zoom = (self.zoom * factor).clamp(*Self::ZOOM.start(), *Self::ZOOM.end());
        self.center += before - self.to_cloth(area, pointer);
    }

    /// Shows everything, but never bigger than it is. Where that would be too small to read, it
    /// shows the right end, because that is where the picture is made. Its middle is at `middle`.
    pub fn fit(area: Rect, [left, top, right, bottom]: [f32; 4], least: f32, middle: f32) -> Self {
        let size = vec2(right - left, bottom - top) + Vec2::splat(44.0);
        let zoom = (area.width() / size.x).min(area.height() / size.y).clamp(least, 1.0);
        let width = (area.width() / zoom).min(size.x);
        let all = size.y * zoom <= area.height() + 1.0;
        Self { center: vec2(right + 22.0 - width / 2.0, if all { (top + bottom) / 2.0 } else { middle }), zoom }
    }
}

/// A thread that is not tied at both ends yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loose {
    /// Comes out of a node and looks for an input.
    From(u32),
    /// Belongs into an input and looks for a node.
    To(u32, usize),
}

/// One dot on a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dot {
    Out(u32),
    In(u32, usize),
}

impl ShaderLoom {
    fn node_rect(&self, area: Rect, id: u32) -> Rect {
        let Some(node) = self.graph.get(id) else { return Rect::NOTHING };
        let size: Vec2 = self.measure.size(node.kind).into();
        Rect::from_min_size(self.camera.to_screen(area, vec2(node.x, node.y)), size * self.camera.zoom)
    }

    fn dot_position(&self, area: Rect, dot: Dot) -> Pos2 {
        let (id, input) = match dot {
            Dot::Out(id) => (id, None),
            Dot::In(id, input) => (id, Some(input)),
        };
        let Some(node) = self.graph.get(id) else { return Pos2::ZERO };
        let rect = self.node_rect(area, id);
        match input {
            None => pos2(rect.right(), rect.top() + self.measure.output_height(node.kind) * self.camera.zoom),
            Some(n) => pos2(rect.left(), rect.top() + self.measure.input_height(node.kind, n) * self.camera.zoom),
        }
    }

    /// The best dot for a loose thread near the pointer. Anywhere on a node is good enough.
    fn target(&self, area: Rect, loose: Loose, pointer: Pos2) -> Option<Dot> {
        let mut best: Option<(f32, Dot)> = None;
        for (id, node) in self.graph.nodes() {
            let near = self.node_rect(area, id).expand(20.0).contains(pointer);
            if !near {
                continue;
            }
            let dots: Vec<Dot> = match loose {
                Loose::From(_) => (0..node.plugs.len()).map(|n| Dot::In(id, n)).collect(),
                Loose::To(..) if id != Graph::PICTURE => vec![Dot::Out(id)],
                Loose::To(..) => Vec::new(),
            };
            for dot in dots {
                let distance = self.dot_position(area, dot).distance(pointer);
                if best.is_none_or(|(least, _)| distance < least) {
                    best = Some((distance, dot));
                }
            }
        }
        best.map(|(_, dot)| dot)
    }

    fn ends(loose: Loose, dot: Dot) -> Option<(u32, u32, usize)> {
        match (loose, dot) {
            (Loose::From(from), Dot::In(to, input)) | (Loose::To(to, input), Dot::Out(from)) => Some((from, to, input)),
            _ => None,
        }
    }

    pub fn tie(&mut self, ui: &Ui, from: u32, to: u32, input: usize) {
        match self.graph.check(from, to, input) {
            Ok(()) => self.change(Change::Once, |graph| {
                let _ = graph.connect(from, to, input);
            }),
            Err(Refusal::Circle) => self.say(ui.ctx(), "That would be a circle. A node cannot be made of itself."),
            Err(Refusal::Nowhere) => {}
        }
    }

    pub fn cloth(&mut self, ui: &mut Ui, area: Rect, numbers: Option<&Arc<Numbers>>) {
        let ui = &mut ui.new_child(UiBuilder::new().id_salt("cloth").max_rect(area));
        ui.set_clip_rect(area);
        let ground = ui.interact(area, ui.scope_id().with("ground"), Sense::click_and_drag());
        self.look_around(ui, area, &ground);
        theme::cloth(ui.painter(), area, self.camera.to_screen(area, Vec2::ZERO), self.camera.zoom);

        let types = self.graph.types();
        self.threads(ui, area, &types);

        // The chosen node lies on top.
        let mut ids: Vec<u32> = self.graph.nodes().map(|(id, _)| id).collect();
        ids.sort_by_key(|&id| (Some(id) == self.chosen, id != Graph::PICTURE, id));
        for id in ids {
            if self.node_rect(area, id).expand(12.0).intersects(area) {
                self.node(ui, area, id, &types, numbers);
            }
        }
        self.loose_thread(ui, area, &ground);

        if ground.clicked() {
            self.chosen = None;
            self.menu = None;
        }
        if ground.double_clicked()
            && let Some(pointer) = ground.interact_pointer_pos()
        {
            self.menu = Some(Menu::new(self.camera.to_cloth(area, pointer), pointer, None));
        }
    }

    fn look_around(&mut self, ui: &Ui, area: Rect, ground: &Response) {
        if ground.dragged() && ui.input(|input| input.multi_touch().is_none()) {
            self.camera.center -= ground.drag_delta() / self.camera.zoom;
            ui.set_cursor_icon(CursorIcon::Grabbing);
        }
        let Some(pointer) = ui.input(|input| input.pointer.hover_pos()).filter(|pointer| area.contains(*pointer))
        else {
            return;
        };
        if self.menu.is_some() {
            return;
        }
        let (scroll, pinch, touch) =
            ui.input(|input| (input.smooth_scroll_delta(), input.zoom_delta(), input.multi_touch()));
        if let Some(touch) = touch {
            self.camera.center -= touch.translation_delta / self.camera.zoom;
        }
        if pinch != 1.0 {
            self.camera.zoom_at(area, pointer, pinch);
        } else if scroll.y != 0.0 {
            self.camera.zoom_at(area, pointer, (scroll.y / 320.0).exp());
        }
        if scroll.x != 0.0 {
            self.camera.center.x -= scroll.x / self.camera.zoom;
        }
    }

    fn threads(&self, ui: &Ui, area: Rect, types: &BTreeMap<u32, Type>) {
        for (id, node) in self.graph.nodes() {
            for (n, plug) in node.plugs.iter().enumerate() {
                if let Some(from) = plug.from {
                    let (a, b) = (self.dot_position(area, Dot::Out(from)), self.dot_position(area, Dot::In(id, n)));
                    theme::thread(ui.painter(), a, b, theme::thread_color(types[&from]), self.camera.zoom);
                }
            }
        }
    }

    fn node(&mut self, ui: &mut Ui, area: Rect, id: u32, types: &BTreeMap<u32, Type>, numbers: Option<&Arc<Numbers>>) {
        let Some(node) = self.graph.get(id).cloned() else { return };
        let (rect, zoom, chosen) = (self.node_rect(area, id), self.camera.zoom, self.chosen == Some(id));
        let response = ui.interact(rect, ui.scope_id().with(("node", id)), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, node.kind.name()));
        if response.clicked() || response.drag_started() {
            self.chosen = Some(id);
            self.menu = None;
        }
        if response.dragged() && ui.input(|input| input.multi_touch().is_none()) {
            let at = vec2(node.x, node.y) + response.drag_delta() / zoom;
            self.change(Change::Move(id), |graph| graph.place(id, at.x, at.y));
        }
        if id == Graph::PICTURE && response.double_clicked() {
            self.full = true;
        }

        let painter = ui.painter().clone();
        let font = |size: f32| FontId::new((size * zoom * 2.0).round() / 2.0, theme::body(1.0).family);
        let radius = CornerRadius::same((5.0 * zoom) as u8);
        painter.rect_filled(rect.translate(vec2(0.0, 4.0 * zoom)), radius, Color32::from_black_alpha(70));
        painter.rect_filled(rect, radius, theme::COTTON);
        let head = rect.with_max_y(rect.top() + HEAD * zoom);
        let band = rect.with_max_y(rect.top() + 5.0 * zoom);
        let color = theme::group_color(node.kind.group());
        painter.rect_filled(band, CornerRadius { nw: radius.nw, ne: radius.ne, sw: 0, se: 0 }, color);
        let name = FontId::new((14.5 * zoom * 2.0).round() / 2.0, theme::bold(1.0).family);
        let at = pos2(head.left() + 8.0 * zoom, head.center().y + 2.5 * zoom);
        painter.text(at, Align2::LEFT_CENTER, node.kind.name(), name, theme::INK);

        let (width, height) = self.measure.picture(node.kind);
        let picture = Rect::from_min_size(head.left_bottom(), vec2(width, height) * zoom);
        painter.rect_filled(picture, 0.0, theme::DEEP);
        if let (Some(gpu), Some(numbers)) = (&self.gpu, numbers) {
            // The big picture has its own program, so it does not calculate nodes that it does not need.
            let big = id == Graph::PICTURE && self.measure.is_wide();
            let numbers = if big { &self.screen_numbers } else { numbers };
            painter.add(gpu.paint(picture, if big { View::Screen } else { View::Node(id) }, numbers));
        }

        for n in 0..node.plugs.len() {
            let middle = rect.top() + self.measure.input_height(node.kind, n) * zoom;
            let row = Rect::from_x_y_ranges(rect.x_range(), middle - ROW * zoom / 2.0..=middle + ROW * zoom / 2.0);
            self.row(ui, row, id, n, &font);
        }

        if chosen {
            painter.rect_stroke(rect, radius, Stroke::new(2.5, theme::TURMERIC), StrokeKind::Outside);
            if id != Graph::PICTURE {
                self.remove_button(ui, rect, id);
            }
        } else if response.has_focus() {
            painter.rect_stroke(rect, radius, Stroke::new(2.0, theme::COTTON), StrokeKind::Outside);
        }

        for n in 0..node.plugs.len() {
            self.input_dot(ui, area, id, n, types);
        }
        if id != Graph::PICTURE {
            self.output_dot(ui, area, id, types[&id]);
        }
    }

    fn remove_button(&mut self, ui: &Ui, rect: Rect, id: u32) {
        let center = rect.right_top() + vec2(-2.0, 2.0);
        let place = Rect::from_center_size(center, Vec2::splat(26.0));
        let response = ui.interact(place, ui.scope_id().with(("remove", id)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Remove"));
        let fill = if response.hovered() { theme::MADDER } else { theme::INK };
        ui.painter().circle(center, 10.0, fill, Stroke::new(2.0, theme::TURMERIC));
        for (a, b) in [(vec2(-1.0, -1.0), vec2(1.0, 1.0)), (vec2(-1.0, 1.0), vec2(1.0, -1.0))] {
            ui.painter().line_segment([center + a * 3.5, center + b * 3.5], Stroke::new(2.0, theme::COTTON));
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.remove_chosen();
        }
    }

    fn row(&mut self, ui: &mut Ui, row: Rect, id: u32, n: usize, font: &impl Fn(f32) -> FontId) {
        let Some(node) = self.graph.get(id) else { return };
        let (input, plug, zoom) = (node.kind.inputs()[n], node.plugs[n], self.camera.zoom);
        let painter = ui.painter().clone();
        let left = pos2(row.left() + 10.0 * zoom, row.center().y);
        let right = pos2(row.right() - 9.0 * zoom, row.center().y);
        let label = |color: Color32| {
            painter.text(left, Align2::LEFT_CENTER, input.name, font(13.5), color);
        };
        match input.slot {
            _ if plug.from.is_some() => label(theme::INK),
            Slot::Place => {
                label(theme::INK);
                painter.text(right, Align2::RIGHT_CENTER, "pixel", font(13.0), theme::INK_SOFT);
            }
            Slot::Color(_) => {
                label(theme::INK);
                let swatch =
                    Rect::from_center_size(pos2(right.x - 15.0 * zoom, row.center().y), vec2(30.0, 15.0) * zoom);
                let mut color = plug.value.map(|part| (part * 255.0).round() as u8);
                let before = color;
                ui.scope_builder(UiBuilder::new().max_rect(swatch).id_salt(("color", id, n)), |ui| {
                    ui.spacing_mut().interact_size = swatch.size();
                    ui.color_edit_button_srgb(&mut color)
                });
                if color != before {
                    let value = color.map(|part| f32::from(part) / 255.0);
                    self.change(Change::Slide(id, n), |graph| graph.set(id, n, value));
                }
            }
            Slot::Number(start, min, max) | Slot::Any(start, min, max) => {
                let bar = row.shrink2(vec2(7.0, 2.0) * zoom);
                let part = ((plug.value[0] - min) / (max - min)).clamp(0.0, 1.0);
                painter.rect_filled(bar, 3.0 * zoom, theme::COTTON_DARK);
                painter.rect_filled(bar.with_max_x(bar.left() + bar.width() * part), 3.0 * zoom, theme::COTTON_DEEP);
                label(theme::INK);
                let text = short_number(plug.value[0]);
                painter.text(right - vec2(2.0 * zoom, 0.0), Align2::RIGHT_CENTER, text, font(13.5), theme::INK);
                let response = ui.interact(bar, ui.scope_id().with(("number", id, n)), Sense::click_and_drag());
                self.slide(ui, &response, bar.width(), (id, n), (start, min, max));
            }
        }
    }

    /// Changes a number by dragging it sideways or with the arrow keys.
    fn slide(
        &mut self,
        ui: &Ui,
        response: &Response,
        width: f32,
        (id, n): (u32, usize),
        (start, min, max): (f32, f32, f32),
    ) {
        let Some(old) = self.graph.get(id).map(|node| node.plugs[n].value[0]) else { return };
        let name = self.graph.get(id).map_or("", |node| node.kind.inputs()[n].name);
        response.widget_info(|| WidgetInfo::slider(true, f64::from(old), name));
        let mut new = old;
        if response.drag_started() {
            self.slide_from = old;
        }
        if response.dragged() && ui.input(|input| input.multi_touch().is_none()) {
            let fine = if ui.input(|input| input.modifiers.shift) { 0.1 } else { 1.0 };
            self.slide_from += response.drag_delta().x / width * (max - min) * fine;
            new = self.slide_from;
        }
        if response.double_clicked() {
            new = start;
        }
        if response.has_focus() {
            let steps = ui.input(|input| {
                f32::from(input.key_pressed(Key::ArrowRight)) - f32::from(input.key_pressed(Key::ArrowLeft))
            });
            new += steps * (max - min) / 100.0;
        }
        // Rounded only when it changes. A number from a link stays what it is.
        if new != old {
            let new = (new.clamp(min, max) * 1000.0).round() / 1000.0;
            self.change(Change::Slide(id, n), |graph| graph.set(id, n, [new; 3]));
        }
        response.clone().on_hover_cursor(CursorIcon::ResizeHorizontal);
    }

    fn dot(&self, ui: &Ui, area: Rect, dot: Dot, color: Color32) -> Response {
        let center = self.dot_position(area, dot);
        let id: Id = match dot {
            Dot::Out(id) => ui.scope_id().with(("out", id)),
            Dot::In(id, n) => ui.scope_id().with(("in", id, n)),
        };
        let reach = (12.0 * self.camera.zoom).max(9.0);
        let response =
            ui.interact(Rect::from_center_size(center, Vec2::splat(reach * 2.0)), id, Sense::click_and_drag());
        let grow = if response.hovered() || response.dragged() { 1.35 } else { 1.0 };
        let radius = 5.5 * self.camera.zoom * grow;
        ui.painter().circle(center, radius, color, Stroke::new(1.8 * self.camera.zoom, theme::DEEP));
        response.on_hover_cursor(CursorIcon::Crosshair)
    }

    fn output_dot(&mut self, ui: &Ui, area: Rect, id: u32, ty: Type) {
        let response = self.dot(ui, area, Dot::Out(id), theme::thread_color(ty));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Thread out"));
        if response.drag_started() || response.clicked() {
            self.loose = Some(Loose::From(id));
            self.sticky = response.clicked();
        }
    }

    fn input_dot(&mut self, ui: &Ui, area: Rect, id: u32, n: usize, types: &BTreeMap<u32, Type>) {
        let Some(plug) = self.graph.get(id).map(|node| node.plugs[n]) else { return };
        let color = plug.from.map_or(theme::COTTON_DEEP, |from| theme::thread_color(types[&from]));
        let response = self.dot(ui, area, Dot::In(id, n), color);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Thread in"));
        if response.drag_started() {
            self.sticky = false;
            // Pulling at a tied end takes it off, and the other end stays.
            if let Some(from) = plug.from {
                self.change(Change::Once, |graph| graph.disconnect(id, n));
                self.loose = Some(Loose::From(from));
                self.pulled_off = true;
            } else {
                self.loose = Some(Loose::To(id, n));
            }
        } else if response.clicked()
            && let Some(Loose::From(from)) = self.loose.take()
        {
            self.tie(ui, from, id, n);
        }
    }

    /// Draws the thread that is being pulled, and ties it when it is let go.
    fn loose_thread(&mut self, ui: &Ui, area: Rect, ground: &Response) {
        let Some(loose) = self.loose else { return };
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else { return };
        let (released, cancel) = ui.input(|input| (input.pointer.any_released(), input.key_pressed(Key::Escape)));
        let target = self.target(area, loose, pointer);
        let ends = target.and_then(|dot| Self::ends(loose, dot));
        let fits = ends.is_some_and(|(from, to, input)| self.graph.check(from, to, input).is_ok());

        let start = self.dot_position(
            area,
            match loose {
                Loose::From(id) => Dot::Out(id),
                Loose::To(id, n) => Dot::In(id, n),
            },
        );
        let end = target.filter(|_| fits).map_or(pointer, |dot| self.dot_position(area, dot));
        let color = if target.is_some() && !fits { theme::MADDER } else { theme::TURMERIC };
        let (from, to) = if matches!(loose, Loose::From(_)) { (start, end) } else { (end, start) };
        theme::thread(ui.painter(), from, to, color, self.camera.zoom);
        if fits {
            ui.painter().circle_stroke(end, 11.0 * self.camera.zoom, Stroke::new(2.0, theme::TURMERIC));
        }

        if cancel {
            self.loose = None;
        } else if self.sticky {
            if ground.clicked() {
                self.loose = None;
            }
        } else if released {
            self.loose = None;
            if let Some((from, to, input)) = ends {
                self.tie(ui, from, to, input);
            } else if area.contains(pointer) && !self.pulled_off {
                // Into the empty: offer something new for this end.
                self.menu = Some(Menu::new(self.camera.to_cloth(area, pointer), pointer, Some(loose)));
            }
            self.pulled_off = false;
        }
    }
}

/// At most three digits after the point, and none that say nothing.
fn short_number(number: f32) -> String {
    let text = format!("{number:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

impl Kind {
    /// Whether a node of this kind has something for the other end of a thread.
    pub const fn takes(self, loose: Loose) -> bool {
        match loose {
            Loose::From(_) => !self.inputs().is_empty(),
            Loose::To(..) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        let texts = [0.0, 1.0, -0.0001, 0.25, 10.0, -1.5, 0.0125].map(short_number);
        assert_eq!(texts, ["0", "1", "0", "0.25", "10", "-1.5", "0.013"]);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let area = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0));
        let mut camera = Camera { center: vec2(30.0, -20.0), zoom: 0.8 };
        let pointer = pos2(333.0, 444.0);
        let before = camera.to_cloth(area, pointer);
        camera.zoom_at(area, pointer, 1.5);
        assert!((camera.to_cloth(area, pointer) - before).length() < 0.01);
        assert!((camera.zoom - 1.2).abs() < 1e-5);
    }
}
