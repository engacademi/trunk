//! Bounded, read-only property comparisons for engineering and exchange files.
use super::{preview::Preview, theme};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Document {
    pub title: String,
    waves: Vec<Wave>,
    plan: Option<super::scene::Scene>,
    fields: BTreeMap<String, String>,
    source: String,
    size: usize,
    limited: bool,
}
impl Document {
    #[cfg(test)]
    pub(super) fn value(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    #[cfg(test)]
    pub(super) fn samples(&self, name: &str) -> Option<&[(u64, char)]> {
        self.waves
            .iter()
            .find(|w| w.name == name)
            .map(|w| w.samples.as_slice())
    }
    pub(super) fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            waves: Vec::new(),
            plan: None,
            fields: BTreeMap::new(),
            source: String::new(),
            size: 0,
            limited: false,
        }
    }
    pub(super) fn field(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        if key.len() > 512 || self.fields.len() >= 2048 || self.size >= 512 * 1024 {
            self.limited = true;
            return;
        }
        let shown: String = value.chars().take(2048).collect();
        self.limited |= shown.len() != value.len();
        self.size += key.len() + shown.len();
        self.fields.insert(key, shown);
    }
    pub(super) fn plan(&mut self, scene: super::scene::Scene) {
        self.plan = Some(scene);
    }
    pub(super) fn waveform(
        &mut self,
        name: impl Into<String>,
        timescale: impl Into<String>,
        samples: Vec<(u64, char)>,
    ) {
        if self.waves.len() >= 8 {
            self.limited = true;
            return;
        }
        let mut samples = samples;
        if samples.len() > 4096 {
            samples.truncate(4096);
            self.limited = true;
        }
        if !samples.is_empty() {
            self.waves.push(Wave {
                name: name.into(),
                scale: timescale.into(),
                samples,
            });
        }
    }
    pub(super) fn excerpt(&mut self, text: &str) {
        self.source = text
            .lines()
            .take(140)
            .map(|line| line.chars().take(220).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        if self.source.len() < text.trim_end().len() {
            self.source.push_str("\n…");
        }
    }
}

pub(super) fn inspect(path: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    super::formats_electrical::inspect(path, bytes)
        .or_else(|| super::formats_engineering::inspect(path, bytes))
        .or_else(|| super::formats_common::inspect(path, bytes))
}

