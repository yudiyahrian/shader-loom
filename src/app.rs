//! The window: what is where, and what the buttons do.

use crate::canvas::{Camera, Loose};
use crate::eval::{self, Pixel};
use crate::glsl::{self, Seats};
use crate::gpu::{Gpu, Numbers, View};
use crate::graph::{Graph, MOST_NODES};
use crate::ir::Type;
use crate::kind::{Group, Kind, Slot};
use crate::layout::Measure;
use crate::lower::{self, lower};
use crate::optimize::{Report, optimize};
use crate::presets::Preset;
use crate::share;
use crate::theme::{self, Cut as _, Look};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Role, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

/// Where a shared link leads when this is not running in a browser.
const HOME: &str = "https://www.yudiya.my.id/demos/shader-loom";
const CODE_LINE: f32 = 19.0;
/// Older steps are forgotten.
const MOST_STEPS: usize = 300;

/// What a change was about. The same thing again, soon after, belongs to the same step back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Once,
    Move(u32),
    Slide(u32, usize),
}

/// The list of nodes to add, open at some place on the cloth.
#[derive(Clone, Debug)]
pub struct Menu {
    at: Vec2,
    screen: Pos2,
    /// The thread that the new node should be tied to.
    loose: Option<Loose>,
    search: String,
    fresh: bool,
}

impl Menu {
    pub fn new(at: Vec2, screen: Pos2, loose: Option<Loose>) -> Self {
        Self { at, screen, loose, search: String::new(), fresh: true }
    }
}

/// The programs on the graphics card belong to this graph.
struct Woven {
    graph: Graph,
    screen: (Seats, usize),
    nodes: (Seats, usize),
    /// Whether anything moves on its own.
    alive: bool,
}

struct Code {
    text: String,
    report: Report,
    /// Not on the screen yet.
    fresh: bool,
}

pub struct ShaderLoom {
    pub(crate) graph: Graph,
    pub(crate) measure: Measure,
    pub(crate) camera: Camera,
    pub(crate) chosen: Option<u32>,
    pub(crate) menu: Option<Menu>,
    pub(crate) loose: Option<Loose>,
    /// The loose thread follows the pointer without a pressed button.
    pub(crate) sticky: bool,
    /// The loose thread was tied before.
    pub(crate) pulled_off: bool,
    /// The number that is being changed, without rounding.
    pub(crate) slide_from: f32,
    /// Missing in tests, where nothing can be drawn.
    pub(crate) gpu: Option<Gpu>,
    pub(crate) screen_numbers: Arc<Numbers>,
    /// Only the picture, nothing else.
    pub(crate) full: bool,
    woven: Option<Woven>,
    code: Option<Code>,
    show_code: bool,
    show_patterns: bool,
    swatches: Vec<TextureHandle>,
    /// The chip that is on its way from the shelf to the cloth.
    carried: Option<Kind>,
    past: Vec<Graph>,
    future: Vec<Graph>,
    last_change: (Change, f64),
    now: f64,
    /// When the picture was opened in full.
    full_since: f64,
    pointer: [f32; 2],
    note: Option<(String, f64)>,
    /// Where the cloth was in the last frame. When it changes, everything is brought into view.
    area: Rect,
    /// What the address of the page says about the graph.
    #[cfg(target_arch = "wasm32")]
    address: String,
    /// The address of the page belongs to this graph.
    #[cfg(target_arch = "wasm32")]
    written: bool,
}

