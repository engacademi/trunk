//! Pointer and keyboard on the canvas, in a window without a screen.
use super::*;
use crate::scene::Object;
use egui::{Event, Modifiers, PointerButton};

const NAMES: Names = Names {
    title: ["Here", "Cloud"],
    only: ["Only here", "Only there"],
};

fn frame(ctx: &egui::Context, canvas: &mut Canvas, events: Vec<Event>) -> Rect {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840., 480.))),
        events,
        // Far enough apart that two clicks are not a double click.
        time: Some(ctx.input(|i| i.time) + 0.5),
        ..Default::default()
    };
    let mut field = Rect::NOTHING;
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            canvas.show(ui, &NAMES, 440.);
            field = ctx
                .read_response(ui.id().with(("model-camera", 0usize)))
                .unwrap()
                .rect;
        });
    });
    field
}

fn look() -> egui::Context {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    ctx
}

fn click(ctx: &egui::Context, c: &mut Canvas, pos: Pos2) {
    frame(ctx, c, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            c,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
}

fn drag(ctx: &egui::Context, c: &mut Canvas, button: PointerButton) {
    let (from, to) = (pos2(160., 145.), pos2(205., 175.));
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(ctx, c, vec![Event::PointerMoved(from)]);
    frame(ctx, c, vec![press(from, true)]);
    frame(ctx, c, vec![Event::PointerMoved(to)]);
    frame(ctx, c, vec![press(to, false)]);
}

fn model(kind: Kind, value: &str) -> Scene {
    let wide = if value == "1" { 10. } else { 11. };
    let part = Object {
        label: "Part".into(),
        shape: match kind {
            Kind::Solid => {
                Shape::Surface(vec![[[-10., -10., 0.], [wide, 0., 0.], [-10., 10., 0.]]])
            }
            Kind::Circuit => Shape::Wire(vec![[-10., 0., 0.], [10., 0., 0.]]),
        },
        properties: [("load".into(), value.into())].into(),
        layout: false,
    };
    Scene::new(kind, [("part".into(), part)].into())
}

#[test]
fn a_click_beside_the_model_leaves_the_difference_and_brings_the_view_back() {
    for kind in [Kind::Solid, Kind::Circuit] {
        for overlay in [true, false] {
            let ctx = look();
            let mut c = Canvas::new(Pair::new([model(kind, "1"), model(kind, "2")]));
            c.overlay = overlay;
            (c.camera.zoom, c.camera.pan) = (1.17, vec2(2., 10.));
            c.focus(0);
            let field = frame(&ctx, &mut c, vec![]);
            click(&ctx, &mut c, field.center());
            assert_eq!(c.selected, Some(0), "a click on the model keeps it");
            drag(&ctx, &mut c, PointerButton::Primary);
            assert_eq!(c.selected, Some(0), "turning keeps it");
            click(&ctx, &mut c, field.right_top() + vec2(-4., 4.));
            assert_eq!(
                (c.selected, c.camera.zoom, c.camera.pan),
                (None, 1.17, vec2(2., 10.))
            );
        }
    }
}

#[test]
fn a_click_on_what_changed_or_on_its_row_goes_there() {
    let ctx = look();
    let mut c = Canvas::new(Pair::new([
        model(Kind::Circuit, "1"),
        model(Kind::Circuit, "2"),
    ]));
    let field = frame(&ctx, &mut c, vec![]);
    click(&ctx, &mut c, field.center());
    assert_eq!(c.selected, Some(0));
    c.leave_focus();
    let row = pos2(200., field.bottom() + 28. + 14.);
    click(&ctx, &mut c, row);
    assert_eq!(c.selected, Some(0));
    click(&ctx, &mut c, row);
    assert_eq!(c.selected, None, "the same row again lets go");
}

#[test]
fn both_kinds_turn_move_and_zoom() {
    for kind in [Kind::Solid, Kind::Circuit] {
        let scene = || Scene::new(kind, Default::default());
        let mut c = Canvas::new(Pair::new([scene(), scene()]));
        let ctx = look();
        frame(&ctx, &mut c, vec![]);
        let yaw = c.camera.yaw;
        drag(&ctx, &mut c, PointerButton::Primary);
        if kind == Kind::Solid {
            assert_ne!(c.camera.yaw, yaw);
            assert_eq!(c.camera.pan, Vec2::ZERO);
            drag(&ctx, &mut c, PointerButton::Secondary);
        } else {
            assert_eq!(c.camera.yaw, yaw);
        }
        assert!(c.camera.pan.length() > 10.);
        frame(
            &ctx,
            &mut c,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 60.),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(c.camera.zoom > 1.0);
    }
}

#[test]
fn one_version_alone_has_no_list_and_the_whole_place() {
    let ctx = look();
    let alone = |present| {
        Canvas::of(
            Pair::new([
                model(Kind::Circuit, "1"),
                Scene::new(Kind::Circuit, Default::default()),
            ]),
            present,
        )
    };
    let one = frame(&ctx, &mut alone([true, false]), vec![]);
    let two = frame(&ctx, &mut alone([true, true]), vec![]);
    assert!(
        one.width() > two.width() * 1.9 && one.height() > two.height() * 1.3,
        "{one:?} {two:?}"
    );
}

#[test]
fn differences_from_the_design_point_at_the_drawing() {
    let mut pair = Pair::new([model(Kind::Circuit, "1"), model(Kind::Circuit, "1")]);
    assert!(pair.deltas.is_empty());
    let said = Pair::new([model(Kind::Circuit, "1"), model(Kind::Circuit, "2")]).deltas;
    let said = said
        .into_iter()
        .map(|d| Delta {
            id: "somewhere else".into(),
            ..d
        })
        .collect();
    point_at(&mut pair, said);
    assert_eq!(
        (pair.deltas[0].id.as_str(), pair.deltas[0].bounds.max[0]),
        ("part", 10.)
    );
}

#[test]
fn the_words_of_a_wide_circuit_stay_readable_apart_and_in_the_window() {
    let part = |name: &str, value: &str, x: f32| {
        format!(
            r#"(symbol (lib_id "Device:R") (at {x} 60 0) (unit 1) (uuid "{name}")
            (property "Reference" "{name}" (at {} 59 0) (effects (font (size 1.27 1.27)) (justify left)))
            (property "Value" "{value}" (at {} 61 0) (effects (font (size 1.27 1.27)) (justify left))))"#,
            x + 3.,
            x + 3.
        )
    };
    let text = format!(
        r#"(kicad_sch (version 20250114) (lib_symbols (symbol "Device:R" (symbol "R_0_1" (rectangle (start -1 -2.5) (end 1 2.5)))))
        {} {} (text ".tran 0.00005 0.12 0 0.00005" (at 20 40 0) (effects (font (size 1.27 1.27)))) (wire (pts (xy 20 57.5) (xy 180 57.5)) (uuid "w")))"#,
        part("R1", "1k", 30.),
        part("C1", "470u", 176.)
    );
    let Ok(crate::preview::Preview::Objects(scene)) =
        crate::preview::decode("wide.kicad_sch", "", text.as_bytes())
    else {
        panic!("not drawn")
    };
    let mut canvas = Canvas::of(
        Pair::new([scene, Scene::new(Kind::Circuit, Default::default())]),
        [true, true],
    );
    let ctx = look();
    let field = frame(&ctx, &mut canvas, vec![]);
    let mut lines = vec![];
    let _ = ctx.run(Default::default(), |ctx| {
        let view = Transform::new(&canvas.camera, canvas.fitted_extent, Kind::Circuit, field);
        let painter = ctx.layer_painter(egui::LayerId::background());
        lines = lettering(
            &painter,
            &view,
            &canvas.pair.scenes[0],
            Sides::default(),
            field,
        )
        .into_iter()
        .flatten()
        .collect();
    });
    assert_eq!(lines.len(), 5);
    for (n, (place, size)) in lines.iter().enumerate() {
        assert!(
            *size >= READABLE && field.contains_rect(*place),
            "{place:?}"
        );
        assert!(
            lines[..n]
                .iter()
                .all(|(other, _)| !other.intersects(place.shrink(1.))),
            "{n} covers another line"
        );
    }
}