pub(super) struct Review {
    sides: [Option<Document>; 2],
    notices: [Option<String>; 2],
    keys: Vec<String>,
    differences: Vec<String>,
    filtered: bool,
    canvas: Option<super::canvas::Canvas>,
    show_layout: bool,
}
impl Review {
    pub fn new(previews: [Preview; 2]) -> Self {
        let mut notices: [Option<String>; 2] = Default::default();
        let mut iter = previews.into_iter();
        let mut absent = [false; 2];
        let mut sides: [Option<Document>; 2] =
            std::array::from_fn(|i| match iter.next().unwrap() {
                Preview::Document(doc) => Some(doc),
                Preview::Absent => {
                    absent[i] = true;
                    notices[i] = Some("File absent".into());
                    None
                }
                Preview::Note(message) => {
                    notices[i] = Some(message);
                    None
                }
                Preview::Text(text) => {
                    let mut doc = Document::new("Text");
                    doc.excerpt(&text);
                    Some(doc)
                }
                _ => {
                    notices[i] = Some("File format differs at this revision.".into());
                    None
                }
            });
        let keys = sides
            .iter()
            .flatten()
            .flat_map(|d| d.fields.keys().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let differences = keys
            .iter()
            .filter(|k| {
                sides[0].as_ref().and_then(|d| d.fields.get(*k))
                    != sides[1].as_ref().and_then(|d| d.fields.get(*k))
            })
            .cloned()
            .collect::<Vec<_>>();
        let plans = sides
            .each_mut()
            .map(|doc| doc.as_mut().and_then(|d| d.plan.take()));
        let empty = || super::scene::Scene {
            kind: super::scene::Kind::Circuit,
            objects: Default::default(),
        };
        let pair = match plans {
            [Some(a), Some(b)] => Some([a, b]),
            [Some(a), None] if absent[1] => Some([a, empty()]),
            [None, Some(b)] if absent[0] => Some([empty(), b]),
            _ => None,
        };
        let canvas = pair.map(|s| super::canvas::Canvas::new(super::scene::Pair::new(s)));
        Self {
            sides,
            notices,
            keys,
            differences,
            filtered: false,
            show_layout: canvas.is_some(),
            canvas,
        }
    }
    pub(super) fn leave_focus(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.leave_focus();
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, revisions: [(&str, &str); 2], height: f32) {
        let branches = revisions.map(|(name, _)| name);
        if let Some(canvas) = &mut self.canvas {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.show_layout, true, "Board layout");
                        ui.selectable_value(&mut self.show_layout, false, "Properties");
                    })
                });
            if self.show_layout {
                // Keep the board's review tabs and two difference rows above the merge footer.
                canvas.show(ui, revisions, (height - 92.).clamp(105., 480.));
                return;
            }
        }
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(
                        self.sides
                            .iter()
                            .flatten()
                            .next()
                            .map_or("File properties", |d| d.title.as_str()),
                    );
                    ui.selectable_value(&mut self.filtered, false, "All fields");
                    ui.selectable_value(
                        &mut self.filtered,
                        true,
                        format!("Changes  {}", self.differences.len()),
                    );
                });
                for (i, msg) in self.notices.iter().enumerate() {
                    if let Some(msg) = msg {
                        ui.label(format!("{} · {msg}", branches[i]));
                    }
                }
                if self.sides.iter().flatten().any(|doc| doc.limited) {
                    ui.label(
                        "Property preview is limited. Save the revision for the complete file.",
                    );
                }
                if self.sides.iter().flatten().any(|doc| !doc.waves.is_empty()) {
                    wave_panes(ui, &self.sides, branches);
                }
                let keys = if self.filtered {
                    &self.differences
                } else {
                    &self.keys
                };
                ui.separator();
                ui.columns(3, |cols| {
                    for (col, name) in cols.iter_mut().zip(["Field", branches[0], branches[1]]) {
                        col.add(egui::Label::new(egui::RichText::new(name).strong()).truncate())
                            .on_hover_text(name);
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("artifact-fields")
                    .max_height(height)
                    .show_rows(ui, 25., keys.len(), |ui, range| {
                        for index in range {
                            let key = &keys[index];
                            let values = self.sides.each_ref().map(|s| {
                                s.as_ref()
                                    .and_then(|d| d.fields.get(key))
                                    .map(String::as_str)
                            });
                            let changed = values[0] != values[1];
                            ui.columns(3, |columns| {
                                for (i, (col, value)) in columns
                                    .iter_mut()
                                    .zip([
                                        key.as_str(),
                                        values[0].unwrap_or("—"),
                                        values[1].unwrap_or("—"),
                                    ])
                                    .enumerate()
                                {
                                    let mut text = egui::RichText::new(value);
                                    if changed && i == 2 {
                                        text = text.color(egui::Color32::from_rgb(20, 102, 64));
                                    }
                                    col.set_min_height(24.);
                                    col.add(egui::Label::new(text).truncate())
                                        .on_hover_text(value);
                                }
                            });
                        }
                    });
                if self.filtered && keys.is_empty() {
                    ui.colored_label(
                        theme::SECONDARY,
                        "The file bytes differ. No displayed fields changed.",
                    );
                }
                if self.sides.iter().flatten().any(|d| !d.source.is_empty()) {
                    ui.collapsing("Source excerpt", |ui| {
                        ui.columns(2, |cols| {
                            for (i, col) in cols.iter_mut().enumerate() {
                                col.strong(branches[i]);
                                egui::ScrollArea::both()
                                    .id_salt(("artifact-source", i))
                                    .max_height(170.)
                                    .show(col, |ui| {
                                        if let Some(d) = &self.sides[i] {
                                            ui.monospace(&d.source);
                                        }
                                    });
                            }
                        });
                    });
                }
            });
    }
}

