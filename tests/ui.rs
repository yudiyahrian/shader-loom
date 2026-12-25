//! Uses the app the way a person does. There is no graphics card here, so nothing is drawn, but
//! everything else is real.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use shader_loom::app::ShaderLoom;
use shader_loom::graph::Graph;
use shader_loom::kind::Kind;

const SCREENS: [Vec2; 5] =
    [vec2(1440.0, 900.0), vec2(1024.0, 700.0), vec2(768.0, 1024.0), vec2(390.0, 760.0), vec2(360.0, 600.0)];

fn open(size: Vec2) -> Harness<'static, ShaderLoom> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|cc| ShaderLoom::with_context(&cc.egui_ctx));
    harness.run_steps(3);
    harness
}

fn click(app: &mut Harness<'_, ShaderLoom>, name: &str) {
    app.get_by_label(name).click();
    app.run_steps(3);
}

/// Presses at one place, moves in a few steps, and lets go at the other.
fn drag(app: &mut Harness<'_, ShaderLoom>, from: Pos2, to: Pos2) {
    app.event(Event::PointerMoved(from));
    app.run_steps(1);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    app.event(button(from, true));
    app.run_steps(1);
    for n in 1..=6 {
        app.event(Event::PointerMoved(from.lerp(to, n as f32 / 6.0)));
        app.run_steps(1);
    }
    app.event(button(to, false));
    app.run_steps(3);
}

fn count(app: &Harness<'_, ShaderLoom>, kind: Kind) -> usize {
    app.state().graph().nodes().filter(|(_, node)| node.kind == kind).count()
}

#[test]
fn everything_is_on_the_screen() {
    for size in SCREENS {
        let app = open(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut buttons: Vec<(&str, Rect)> = ["Patterns", "Tidy up", "Undo", "Redo", "Code", "Copy link"]
            .map(|name| (name, app.get_by_label(name).rect()))
            .to_vec();
        buttons
            .extend(app.query_by_label("Full picture").filter(|_| size.x > 700.0).map(|b| ("Full picture", b.rect())));
        for (n, (name, rect)) in buttons.iter().enumerate() {
            assert!(rect.width() >= 60.0 && rect.height() >= 30.0, "{name} is only {rect:?} on {size:?}");
            assert!(screen.contains_rect(*rect), "{name} on {size:?}");
            for (other, place) in &buttons[n + 1..] {
                assert!(!rect.intersects(*place), "{name} and {other} overlap on {size:?}");
            }
        }
        // On a big screen, every node of the first pattern can be seen without scrolling. On a
        // phone, at least the picture can.
        let phone = size.x < 700.0;
        for (_, node) in app.state().graph().nodes().filter(|(id, _)| !phone || *id == Graph::PICTURE) {
            let mut found =
                app.get_all_by_label(node.kind.name()).filter(|found| found.accesskit_node().role() == Role::Button);
            assert!(found.any(|found| screen.contains_rect(found.rect())), "{:?} on {size:?}", node.kind);
        }
    }
}

#[test]
fn patterns_open_and_undo_brings_the_old_one_back() {
    for size in SCREENS {
        let mut app = open(size);
        let batik = app.state().graph().len();
        click(&mut app, "Patterns");
        click(&mut app, "Tunnel");
        assert_eq!(count(&app, Kind::Polar), 1, "on {size:?}");
        click(&mut app, "Undo");
        assert_eq!((count(&app, Kind::Polar), app.state().graph().len()), (0, batik));
        click(&mut app, "Redo");
        assert_eq!(count(&app, Kind::Polar), 1, "on {size:?}");
    }
}

#[test]
fn a_chip_can_be_clicked_or_dragged_onto_the_cloth() {
    let mut app = open(vec2(1280.0, 800.0));
    let nodes = |app: &Harness<'_, ShaderLoom>| -> Vec<Rect> {
        let sizes = shader_loom::layout::Measure::WIDE;
        let rect = |x, y, kind| Rect::from_min_size(pos2(x, y), sizes.size(kind).into());
        app.state().graph().nodes().map(|(_, node)| rect(node.x, node.y, node.kind)).collect()
    };
    let before = nodes(&app);
    click(&mut app, "Stripes");
    assert_eq!(count(&app, Kind::Stripes), 1);
    let new = *nodes(&app).last().unwrap();
    assert!(before.iter().all(|node| !node.intersects(new)), "it covers something");
    app.key_press(Key::Delete);
    app.run_steps(2);
    assert_eq!(count(&app, Kind::Stripes), 0);

    let chip = app.get_by_label("Checker").rect().center();
    drag(&mut app, chip, pos2(700.0, 700.0));
    let node = app.get_all_by_label("Checker").map(|found| found.rect()).find(|rect| rect.left() > 210.0).unwrap();
    assert!((node.center() - pos2(700.0, 700.0)).length() < 3.0, "it lies at {node:?}");
    // Dropped next to the cloth, it goes back to the shelf.
    drag(&mut app, chip, pos2(700.0, 20.0));
    assert_eq!(count(&app, Kind::Checker), 1);
}

