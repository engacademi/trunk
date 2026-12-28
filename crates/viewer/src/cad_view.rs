//! A CAD design: its drawing, and the steps and dimensions that make its shape.
use super::{
    cad::Document,
    canvas::Canvas,
    preview::Preview,
    scene::{Kind, Pair, Scene},
    table::{Row, Table},
    theme::{self, Names},
};
use egui::{self, vec2, Sense};
use std::collections::{BTreeMap, BTreeSet};

pub struct Review {
    table: Table,
    notices: Vec<(usize, String)>,
    present: [bool; 2],
    drawing: Option<Canvas>,
    show_drawing: bool,
    selected: Option<usize>,
}

impl Review {
    pub fn new(sides: [Preview; 2]) -> Self {
        let mut notices = Vec::new();
        let mut present = [true, true];
        let mut side = 0;
        let mut damaged = false;
        let [mut a, mut b] = sides.map(|preview| {
            let number = side;
            side += 1;
            match preview {
                Preview::Cad(mut doc) => {
                    notices.extend(doc.warnings.drain(..).map(|n| (number, n)));
                    doc
                }
                Preview::Absent => {
                    present[number] = false;
                    Document::default()
                }
                other => {
                    damaged = true;
                    let reason = if let Preview::Note(reason) = other {
                        reason
                    } else {
                        "This version is no CAD design.".into()
                    };
                    notices.push((number, reason));
                    Document::default()
                }
            }
        });
        let mut rows = Vec::new();
        let ids: BTreeSet<_> = a
            .items
            .keys()
            .chain(b.items.keys())
            .filter(|_| !damaged)
            .collect();
        for id in ids {
            // What is in the drawing is compared there.
            if id.starts_with("entity:") {
                continue;
            }
            let sides = [a.items.get(id), b.items.get(id)];
            let item = sides[1]
                .or(sides[0])
                .expect("one of them has it")
                .name
                .clone();
            if let [Some(_), None] | [None, Some(_)] = sides {
                if present == [true, true] {
                    let about = |s: Option<&super::cad::Item>| {
                        s.map(|i| {
                            i.fields
                                .get("type")
                                .or(i.fields.get("Value"))
                                .cloned()
                                .unwrap_or_else(|| "there".into())
                        })
                    };
                    rows.push(Row {
                        item,
                        what: String::new(),
                        values: sides.map(about),
                        layout: false,
                    });
                    continue;
                }
            }
            let keys: BTreeSet<_> = sides
                .iter()
                .flatten()
                .flat_map(|x| x.fields.keys())
                .collect();
            for field in keys {
                let values = sides.map(|s| s.and_then(|x| x.fields.get(field)));
                if values[0] != values[1] {
                    let what = field.replace(['_', '.'], " ");
                    rows.push(Row {
                        item: item.clone(),
                        what,
                        values: values.map(|v| Some(v.cloned().unwrap_or_default())),
                        layout: false,
                    });
                }
            }
        }
        let mut drawing = None;
        if a.drawing.is_some() || b.drawing.is_some() {
            let has = [
                a.drawing.is_some() || present[0],
                b.drawing.is_some() || present[1],
            ];
            let scenes = [a.drawing.take(), b.drawing.take()]
                .map(|s| s.unwrap_or_else(|| Scene::new(Kind::Circuit, BTreeMap::new())));
            drawing = Some(Canvas::of(Pair::new(scenes), has));
        }
        Self {
            table: Table::new(rows),
            notices,
            present,
            show_drawing: drawing.is_some(),
            drawing,
            selected: None,
        }
    }

    pub fn says(&self) -> Vec<String> {
        let mut said = self.table.says();
        said.extend(self.drawing.iter().flat_map(|d| d.pair.says()));
        said
    }

    pub fn leave_focus(&mut self) -> bool {
        let was = self.selected.take().is_some()
            || self.drawing.as_ref().is_some_and(|d| d.selected.is_some());
        if let Some(canvas) = &mut self.drawing {
            canvas.leave_focus();
        }
        was
    }

    pub fn show(&mut self, ui: &mut egui::Ui, names: &Names, height: f32) {
        let top = ui.next_widget_position().y;
        for (side, note) in &self.notices {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 5))
                .show(ui, |ui| {
                    ui.label(theme::soft(format!("{}: {note}", names.title[*side])));
                });
        }
        let steps = !self.table.is_empty() && self.present == [true, true];
        if self.drawing.is_some() && steps {
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
            let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12., 5.))));
            theme::switch(
                &mut bar,
                &mut self.show_drawing,
                &[(true, "Drawing"), (false, "Steps and dimensions")],
            );
        }
        let left = height - (ui.next_widget_position().y - top);
        match &mut self.drawing {
            Some(drawing) if self.show_drawing || !steps => drawing.show(ui, names, left),
            _ if steps => {
                if let Some(row) = self.table.show(ui, names, self.selected, left) {
                    self.selected = (self.selected != Some(row)).then_some(row);
                }
            }
            _ => {
                ui.add_space((left * 0.3).min(80.));
                ui.vertical_centered(|ui| {
                    ui.label(theme::soft(
                        "The steps and dimensions are the same in both.",
                    ))
                });
            }
        }
    }
}