struct Wave {
    name: String,
    scale: String,
    samples: Vec<(u64, char)>,
}

fn wave_panes(ui: &mut egui::Ui, sides: &[Option<Document>; 2], branches: [&str; 2]) {
    let ends = sides.each_ref().map(|side| {
        side.as_ref()
            .and_then(|doc| {
                doc.waves
                    .iter()
                    .filter_map(|w| w.samples.last().map(|v| v.0))
                    .max()
            })
            .unwrap_or(0)
    });
    let scale = sides.each_ref().map(|side| {
        side.as_ref()
            .and_then(|d| d.waves.first())
            .map(|w| w.scale.as_str())
    });
    let shared = scale[0].is_some() && scale[0] == scale[1];
    egui::CollapsingHeader::new("Waveforms")
        .id_salt("signal-traces")
        .default_open(true)
        .show(ui, |ui| {
            ui.columns(2, |cols| {
                for (i, column) in cols.iter_mut().enumerate() {
                    let end = if shared {
                        ends[0].max(ends[1])
                    } else {
                        ends[i]
                    };
                    column.strong(branches[i]);
                    let Some(doc) = &sides[i] else {
                        continue;
                    };
                    column.small(format!(
                        "0 – {end} ticks   ·   {}",
                        scale[i].unwrap_or("Unspecified timescale")
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt(("wave-lanes", i))
                        .max_height(155.)
                        .show(column, |ui| {
                            for wave in &doc.waves {
                                ui.add(egui::Label::new(&wave.name).truncate())
                                    .on_hover_text(&wave.name);
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 23.),
                                    egui::Sense::hover(),
                                );
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                let painter = ui.painter_at(rect);
                                painter.rect_filled(
                                    rect,
                                    3,
                                    egui::Color32::from_rgb(239, 245, 237),
                                );
                                let r = rect.shrink(3.);
                                let x = |t: u64| {
                                    r.left() + r.width() * (t as f64 / end.max(1) as f64) as f32
                                };
                                let y = |v: char| match v {
                                    '0' => r.bottom(),
                                    '1' => r.top(),
                                    'z' | 'Z' => r.center().y + 1.,
                                    _ => r.center().y - 1.,
                                };
                                let color = |v: char| match v {
                                    'x' | 'X' => egui::Color32::from_rgb(146, 76, 34),
                                    'z' | 'Z' => egui::Color32::from_rgb(81, 100, 106),
                                    _ if i == 0 => egui::Color32::from_rgb(110, 75, 144),
                                    _ => egui::Color32::from_rgb(27, 113, 76),
                                };
                                for pair in wave.samples.windows(2) {
                                    let [(t, v), (next, w)] = [pair[0], pair[1]];
                                    let join = egui::pos2(x(next), y(v));
                                    painter.line_segment(
                                        [egui::pos2(x(t), y(v)), join],
                                        egui::Stroke::new(1.5_f32, color(v)),
                                    );
                                    painter.line_segment(
                                        [join, egui::pos2(x(next), y(w))],
                                        egui::Stroke::new(1.5_f32, color(w)),
                                    );
                                }
                                if let Some(&(t, v)) = wave.samples.last() {
                                    painter.circle_filled(egui::pos2(x(t), y(v)), 2., color(v));
                                }
                                if let Some(pos) = response.hover_pos() {
                                    let t = (((pos.x - r.left()) / r.width().max(1.)).clamp(0., 1.)
                                        as f64
                                        * end as f64)
                                        .round() as u64;
                                    if let Some(&(last, _)) = wave.samples.last() {
                                        let n =
                                            wave.samples.partition_point(|&(tick, _)| tick <= t);
                                        if let Some((_, v)) = n
                                            .checked_sub(1)
                                            .and_then(|index| wave.samples.get(index))
                                            .filter(|_| t <= last)
                                        {
                                            response.on_hover_text(format!(
                                                "{}   ·   tick {}   ·   {}",
                                                wave.name,
                                                t,
                                                v.to_ascii_uppercase()
                                            ));
                                        }
                                    }
                                }
                            }
                        });
                }
            });
        });
}