impl ShaderLoom {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::with_context(&cc.egui_ctx);
        app.gpu = cc.gl.clone().map(Gpu::new);
        app
    }

    pub fn with_context(ctx: &Context) -> Self {
        theme::install(ctx);
        Self {
            graph: Preset::Batik.graph(),
            measure: Measure::WIDE,
            camera: Camera { center: Vec2::ZERO, zoom: 1.0 },
            chosen: None,
            menu: None,
            loose: None,
            sticky: false,
            pulled_off: false,
            slide_from: 0.0,
            gpu: None,
            screen_numbers: Arc::new(Numbers::new(&Graph::new(), &Seats::new(), 0, 0.0, [0.0; 2])),
            full: false,
            woven: None,
            code: None,
            show_code: false,
            show_patterns: false,
            swatches: Vec::new(),
            carried: None,
            past: Vec::new(),
            future: Vec::new(),
            last_change: (Change::Once, 0.0),
            now: 0.0,
            full_since: 0.0,
            pointer: [0.0; 2],
            note: Some((
                "Drag a number to change it. Pull a thread from any dot to tie nodes together.".to_owned(),
                5.0,
            )),
            area: Rect::NOTHING,
            #[cfg(target_arch = "wasm32")]
            address: String::new(),
            #[cfg(target_arch = "wasm32")]
            written: false,
        }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Changes the graph in a way that can be undone.
    pub(crate) fn change(&mut self, change: Change, edit: impl FnOnce(&mut Graph)) {
        let before = self.graph.clone();
        edit(&mut self.graph);
        if self.graph == before {
            return;
        }
        let goes_on = change != Change::Once && self.last_change.0 == change && self.now - self.last_change.1 < 1.0;
        if !goes_on {
            self.past.push(before);
            if self.past.len() > MOST_STEPS {
                self.past.remove(0);
            }
        }
        self.future.clear();
        self.last_change = (change, self.now);
        self.graph_is_new();
    }

    fn graph_is_new(&mut self) {
        self.code = None;
        #[cfg(target_arch = "wasm32")]
        {
            self.written = false;
        }
    }

    fn undo(&mut self) {
        if let Some(graph) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.graph, graph));
            self.after_jump();
        }
    }

    fn redo(&mut self) {
        if let Some(graph) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.graph, graph));
            self.after_jump();
        }
    }

    fn after_jump(&mut self) {
        self.last_change = (Change::Once, self.now);
        self.chosen = self.chosen.filter(|&id| self.graph.get(id).is_some());
        (self.loose, self.menu) = (None, None);
        self.graph_is_new();
    }

    pub(crate) fn remove_chosen(&mut self) {
        if let Some(id) = self.chosen.take() {
            self.change(Change::Once, |graph| {
                graph.remove(id);
            });
        }
    }

    pub(crate) fn say(&mut self, ctx: &Context, text: &str) {
        self.note = Some((text.to_owned(), self.now));
        ctx.request_repaint();
    }

    /// Replaces everything, and brings it into view.
    fn open(&mut self, graph: Graph) {
        self.change(Change::Once, |old| *old = graph);
        self.after_jump();
        self.chosen = None;
        self.area = Rect::NOTHING;
    }

    /// Adds a node in the middle of `at`, or next to the end of the thread it is tied to.
    fn add(&mut self, ctx: &Context, kind: Kind, at: Vec2, loose: Option<Loose>) {
        if self.graph.len() >= MOST_NODES {
            self.say(ctx, "The loom is full. Remove a node to make room.");
            return;
        }
        let size: Vec2 = self.measure.size(kind).into();
        let types = self.graph.types();
        let input = match loose {
            Some(Loose::From(from)) => best_input(kind, types[&from]),
            _ => None,
        };
        let corner = match (loose, input) {
            (Some(Loose::From(_)), Some(n)) => at - vec2(0.0, self.measure.input_height(kind, n)),
            (Some(Loose::To(..)), _) => at - vec2(size.x, self.measure.output_height(kind)),
            _ => at - size / 2.0,
        };
        let mut added = None;
        self.change(Change::Once, |graph| {
            added = graph.add(kind, corner.x, corner.y);
            let Some(new) = added else { return };
            let _ = match (loose, input) {
                (Some(Loose::From(from)), Some(n)) => graph.connect(from, new, n),
                (Some(Loose::To(to, n)), _) => graph.connect(new, to, n),
                _ => Ok(()),
            };
        });
        self.chosen = added;
    }

    fn keys(&mut self, ui: &Ui) {
        if ui.input(|input| input.key_pressed(Key::Escape)) && self.loose.is_none() {
            if self.full {
                self.full = false;
            } else if self.menu.is_none() && !self.show_patterns {
                self.chosen = None;
            }
            self.menu = None;
            self.show_patterns = false;
        }
        // While somebody writes, letters are letters.
        if ui.ctx().text_edit_focused() {
            return;
        }
        let pressed = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.redo();
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
        if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            self.remove_chosen();
        }
        if pressed(Modifiers::NONE, Key::F) {
            self.toggle_full();
        }
        if pressed(Modifiers::NONE, Key::A) && !self.full {
            self.open_menu(ui);
        }
    }

    fn toggle_full(&mut self) {
        self.full = !self.full;
        self.full_since = self.now;
    }

    fn open_menu(&mut self, ui: &Ui) {
        let pointer = ui.input(|input| input.pointer.hover_pos()).filter(|pointer| self.area.contains(*pointer));
        let screen = pointer.unwrap_or(self.area.center());
        self.menu = Some(Menu::new(self.camera.to_cloth(self.area, screen), screen, None));
    }

    fn tidy_up(&mut self) {
        let measure = self.measure;
        self.change(Change::Once, |graph| measure.tidy(graph));
        self.area = Rect::NOTHING;
    }

    // ---- the graphics card

    /// Makes new programs when the threads are not the same as before.
    fn weave(&mut self, ctx: &Context) {
        let Some(gpu) = self.gpu.clone() else { return };
        if self.woven.as_ref().is_some_and(|woven| woven.graph.same_shape(&self.graph)) {
            return;
        }
        let ids: Vec<u32> = self.graph.nodes().map(|(id, _)| id).collect();
        let live = |wanted: &[u32]| optimize(&lower(&self.graph, wanted, lower::Numbers::Live).program).0;
        let (screen, nodes) = (live(&[Graph::PICTURE]), live(&ids));
        let result = gpu.load(&glsl::screen(&screen, &self.graph), &glsl::probe(&nodes, &self.graph, &ids));
        let alive = self.graph.nodes().any(|(_, node)| node.kind == Kind::Time);
        // Also after a failure, or it would be tried again in every frame.
        let graph = self.graph.clone();
        self.woven = Some(Woven { graph, screen: glsl::seats(&screen), nodes: glsl::seats(&nodes), alive });
        if result.is_err() {
            self.say(ctx, "This graph is too much for the graphics card. The picture shows the last one that worked.");
        }
    }

    /// The numbers for the small pictures. Those for the big one go to `screen_numbers`.
    fn numbers(&mut self) -> Option<Arc<Numbers>> {
        let woven = self.woven.as_ref()?;
        let time = (self.now % 3600.0) as f32;
        let numbers = |(seats, rows): &(Seats, usize)| Numbers::new(&self.graph, seats, *rows, time, self.pointer);
        let nodes = Arc::new(numbers(&woven.nodes));
        self.screen_numbers = Arc::new(numbers(&woven.screen));
        Some(nodes)
    }

    /// Where the pointer is on the picture, measured like a place.
    fn follow_pointer(&mut self, ui: &Ui, picture: Rect) {
        if let Some(pointer) = ui.input(|input| input.pointer.latest_pos()).filter(|pointer| picture.contains(*pointer))
        {
            let at = (pointer - picture.center()) * 2.0 / picture.width().min(picture.height());
            self.pointer = [at.x, -at.y];
        }
    }

    fn picture(&self, ui: &Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::DEEP);
        if let Some(gpu) = &self.gpu {
            ui.painter().add(gpu.paint(rect, View::Screen, &self.screen_numbers));
        }
    }

    // ---- links

    fn link(&self) -> String {
        #[cfg(target_arch = "wasm32")]
        let home = web_sys::window()
            .and_then(|window| {
                let location = window.location();
                Some(format!("{}{}", location.origin().ok()?, location.pathname().ok()?))
            })
            .unwrap_or_else(|| HOME.to_owned());
        #[cfg(not(target_arch = "wasm32"))]
        let home = HOME;
        format!("{home}#g={}", share::to_link(&self.graph))
    }

    /// Opens the graph in the address, at the start and whenever somebody changes the address.
    #[cfg(target_arch = "wasm32")]
    fn read_address(&mut self, ctx: &Context, address: &str) {
        if self.address == address {
            return;
        }
        address.clone_into(&mut self.address);
        let Some(link) = address.trim_start_matches('#').strip_prefix("g=") else { return };
        match share::from_link(link) {
            Ok(graph) => {
                self.open(graph);
                self.note = None;
            }
            Err(share::BadLink) => {
                self.say(ctx, "This link is broken, so here is a pattern instead. Ask for the link again.");
            }
        }
    }

    /// Writes the graph into the address of the page, so that a reload keeps it.
    #[cfg(target_arch = "wasm32")]
    fn write_address(&mut self, ctx: &Context) {
        if self.written || self.past.is_empty() {
            return;
        }
        // Not while something is still changing.
        let wait = self.last_change.1 + 0.6 - self.now;
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        self.written = true;
        if let Some(history) = web_sys::window().and_then(|window| window.history().ok()) {
            let address = format!("#g={}", share::to_link(&self.graph));
            // Without it, the app still works.
            let _ = history.replace_state_with_url(&eframe::wasm_bindgen::JsValue::NULL, "", Some(&address));
        }
    }

    // ---- what is on the screen

    pub fn show(&mut self, ui: &mut Ui) {
        self.now = ui.input(|input| input.time);
        self.keys(ui);
        self.weave(ui.ctx());
        let numbers = self.numbers();
        let mut screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, theme::DEEP);
        if self.full {
            self.full_picture(ui, screen);
        } else if screen.width() >= 760.0 {
            self.wide(ui, &mut screen, numbers.as_ref());
        } else {
            self.tall(ui, &mut screen, numbers.as_ref());
        }
        if self.woven.as_ref().is_some_and(|woven| woven.alive) {
            ui.request_repaint();
        }
    }

    fn full_picture(&mut self, ui: &Ui, screen: Rect) {
        self.follow_pointer(ui, screen);
        self.picture(ui, screen);
        let response = ui.interact(screen, ui.scope_id().with("full"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Back to the loom"));
        if response.clicked() && self.now - self.full_since > 0.3 {
            self.full = false;
        }
        let opacity = (3.0 - (self.now - self.full_since)).clamp(0.0, 1.0) as f32;
        if opacity > 0.0 {
            let at = screen.center_bottom() - vec2(0.0, 40.0);
            theme::note(ui.painter(), at, screen.width(), "Click anywhere to go back", opacity);
            ui.request_repaint();
        }
    }

    fn wide(&mut self, ui: &mut Ui, screen: &mut Rect, numbers: Option<&Arc<Numbers>>) {
        let mut bar = screen.cut_top(52.0).shrink2(vec2(14.0, 10.0));
        let shelf = screen.cut_left(204.0);
        if self.show_code {
            let height = (screen.height() * 0.42).min(330.0);
            let drawer = screen.cut_bottom(height);
            self.drawer(ui, drawer);
        }
        self.set_area(*screen, Measure::WIDE);
        let picture = self.graph.get(Graph::PICTURE).map(|node| {
            let corner = self.camera.to_screen(self.area, vec2(node.x, node.y + crate::layout::HEAD));
            Rect::from_min_size(corner, Vec2::from(self.measure.picture(node.kind)) * self.camera.zoom)
        });
        if let Some(picture) = picture {
            self.follow_pointer(ui, picture);
        }
        self.work_area(ui, numbers);

        ui.painter().rect_filled(shelf, 0.0, theme::DEEP);
        self.shelf(ui, shelf.shrink2(vec2(12.0, 0.0)));

        let roomy = bar.width() > 830.0;
        let name = bar.cut_left(if roomy { 190.0 } else { 150.0 });
        ui.painter().text(name.left_center(), Align2::LEFT_CENTER, "Shader Loom", theme::bold(25.0), theme::COTTON);
        let mut left = |ui: &Ui, width: f32, text: &str, look: Look| {
            let rect = bar.cut_left(width);
            bar.cut_left(8.0);
            theme::button(ui, rect, text, look)
        };
        let look = if self.show_patterns { Look::Chosen } else { Look::Plain };
        if left(ui, 88.0, "Patterns", look).on_hover_text("Start from something finished").clicked() {
            self.show_patterns = !self.show_patterns;
        }
        if left(ui, 84.0, "Tidy up", Look::Plain).on_hover_text("Put the nodes in order").clicked() {
            self.tidy_up();
        }
        let usable = |steps: &[Graph]| if steps.is_empty() { Look::Off } else { Look::Plain };
        if left(ui, 66.0, "Undo", usable(&self.past)).on_hover_text("Ctrl+Z").clicked() {
            self.undo();
        }
        if left(ui, 66.0, "Redo", usable(&self.future)).on_hover_text("Ctrl+Y").clicked() {
            self.redo();
        }
        let mut right = |ui: &Ui, width: f32, text: &str, look: Look| {
            let rect = bar.cut_right(width);
            bar.cut_right(8.0);
            theme::button(ui, rect, text, look)
        };
        if right(ui, 96.0, "Copy link", Look::Plain).on_hover_text("The whole picture is in the link").clicked() {
            self.copy_link(ui);
        }
        let look = if self.show_code { Look::Chosen } else { Look::Plain };
        if right(ui, 66.0, "Code", look).on_hover_text("What the graphics card gets").clicked() {
            self.show_code = !self.show_code;
        }
        if roomy && right(ui, 104.0, "Full picture", Look::Plain).on_hover_text("F").clicked() {
            self.toggle_full();
        }
        if self.show_patterns {
            self.patterns(ui, self.area);
        }
    }

    fn tall(&mut self, ui: &mut Ui, screen: &mut Rect, numbers: Option<&Arc<Numbers>>) {
        let mut top = screen.cut_top(44.0).shrink2(vec2(10.0, 6.0));
        let height = (screen.width() * 0.66).min(screen.height() * 0.4);
        let picture = screen.cut_top(height);
        let bottom = screen.cut_bottom(56.0).shrink2(vec2(8.0, 7.0));
        self.follow_pointer(ui, picture);
        self.picture(ui, picture);
        let response = ui.interact(picture, ui.scope_id().with("picture"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Full picture"));
        if response.clicked() {
            self.toggle_full();
        }

        self.set_area(*screen, Measure::NARROW);
        if self.show_code {
            self.drawer(ui, *screen);
        } else {
            self.work_area(ui, numbers);
        }

        ui.painter().rect_filled(
            Rect::from_min_max(pos2(screen.left(), screen.bottom()), ui.max_rect().max),
            0.0,
            theme::DEEP,
        );
        ui.painter().text(top.left_center(), Align2::LEFT_CENTER, "Shader Loom", theme::bold(21.0), theme::COTTON);
        let usable = |steps: &[Graph]| if steps.is_empty() { Look::Off } else { Look::Plain };
        if theme::button(ui, top.cut_right(62.0), "Redo", usable(&self.future)).clicked() {
            self.redo();
        }
        top.cut_right(6.0);
        if theme::button(ui, top.cut_right(62.0), "Undo", usable(&self.past)).clicked() {
            self.undo();
        }

        let gap = 6.0;
        let width = (bottom.width() - 4.0 * gap) / 5.0;
        let cell = |n: usize| {
            let corner = bottom.min + vec2(n as f32 * (width + gap), 0.0);
            Rect::from_min_size(corner, vec2(width, bottom.height()))
        };
        let look = |on: bool| if on { Look::Chosen } else { Look::Plain };
        if theme::button(ui, cell(0), "Patterns", look(self.show_patterns)).clicked() {
            self.show_patterns = !self.show_patterns;
            self.menu = None;
        }
        if theme::button(ui, cell(1), "Add", look(self.menu.is_some())).clicked() {
            (self.show_patterns, self.show_code) = (false, false);
            if self.menu.take().is_none() {
                let screen = self.area.center();
                self.menu = Some(Menu::new(self.camera.to_cloth(self.area, screen), screen, None));
            }
        }
        if theme::button(ui, cell(2), "Tidy up", Look::Plain).clicked() {
            self.show_code = false;
            self.tidy_up();
        }
        if theme::button(ui, cell(3), "Code", look(self.show_code)).clicked() {
            self.show_code = !self.show_code;
            (self.show_patterns, self.menu) = (false, None);
        }
        if theme::button(ui, cell(4), "Copy link", Look::Plain).clicked() {
            self.copy_link(ui);
        }
        if self.show_patterns {
            self.patterns(ui, picture.union(*screen));
        }
    }

    fn copy_link(&mut self, ui: &Ui) {
        let link = self.link();
        self.say(ui.ctx(), "Link copied. Whoever opens it gets this loom.");
        ui.copy_text(link);
    }

    /// Brings everything into view when the place for the cloth has changed.
    fn set_area(&mut self, area: Rect, measure: Measure) {
        if self.measure != measure {
            // The picture has another size now, so the columns are somewhere else.
            self.measure = measure;
            measure.tidy(&mut self.graph);
            self.area = Rect::NOTHING;
        }
        if self.area != area {
            self.area = area;
            let least = if measure.is_wide() { 0.45 } else { 0.95 };
            let picture = self.graph.get(Graph::PICTURE);
            let middle = picture.map_or(0.0, |node| node.y + measure.size(node.kind).1 / 2.0);
            self.camera = Camera::fit(area, measure.bounds(&self.graph), least, middle);
        }
    }

    fn work_area(&mut self, ui: &mut Ui, numbers: Option<&Arc<Numbers>>) {
        let area = self.area;
        self.cloth(ui, area, numbers);
        self.carry(ui, area);
        self.show_note(ui, area);
        self.show_menu(ui, area);
    }

    fn show_note(&mut self, ui: &Ui, area: Rect) {
        let Some((text, since)) = &self.note else { return };
        let left = 6.0 - (self.now - since);
        if left <= 0.0 {
            self.note = None;
            return;
        }
        let at = area.center_bottom() - vec2(0.0, 34.0);
        theme::note(ui.painter(), at, area.width().min(620.0), text, left.clamp(0.0, 1.0) as f32);
        ui.request_repaint();
    }

    fn shelf(&mut self, ui: &mut Ui, rect: Rect) {
        let mut child = ui.new_child(UiBuilder::new().id_salt("shelf").max_rect(rect));
        let (clicked, dragged) =
            ScrollArea::vertical().show(&mut child, |ui| chips(ui, rect.width(), "", |_| true)).inner;
        if let Some(kind) = clicked {
            let at = self.free_place(kind);
            self.add(ui.ctx(), kind, at, None);
        }
        if dragged.is_some() {
            self.carried = dragged;
        }
    }

    /// The place closest to the middle of the screen where a new node covers nothing.
    fn free_place(&self, kind: Kind) -> Vec2 {
        let size = Vec2::from(self.measure.size(kind)) + Vec2::splat(20.0);
        let taken: Vec<Rect> = self
            .graph
            .nodes()
            .map(|(_, node)| Rect::from_min_size(pos2(node.x, node.y), self.measure.size(node.kind).into()))
            .collect();
        let visible = Rect::from_center_size(self.camera.center.to_pos2(), self.area.size() / self.camera.zoom);
        let step = 24.0;
        let (columns, rows) = ((visible.width() / step / 2.0) as i32, (visible.height() / step / 2.0) as i32);
        (-rows..=rows)
            .flat_map(|row| (-columns..=columns).map(move |column| vec2(column as f32, row as f32) * step))
            .map(|offset| Rect::from_center_size(visible.center() + offset, size))
            .filter(|place| visible.contains_rect(*place) && !taken.iter().any(|node| node.intersects(*place)))
            .min_by(|a, b| {
                let far = |place: &Rect| place.center().distance(visible.center());
                far(a).total_cmp(&far(b))
            })
            .map_or(self.camera.center, |place| place.center().to_vec2())
    }

    /// The chip that follows the pointer until it is dropped on the cloth.
    fn carry(&mut self, ui: &Ui, area: Rect) {
        let Some(kind) = self.carried else { return };
        let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else { return };
        let size = Vec2::from(self.measure.size(kind)) * self.camera.zoom;
        let ghost = Rect::from_center_size(pointer, size);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("carried")));
        let radius = CornerRadius::same(5);
        painter.rect_filled(ghost, radius, theme::COTTON.gamma_multiply(0.75));
        painter.rect_stroke(ghost, radius, Stroke::new(2.0, theme::group_color(kind.group())), StrokeKind::Inside);
        painter.text(
            ghost.center_top() + vec2(0.0, 16.0),
            Align2::CENTER_CENTER,
            kind.name(),
            theme::bold(15.0),
            theme::INK,
        );
        if ui.input(|input| input.pointer.any_released() || !input.pointer.any_down()) {
            self.carried = None;
            if area.contains(pointer) {
                self.add(ui.ctx(), kind, self.camera.to_cloth(area, pointer), None);
            }
        }
    }

    fn show_menu(&mut self, ui: &mut Ui, area: Rect) {
        let Some(mut menu) = self.menu.take() else { return };
        let size = vec2(236.0, 330.0).min(area.size() - Vec2::splat(16.0));
        let room = area.shrink(8.0);
        let corner = menu.screen.clamp(room.min, (room.max - size).max(room.min));
        let rect = Rect::from_min_size(corner, size);
        // Nothing below the list should notice the pointer.
        let ground = ui.interact(rect, ui.scope_id().with("menu"), Sense::click_and_drag());
        ui.painter().rect_filled(rect.expand(1.5), 6.0, theme::TURMERIC);
        ui.painter().rect_filled(rect, 5.0, theme::DEEP);
        let inside = rect.shrink(10.0);
        let mut child = ui.new_child(UiBuilder::new().id_salt("menu").max_rect(inside));
        let search = TextEdit::singleline(&mut menu.search)
            .hint_text("Find a node")
            .font(theme::body(17.0))
            .desired_width(inside.width() - 8.0);
        let response = child.add(search);
        // On a phone, the keyboard would cover the list.
        if menu.fresh && self.measure.is_wide() {
            response.request_focus();
        }
        child.add_space(6.0);
        let fits = |kind: Kind| menu.loose.is_none_or(|loose| kind.takes(loose));
        let list = ScrollArea::vertical().show(&mut child, |ui| chips(ui, inside.width(), &menu.search, fits));
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        let first =
            Kind::ALL.into_iter().filter(|&kind| fits(kind) && matches(kind, &menu.search)).min_by_key(|kind| {
                // What starts with the letters comes first.
                !kind.name().to_lowercase().starts_with(&menu.search.trim().to_lowercase())
            });
        let picked = list.inner.0.or(first.filter(|_| enter && !menu.search.trim().is_empty()));
        if let Some(kind) = picked {
            self.add(ui.ctx(), kind, menu.at, menu.loose);
            return;
        }
        let elsewhere = ui.input(|input| {
            input.pointer.any_pressed() && input.pointer.interact_pos().is_some_and(|pointer| !rect.contains(pointer))
        });
        let keep = menu.fresh || !elsewhere;
        menu.fresh = false;
        if keep && !(enter && !ground.contains_pointer()) {
            self.menu = Some(menu);
        }
    }

    fn patterns(&mut self, ui: &mut Ui, area: Rect) {
        // One picture in every frame, because the processor paints them.
        if let Some(preset) = Preset::ALL.get(self.swatches.len()) {
            let picture = swatch(*preset);
            self.swatches.push(ui.ctx().load_texture(preset.name(), picture, TextureOptions::LINEAR));
            ui.request_repaint();
        }
        let ground = ui.interact(area, ui.scope_id().with("patterns"), Sense::click_and_drag());
        ui.painter().rect_filled(area, 0.0, theme::DEEP.gamma_multiply(0.92));
        let gap = if self.measure.is_wide() { 14.0 } else { 10.0 };
        let columns = ((area.width() - gap) / (104.0 + gap)).floor().clamp(2.0, 4.0);
        let width = ((area.width() - gap * (columns + 1.0)) / columns).min(212.0);
        let card = vec2(width, width * 0.7 + 30.0);
        let rows = (Preset::ALL.len() as f32 / columns).ceil();
        let whole = vec2(columns * (width + gap) - gap, rows * (card.y + gap) - gap);
        let mut child = ui.new_child(UiBuilder::new().id_salt("patterns").max_rect(area));
        let mut picked = None;
        ScrollArea::vertical().show(&mut child, |ui| {
            let height = (whole.y + 2.0 * gap).max(area.height());
            let (_, inside) = ui.allocate_space(vec2(area.width(), height));
            let corner = inside.center() - whole / 2.0;
            for (n, preset) in Preset::ALL.into_iter().enumerate() {
                let (column, row) = (n % columns as usize, n / columns as usize);
                let at = corner + vec2(column as f32 * (width + gap), row as f32 * (card.y + gap));
                let rect = Rect::from_min_size(at, card);
                let response = ui.interact(rect, ui.scope_id().with(("pattern", n)), Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, preset.name()));
                let bright = response.hovered() || response.has_focus();
                if bright {
                    ui.painter().rect_filled(rect.expand(3.0), 5.0, theme::TURMERIC);
                }
                ui.painter().rect_filled(rect, 3.0, theme::COTTON);
                let picture = Rect::from_min_size(at, vec2(width, width * 0.7)).shrink(5.0);
                if let Some(texture) = self.swatches.get(n) {
                    let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), picture, all, Color32::WHITE);
                }
                let label = rect.center_bottom() - vec2(0.0, 16.0);
                ui.painter().text(label, Align2::CENTER_CENTER, preset.name(), theme::body(16.0), theme::INK);
                if response.clicked() {
                    picked = Some(preset);
                }
            }
        });
        if let Some(preset) = picked {
            let mut graph = preset.graph();
            self.measure.tidy(&mut graph);
            self.open(graph);
            self.show_patterns = false;
        } else if ground.clicked() {
            self.show_patterns = false;
        }
    }

    // ---- the code

    fn drawer(&mut self, ui: &mut Ui, mut rect: Rect) {
        let mut code = self.code.take().unwrap_or_else(|| {
            let lowered = lower(&self.graph, &[Graph::PICTURE], lower::Numbers::Baked);
            let (program, report) = optimize(&lowered.program);
            Code { text: glsl::shadertoy(&program, &self.graph).trim_start().to_owned(), report, fresh: true }
        });
        ui.painter().rect_filled(rect, 0.0, theme::DEEP);
        let mut bar = rect.cut_top(44.0).shrink2(vec2(12.0, 7.0));
        let wide = bar.width() > 560.0;
        let copy = theme::button(
            ui,
            bar.cut_right(if wide { 176.0 } else { 74.0 }),
            if wide { "Copy for Shadertoy" } else { "Copy" },
            Look::Plain,
        );
        if copy.clicked() {
            ui.copy_text(code.text.clone());
            self.say(ui.ctx(), "Code copied. Paste it into a new shader on shadertoy.com.");
        }
        let Report { before, after } = code.report;
        let steps = if after == 1 { "step" } else { "steps" };
        let text = if wide {
            format!("{after} {steps} for every pixel. It was {before} before the compiler tidied up.")
        } else {
            format!("{after} {steps} per pixel, was {before}")
        };
        ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, text, theme::body(16.0), theme::COTTON);
        let inside = rect.shrink2(vec2(12.0, 0.0));
        ui.painter().rect_filled(inside, 4.0, Color32::from_rgb(0x0C, 0x10, 0x29));
        let mut child = ui.new_child(UiBuilder::new().id_salt("code").max_rect(inside.shrink(10.0)));
        let mut scroll = ScrollArea::both().auto_shrink(false);
        if std::mem::take(&mut code.fresh) {
            // The helpers come first, but the part that belongs to the graph is more interesting.
            let line = code.text.lines().position(|line| line.starts_with("void mainImage")).unwrap_or(0);
            scroll = scroll.vertical_scroll_offset(line as f32 * CODE_LINE);
        }
        scroll.show(&mut child, |ui| {
            ui.add(egui::Label::new(paint_code(&code.text)).selectable(true).extend());
        });
        self.code = Some(code);
    }
}

