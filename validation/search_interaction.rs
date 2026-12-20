//! Native keyboard/pointer controls at typical Windows display scales.
use super::{
    branches::{Map, Node},
    theme,
};
use eframe::egui;

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}
#[test]
fn type_filter_tab_select_and_clear_at_windows_scales() {
    for scale in [1., 1.25, 1.5, 2.] {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut map = Map::new(
            ["main", "thermal/coil"]
                .map(|name| Node {
                    id: name.to_owned(),
                    label: name.to_owned(),
                    detail: "Local".into(),
                    parents: vec![],
                    current: name == "main",
                })
                .into_iter()
                .collect(),
        );
        let mut selected = None;
        let mut labels = vec![];
        let mut hint = None;
        let mut frame = |events: Vec<egui::Event>, selected: &mut Option<String>| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(430., 480.),
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    map.show(ui, selected, 240.);
                });
            });
            let mut names = vec![];
            let mut placeholder = None;
            for shape in out.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    let name = text.galley.job.text.clone();
                    if name == "Find a branch" {
                        placeholder = Some(text.pos + egui::vec2(3., 4.));
                    }
                    names.push(name);
                }
            }
            (names, placeholder)
        };
        for _ in 0..2 {
            (labels, hint) = frame(vec![], &mut selected);
        }
        assert!(labels.iter().any(|s| s == "main"));
        let pos = hint.unwrap();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            vec![egui::Event::PointerMoved(pos), click(true)],
            &mut selected,
        );
        frame(vec![click(false)], &mut selected);
        let (names, _) = frame(vec![egui::Event::Text("CoIL".into())], &mut selected);
        assert!(
            names.iter().any(|s| s.starts_with("thermal/coil")),
            "{scale}x {names:?}"
        );
        assert!(!names.iter().any(|s| s == "main"));
        let (names, _) = frame(vec![egui::Event::Text("missing".into())], &mut selected);
        assert!(
            names.iter().any(|s| s == "No matching branches."),
            "{scale}x {names:?}"
        );
        let all = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        frame(vec![key(egui::Key::A, all)], &mut selected);
        frame(
            vec![key(egui::Key::Backspace, Default::default())],
            &mut selected,
        );
        frame(vec![egui::Event::Text("coil".into())], &mut selected);
        frame(vec![key(egui::Key::Tab, Default::default())], &mut selected);
        frame(vec![], &mut selected);
        frame(
            vec![key(egui::Key::Enter, Default::default())],
            &mut selected,
        );
        assert_eq!(
            selected.as_deref(),
            Some("thermal/coil"),
            "{scale}x keyboard selection"
        );
    }
}
