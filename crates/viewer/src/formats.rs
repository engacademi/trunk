//! Bounded, read-only property comparisons for engineering and exchange files.
use super::{
    preview::Preview,
    table::{Row, Table},
    theme::{self, Names},
};
use egui;
use std::collections::{BTreeMap, BTreeSet};

pub struct Document {
    pub title: String,
    waves: Vec<Wave>,
    fields: BTreeMap<String, String>,
    size: usize,
    limited: bool,
}
impl Document {
    pub fn value(&self, key: &str) -> Option<&str> {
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
            fields: BTreeMap::new(),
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
}

pub(super) fn inspect(path: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    super::formats_electrical::inspect(path, bytes)
        .or_else(|| super::formats_engineering::inspect(path, bytes))
        .or_else(|| super::formats_common::inspect(path, bytes))
}

/// The facts of two versions beside each other, those that differ first.
pub struct Review {
    sides: [Option<Document>; 2],
    notices: [Option<String>; 2],
    different: Table,
    all: Table,
    show_all: bool,
    selected: Option<usize>,
    traces: Option<super::waves::Traces>,
}
impl Review {
    pub fn new(previews: [Preview; 2]) -> Self {
        let mut notices: [Option<String>; 2] = Default::default();
        let mut present = [true, true];
        let mut iter = previews.into_iter();
        let mut sides: [Option<Document>; 2] =
            std::array::from_fn(|i| match iter.next().unwrap() {
                Preview::Document(doc) => Some(doc),
                Preview::Absent => {
                    present[i] = false;
                    None
                }
                Preview::Note(message) => {
                    notices[i] = Some(message);
                    None
                }
                _ => {
                    notices[i] = Some("This version is another kind of file.".into());
                    None
                }
            });
        let keys: BTreeSet<String> = sides
            .iter()
            .flatten()
            .flat_map(|d| d.fields.keys().cloned())
            .collect();
        let compared = present == [true, true];
        let rows = |only_different: bool| {
            let rows = keys.iter().filter_map(|key| {
                let values = sides
                    .each_ref()
                    .map(|s| s.as_ref().and_then(|d| d.fields.get(key)).cloned());
                if only_different && values[0] == values[1] {
                    return None;
                }
                let (item, what) = key.rsplit_once('/').unwrap_or(("", key));
                let (item, what) = if item.is_empty() {
                    (what, "")
                } else {
                    (item, what)
                };
                Some(Row {
                    item: item.to_owned(),
                    what: what.to_owned(),
                    // A fact that one version lacks is no thing that it lacks.
                    values: values.map(|v| Some(v.unwrap_or_default())),
                    layout: false,
                })
            });
            Table::new(rows.collect())
        };
        let (different, all) = (rows(true), rows(false));
        let traces = super::waves::Traces::new(
            sides.each_mut().map(|s| {
                s.as_mut()
                    .map(|d| std::mem::take(&mut d.waves))
                    .unwrap_or_default()
            }),
            present,
        );
        Self {
            show_all: !compared || different.is_empty(),
            sides,
            notices,
            different,
            all,
            selected: None,
            traces,
        }
    }
    /// The facts are only the first lines of the text.
    pub fn is_only_lines(&self) -> bool {
        let keys = || self.sides.iter().flatten().flat_map(|d| d.fields.keys());
        keys().any(|k| k.starts_with("Line 0001"))
    }
    pub fn has_traces(&self) -> bool {
        self.traces.is_some()
    }
    pub fn says(&self) -> Vec<String> {
        match &self.traces {
            Some(traces) => traces.says(),
            None => self.different.says(),
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, names: &Names, height: f32) {
        let top = ui.next_widget_position().y;
        for (i, message) in self.notices.iter().enumerate() {
            if let Some(message) = message {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 5))
                    .show(ui, |ui| {
                        ui.label(theme::soft(format!("{}: {message}", names.title[i])));
                    });
            }
        }
        let left = height - (ui.next_widget_position().y - top);
        if let Some(traces) = &mut self.traces {
            traces.show(ui, names, left);
            return;
        }
        let (bar, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.), egui::Sense::hover());
        let mut bar = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(egui::vec2(12., 5.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if !self.different.is_empty() && self.different.len() < self.all.len() {
            let words = format!("Different ({})", self.different.len());
            theme::switch(
                &mut bar,
                &mut self.show_all,
                &[(false, words.as_str()), (true, "Everything")],
            );
        }
        let title = self
            .sides
            .iter()
            .flatten()
            .next()
            .map_or("Facts about the file", |d| d.title.as_str());
        let limited = self.sides.iter().flatten().any(|d| d.limited);
        let more = if limited {
            ", only the first of many facts"
        } else {
            ""
        };
        bar.add(egui::Label::new(theme::soft(format!("{title}{more}"))).truncate());
        let table = if self.show_all {
            &mut self.all
        } else {
            &mut self.different
        };
        if let Some(row) = table.show(ui, names, self.selected, left - 42.) {
            self.selected = (self.selected != Some(row)).then_some(row);
        }
    }
}

pub(super) struct Wave {
    pub name: String,
    pub scale: String,
    pub samples: Vec<(u64, char)>,
}