impl eframe::App for ShaderLoom {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        {
            let hash = frame.info().web_info.location.hash.clone();
            self.read_address(ui.ctx(), &hash);
            self.write_address(ui.ctx());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = frame;
        self.show(ui);
    }
}

/// All nodes that match, in their groups. Returns the one that was clicked and the one that is
/// being dragged away.
fn chips(ui: &mut Ui, width: f32, search: &str, fits: impl Fn(Kind) -> bool) -> (Option<Kind>, Option<Kind>) {
    let (mut clicked, mut dragged) = (None, None);
    let (gap, height) = (4.0, 25.0);
    let chip = vec2((width - gap) / 2.0, height);
    for group in Group::SHELF {
        let kinds: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|&kind| kind.group() == group && fits(kind) && matches(kind, search))
            .collect();
        if kinds.is_empty() {
            continue;
        }
        let rows = kinds.len().div_ceil(2) as f32;
        let (_, place) = ui.allocate_space(vec2(width, 22.0 + rows * (height + gap)));
        let title = place.left_top() + vec2(0.0, 11.0);
        ui.painter().text(title, Align2::LEFT_CENTER, group.name(), theme::bold(15.0), theme::COTTON);
        for (n, kind) in kinds.into_iter().enumerate() {
            let at = vec2((n % 2) as f32 * (chip.x + gap), 22.0 + (n / 2) as f32 * (height + gap));
            let response = theme::chip(ui, Rect::from_min_size(place.min + at, chip), kind.name(), group);
            if response.clicked() {
                clicked = Some(kind);
            }
            if response.drag_started() {
                dragged = Some(kind);
            }
            response.on_hover_text(kind.about());
        }
    }
    (clicked, dragged)
}

