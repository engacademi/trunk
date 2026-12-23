use super::{
    cad::Document,
    canvas::Canvas,
    preview::Preview,
    scene::{Kind, Pair, Scene},
    theme,
};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};

struct Change {
    id: String,
    label: String,
    field: String,
    values: [Option<String>; 2],
}
pub struct Review {
    changes: Vec<Change>,
    notices: Vec<(usize, String)>,
    drawing: Option<Canvas>,
    show_drawing: bool,
    selected: Option<usize>,
}
impl Review {
    pub fn new(sides: [Preview; 2]) -> Self {
        let mut notices = Vec::new();
        let mut malformed = false;
        let mut index = 0;
        let [mut a, mut b] = sides.map(|preview| {
            let side = index;
            index += 1;
            match preview {
                Preview::Cad(mut doc) => {
                    notices.extend(doc.warnings.drain(..).map(|n| (side, n)));
                    doc
                }
                Preview::Absent => Document::default(),
                Preview::Note(reason) => {
                    malformed = true;
                    notices.push((side, reason));
                    Document::default()
                }
                _ => {
                    malformed = true;
                    notices.push((side, "Unrecognized CAD revision.".into()));
                    Document::default()
                }
            }
        });
        let mut changes = Vec::new();
        let mut drawing = None;
        if !malformed {
            let ids: BTreeSet<_> = a.items.keys().chain(b.items.keys()).collect();
            for id in ids {
                let sides = [a.items.get(id), b.items.get(id)];
                let label = &sides[1].or(sides[0]).unwrap().name;
                let keys: BTreeSet<_> = sides
                    .iter()
                    .flatten()
                    .flat_map(|x| x.fields.keys())
                    .collect();
                for field in keys {
                    let values = sides.map(|s| s.and_then(|x| x.fields.get(field)));
                    if values[0] != values[1] {
                        changes.push(Change {
                            id: id.clone(),
                            label: label.clone(),
                            field: field.clone(),
                            values: values.map(|s| s.cloned()),
                        });
                    }
                }
            }
            if a.drawing.is_some() || b.drawing.is_some() {
                let scenes = [a.drawing.take(), b.drawing.take()].map(|s| {
                    s.unwrap_or_else(|| Scene {
                        kind: Kind::Circuit,
                        objects: BTreeMap::new(),
                    })
                });
                drawing = Some(Canvas::new(Pair::new(scenes)));
            }
        }
        Self {
            changes,
            notices,
            drawing,
            show_drawing: false,
            selected: None,
        }
    }

    pub(super) fn leave_focus(&mut self) {
        self.selected = None;
        if let Some(canvas) = &mut self.drawing {
            canvas.leave_focus();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, branches: [(&str, &str); 2], height: f32) {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                for (side, note) in &self.notices {
                    ui.label(format!("{} · {note}", branches[*side].0));
                }
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.show_drawing,
                        false,
                        format!("Changed fields ({})", self.changes.len()),
                    );
                    if self.drawing.is_some() {
                        ui.selectable_value(&mut self.show_drawing, true, "Drawing");
                    }
                });
                if self.show_drawing {
                    if let Some(view) = &mut self.drawing {
                        view.show(ui, branches, (height - 222.).clamp(100., 500.));
                    }
                    return;
                }
                if self.changes.is_empty() {
                    if self.notices.is_empty() {
                        ui.label("No model or drawing field differences.");
                    }
                    return;
                }
                ui.separator();
                let widths =
                    [0.36, 0.31, 0.33].map(|fraction| (ui.available_width() - 25.) * fraction);
                let cols = |ui: &egui::Ui, rect: egui::Rect, fields: [&str; 3], header: bool| {
                    let mut x = rect.left() + 3.;
                    let ink = if header {
                        theme::SECONDARY
                    } else {
                        ui.visuals().text_color()
                    };
                    for (i, field) in fields.iter().enumerate() {
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            (*field).to_owned(),
                            font,
                            ink,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(widths[i] - 4.);
                        let galley = ui.painter().layout_job(job);
                        ui.painter().galley(
                            egui::pos2(x, rect.center().y - galley.size().y / 2.),
                            galley,
                            ink,
                        );
                        x += widths[i] + 8.;
                    }
                };
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 24.),
                    egui::Sense::hover(),
                );
                cols(
                    ui,
                    rect,
                    ["Feature / field", branches[0].0, branches[1].0],
                    true,
                );
                let max_height =
                    (height - if self.selected.is_some() { 190. } else { 86. }).max(60.);
                let list =
                    ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("cad-fields")
                            .max_height(max_height)
                            .show_rows(ui, 23., self.changes.len(), |ui, rows| {
                                for i in rows {
                                    let row = &self.changes[i];
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 23.),
                                        egui::Sense::click(),
                                    );
                                    if response.clicked() {
                                        self.selected = Some(i);
                                    }
                                    if self.selected == Some(i) {
                                        ui.painter().rect_filled(
                                            rect,
                                            3,
                                            ui.visuals().selection.bg_fill,
                                        );
                                    }
                                    cols(
                                        ui,
                                        rect,
                                        [
                                            &format!("{} · {}", row.label, row.field),
                                            row.values[0].as_deref().unwrap_or("—"),
                                            row.values[1].as_deref().unwrap_or("—"),
                                        ],
                                        false,
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            ui.is_enabled(),
                                            format!("{} · {}", row.label, row.field),
                                        )
                                    });
                                    ui.painter().hline(
                                        rect.x_range(),
                                        rect.bottom(),
                                        egui::Stroke::new(0.5_f32, theme::BORDER),
                                    );
                                }
                            });
                    });
                if list.response.clicked() {
                    self.selected = None;
                }
                if let Some(index) = self.selected {
                    let row = &self.changes[index];
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&row.label);
                        ui.label(&row.field);
                        if let Some(canvas) = &mut self.drawing {
                            if let Some(i) = canvas.pair.deltas.iter().position(|d| d.id == row.id)
                            {
                                if ui.button("Locate in drawing").clicked() {
                                    canvas.focus(i);
                                    self.show_drawing = true;
                                }
                            }
                        }
                        if theme::icon_button(ui, theme::Icon::Close, "Clear field selection")
                            .clicked()
                        {
                            self.selected = None;
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("cad-field-values")
                        .max_height(75.)
                        .show(ui, |ui| {
                            for (i, val) in row.values.iter().enumerate() {
                                ui.label(format!(
                                    "{}   {}",
                                    branches[i].0,
                                    val.as_deref().unwrap_or("Absent")
                                ));
                            }
                        });
                }
            });
    }
}