#[test]
fn a_thread_dropped_into_the_empty_offers_nodes_that_fit() {
    let mut app = open(vec2(1280.0, 800.0));
    click(&mut app, "Patterns");
    click(&mut app, "Blank");
    let nodes = app.state().graph().len();
    let out = app.get_by_label("Thread out").rect().center();
    drag(&mut app, out, out + vec2(20.0, 190.0));
    // Position takes nothing, so it is not on the list, only on the shelf and on the cloth.
    assert_eq!(app.get_all_by_label("Position").count(), 2);
    for letter in "ripp".chars() {
        app.event(Event::Text(letter.to_string()));
        app.run_steps(1);
    }
    app.key_press(Key::Enter);
    app.run_steps(3);
    let graph = app.state().graph();
    assert_eq!((graph.len(), count(&app, Kind::Ripple)), (nodes + 1, 1));
    let (_, ripple) = graph.nodes().find(|(_, node)| node.kind == Kind::Ripple).unwrap();
    assert!(ripple.plugs[0].from.is_some(), "the thread is tied to the new node");
}

#[test]
fn threads_can_be_pulled_off_and_tied_again() {
    let mut app = open(vec2(1280.0, 800.0));
    click(&mut app, "Patterns");
    click(&mut app, "Blank");
    let tied = |app: &Harness<'_, ShaderLoom>| app.state().graph().get(Graph::PICTURE).unwrap().plugs[0].from.is_some();
    assert!(tied(&app));
    let (out, into) = (app.get_by_label("Thread out").rect().center(), app.get_by_label("Thread in").rect().center());
    drag(&mut app, into, into + vec2(-60.0, 240.0));
    assert!(!tied(&app));
    drag(&mut app, out, into + vec2(6.0, 4.0));
    assert!(tied(&app));
}

#[test]
fn a_number_can_be_dragged_and_one_undo_takes_all_of_it_back() {
    for size in [vec2(1280.0, 800.0), vec2(390.0, 760.0)] {
        let mut app = open(size);
        // Its last node is in view on every screen.
        click(&mut app, "Patterns");
        click(&mut app, "Silk");
        let before = app.state().graph().clone();
        let bar = app.get_by_label("contrast").rect();
        drag(&mut app, bar.center(), bar.center() + vec2(bar.width() * -0.3, 0.0));
        assert_ne!(*app.state().graph(), before, "on {size:?}");
        click(&mut app, "Undo");
        assert_eq!(*app.state().graph(), before, "on {size:?}");
    }
}

#[test]
fn the_code_follows_the_graph() {
    for size in SCREENS {
        let mut app = open(size);
        click(&mut app, "Code");
        let has = |app: &Harness<'_, ShaderLoom>, what: &str| app.query_all_by_label_contains(what).next().is_some();
        assert!(has(&app, "petal1"), "on {size:?}");
        click(&mut app, "Code");
        click(&mut app, "Patterns");
        click(&mut app, "Silk");
        click(&mut app, "Code");
        assert!(has(&app, "warp1") && !has(&app, "petal1"), "on {size:?}");
    }
}