fn matches(kind: Kind, search: &str) -> bool {
    let search = search.trim().to_lowercase();
    kind.group() != Group::End
        && (kind.name().to_lowercase().contains(&search) || kind.about().to_lowercase().contains(&search))
}

/// The input where a thread of this type makes the most sense.
fn best_input(kind: Kind, ty: Type) -> Option<usize> {
    let wanted = |slot: Slot| match slot {
        Slot::Any(..) => true,
        _ => slot.ty() == Some(ty),
    };
    let inputs = kind.inputs();
    inputs.iter().position(|input| wanted(input.slot)).or((!inputs.is_empty()).then_some(0))
}

/// A small picture of a pattern, painted by the processor.
fn swatch(preset: Preset) -> ColorImage {
    let (width, height) = (168_usize, 112_usize);
    let (program, _) = optimize(&lower(&preset.graph(), &[Graph::PICTURE], lower::Numbers::Baked).program);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (x, y) = (x as f32 + 0.5, height as f32 - y as f32 - 0.5);
            let position = [(2.0 * x - width as f32) / height as f32, 2.0 * y / height as f32 - 1.0];
            let values = eval::run(&program, Pixel { position, pointer: [0.0; 2], time: 9.0 }, |_| [0.0; 3]);
            let [r, g, b] = values[program.results[0].0 as usize].map(|part| (part.clamp(0.0, 1.0) * 255.0) as u8);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    ColorImage::new([width, height], pixels)
}

/// Colors for the code: types, numbers, comments and everything else.
fn paint_code(code: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut add = |text: &str, color: Color32| {
        job.append(
            text,
            0.0,
            TextFormat { line_height: Some(CODE_LINE), ..TextFormat::simple(theme::code(13.0), color) },
        );
    };
    let mut rest = code;
    while let Some(first) = rest.chars().next() {
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
        let end = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if word(first) {
            rest.find(|c| !word(c)).unwrap_or(rest.len())
        } else {
            rest.find(word).map_or(rest.len(), |end| rest.find("//").map_or(end, |note| end.min(note)))
        };
        let (piece, after) = rest.split_at(end.max(first.len_utf8()));
        let color = match piece {
            _ if piece.starts_with("//") => Color32::from_rgb(0x8A, 0x90, 0xBE),
            "void" | "float" | "vec2" | "vec3" | "vec4" | "uint" | "uvec2" | "ivec2" | "int" | "out" | "in"
            | "return" | "for" | "if" => theme::thread_color(Type::Vec2),
            _ if first.is_ascii_digit() => theme::thread_color(Type::Vec3),
            _ => theme::COTTON,
        };
        add(piece, color);
        rest = after;
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painting_the_code_does_not_change_it() {
        for preset in Preset::ALL {
            let graph = preset.graph();
            let (program, _) = optimize(&lower(&graph, &[Graph::PICTURE], lower::Numbers::Baked).program);
            let code = glsl::shadertoy(&program, &graph);
            assert_eq!(paint_code(&code).text, code);
        }
    }

    #[test]
    fn a_new_node_takes_the_thread_where_it_makes_sense() {
        assert_eq!(best_input(Kind::Circle, Type::Vec2), Some(0));
        assert_eq!(best_input(Kind::Circle, Type::Float), Some(1));
        assert_eq!(best_input(Kind::Blend, Type::Vec3), Some(0));
        assert_eq!(best_input(Kind::Blend, Type::Float), Some(2));
        assert_eq!(best_input(Kind::Position, Type::Float), None);
    }
}
