//! CSV revision tables and chart configuration. Parsing and initial series detection run off the UI thread.
use super::preview::Preview;
use csv::StringRecord;
use eframe::egui::{self, Color32, RichText};

#[path = "sheet_plot.rs"]
mod sheet_plot;
use sheet_plot::{Plot, Style};

const MAX_ROWS: usize = 16_385;
const MAX_COLS: usize = 128;
const MAX_CELLS: usize = 262_144;
const PLOT_ROWS: usize = 4096;
const MAX_SERIES: usize = 4;
const INK: Color32 = Color32::from_rgb(37, 63, 53);
const QUIET: Color32 = Color32::from_rgb(72, 93, 84);
const RULE: Color32 = Color32::from_rgb(200, 214, 206);
const CELL_TINT: [Color32; 2] = [
    Color32::from_rgb(240, 233, 248),
    Color32::from_rgb(228, 243, 228),
];
const BASE: Color32 = Color32::from_rgb(108, 78, 156);
const HEAD: Color32 = Color32::from_rgb(25, 116, 82);

pub(super) struct Table {
    rows: Vec<StringRecord>,
    width: usize,
    total_rows: usize,
    total_cols: usize,
    omitted_numeric_pairs: bool,
}

#[cfg(test)]
impl Table {
    pub(super) fn row_count(&self) -> usize {
        self.total_rows
    }
}

fn number(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Table, String> {
    parse_delimited(bytes, b',')
}

pub(super) fn parse_delimited(bytes: &[u8], delimiter: u8) -> Result<Table, String> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes);
    let mut table = Table {
        rows: Vec::new(),
        width: 0,
        total_rows: 0,
        total_cols: 0,
        omitted_numeric_pairs: true,
    };
    let mut cells = 0;
    for item in reader.records() {
        let record = item.map_err(|e| format!("Could not read CSV: {e}"))?;
        table.total_cols = table.total_cols.max(record.len());
        let len = record.len().min(MAX_COLS);
        if table.rows.len() == table.total_rows
            && table.rows.len() < MAX_ROWS
            && cells + len <= MAX_CELLS
        {
            cells += len;
            table.width = table.width.max(len);
            table.rows.push(if len == record.len() {
                record
            } else {
                record.iter().take(len).collect()
            });
        } else if table.omitted_numeric_pairs {
            table.omitted_numeric_pairs =
                record.len() == 2 && record.iter().all(|v| number(v).is_some());
        }
        table.total_rows += 1;
    }
    Ok(table)
}

fn column_name(mut index: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (index % 26) as u8) as char);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    chars.iter().rev().collect()
}

struct Sheet {
    table: Table,
    header: bool,
    numeric: Vec<bool>,
    x: Option<usize>,
    y: Vec<usize>,
    plot: Plot,
    selected: Option<(usize, usize)>,
}

impl Sheet {
    fn new(table: Table) -> Self {
        let header = table
            .rows
            .first()
            .is_some_and(|r| r.iter().all(|v| number(v).is_none()));
        let mut sheet = Self {
            table,
            header,
            numeric: vec![],
            x: None,
            y: vec![],
            plot: Plot::default(),
            selected: None,
        };
        sheet.configure();
        sheet
    }

    fn configure(&mut self) {
        self.numeric = vec![false; self.table.width];
        for row in self.table.rows.iter().skip(usize::from(self.header)) {
            for (entry, value) in self.numeric.iter_mut().zip(row.iter()) {
                if !*entry && number(value).is_some() {
                    *entry = true;
                }
            }
        }
        self.x = (self.table.width > 1
            && (!self.numeric[0] || self.numeric[1..].iter().any(|n| *n)))
        .then_some(0);
        self.y = self
            .numeric
            .iter()
            .enumerate()
            .find(|(i, n)| **n && Some(*i) != self.x)
            .map(|(i, _)| i)
            .into_iter()
            .collect();
        self.replot();
    }
    fn replot(&mut self) {
        self.plot = Plot::build(self);
    }
    fn label(&self, column: usize) -> String {
        self.table
            .rows
            .first()
            .and_then(|r| r.get(column))
            .filter(|s| self.header && !s.trim().is_empty())
            .map(|s| s.chars().take(70).collect())
            .unwrap_or_else(|| column_name(column))
    }
    fn simple(&self) -> bool {
        self.table.omitted_numeric_pairs
            && self.table.width == 2
            && self.table.total_cols == 2
            && self.data().len() >= 2
            && self
                .data()
                .iter()
                .all(|r| r.len() == 2 && r.iter().all(|v| number(v).is_some()))
    }
    fn data(&self) -> &[StringRecord] {
        &self.table.rows[usize::from(self.header).min(self.table.rows.len())..]
    }
    fn footer(&self) -> String {
        let header = usize::from(self.header);
        let total = self.table.total_rows.saturating_sub(header);
        let rows = if self.data().len() < total {
            format!("{} of {total} rows", self.data().len())
        } else {
            format!("{total} rows")
        };
        let cols = if self.table.width < self.table.total_cols {
            format!("{} of {} columns", self.table.width, self.table.total_cols)
        } else {
            format!("{} columns", self.table.width)
        };
        format!("{rows}  ·  {cols}")
    }
}

enum Side {
    Data(Box<Sheet>),
    Absent,
    Note(String),
}
impl Side {
    fn sheet(&self) -> Option<&Sheet> {
        match self {
            Self::Data(s) => Some(s),
            Self::Note(_) | Self::Absent => None,
        }
    }
}
pub(super) struct Workbook {
    sides: [Side; 2],
    pub(super) graph: bool,
    style: Style,
}

impl Workbook {
    pub(super) fn new(previews: [Preview; 2]) -> Self {
        let sides = previews.map(|p| match p {
            Preview::Sheet(t) => Side::Data(Box::new(Sheet::new(t))),
            Preview::Absent => Side::Absent,
            Preview::Text(s) | Preview::Note(s) => Side::Note(s),
            _ => Side::Note("CSV preview unavailable".into()),
        });
        let mut tables = sides.iter().filter_map(Side::sheet).peekable();
        let graph = tables.peek().is_some() && tables.all(Sheet::simple);
        Self {
            sides,
            graph,
            style: Style::Line,
        }
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, branches: [(&str, &str); 2], height: f32) {
        let bottom = ui.next_widget_position().y + height - 3.;
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.graph, false, "Sheets");
                    ui.selectable_value(&mut self.graph, true, "Chart");
                    if !self.graph {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small("Changed cells");
                            let (swatch, _) =
                                ui.allocate_exact_size(egui::vec2(20., 11.), egui::Sense::hover());
                            let mut a = swatch;
                            a.max.x = a.center().x;
                            let mut b = swatch;
                            b.min.x = b.center().x;
                            ui.painter().rect_filled(a, 2., CELL_TINT[0]);
                            ui.painter().rect_filled(b, 2., CELL_TINT[1]);
                            ui.painter().rect_stroke(
                                swatch,
                                2.,
                                egui::Stroke::new(1.0_f32, RULE),
                                egui::StrokeKind::Inside,
                            );
                        });
                    } else {
                        ui.separator();
                        egui::ComboBox::from_id_salt("csv-chart-kind")
                            .selected_text(self.style.name())
                            .width(94.)
                            .show_ui(ui, |ui| {
                                for style in [Style::Line, Style::Scatter, Style::Bar] {
                                    ui.selectable_value(&mut self.style, style, style.name());
                                }
                            });
                    }
                });
            });
        let shared = match (&self.sides[0], &self.sides[1]) {
            (Side::Data(a), Side::Data(b)) if a.plot.compatible(&b.plot) => {
                Some(a.plot.bounds.join(b.plot.bounds))
            }
            _ => None,
        };
        ui.columns(2, |cols| {
            for (index, ((branch, id), ui)) in branches.into_iter().zip(cols).enumerate() {
                ui.push_id(("csv-side", index), |ui| {
                    let color = [BASE, HEAD][index];
                    let width = ui.available_width();
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(230, 238, 232))
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_min_width((width - 20.).max(1.));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(branch).strong().color(color))
                                        .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.small(id.get(..8).unwrap_or(id));
                                    },
                                );
                            });
                        });
                    let [left, right] = &mut self.sides;
                    let (side, other) = if index == 0 {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    match side {
                        Side::Absent | Side::Note(_) => {
                            ui.add_space(10.);
                            let message = if let Side::Note(s) = side {
                                s.as_str()
                            } else {
                                "File absent at this revision"
                            };
                            ui.weak(message);
                        }
                        Side::Data(sheet) => {
                            if self.graph {
                                let changed = egui::Frame::NONE
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .show(ui, |ui| chart_controls(ui, sheet))
                                    .inner;
                                if changed {
                                    sheet.replot();
                                    ui.ctx().request_repaint();
                                }
                                let range = if changed { None } else { shared };
                                sheet.plot.draw(ui, self.style, range, color, bottom);
                            } else {
                                grid(
                                    ui,
                                    sheet,
                                    other.sheet(),
                                    matches!(other, Side::Absent),
                                    CELL_TINT[index],
                                    bottom,
                                );
                            }
                            ui.separator();
                            egui::Frame::NONE
                                .inner_margin(egui::Margin::symmetric(8, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(sheet.footer()).small().color(QUIET));
                                });
                        }
                    }
                });
            }
        });
    }
}

fn chart_controls(ui: &mut egui::Ui, s: &mut Sheet) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.small("X");
        egui::ComboBox::from_id_salt("axis-x")
            .truncate()
            .width((ui.available_width() * 0.39).clamp(62., 135.))
            .selected_text(
                s.x.map(|i| s.label(i))
                    .unwrap_or_else(|| "Row number".into()),
            )
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut s.x, None, "Row number").changed();
                for i in 0..s.table.width {
                    let label = format!("{} · {}", column_name(i), s.label(i));
                    changed |= ui.selectable_value(&mut s.x, Some(i), label).changed();
                }
            });
        ui.small("Y");
        let summary = match s.y.as_slice() {
            [] => "Select series".into(),
            [i] => s.label(*i),
            rest => format!("{} series", rest.len()),
        };
        egui::ComboBox::from_id_salt("axis-y")
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width((ui.available_width() - 12.).clamp(62., 135.))
            .selected_text(summary)
            .show_ui(ui, |ui| {
                for (i, _) in s.numeric.iter().enumerate().filter(|(_, n)| **n) {
                    let mut on = s.y.contains(&i);
                    let active = on || s.y.len() < MAX_SERIES;
                    let label = format!("{} · {}", column_name(i), s.label(i));
                    if ui
                        .add_enabled(active, egui::Checkbox::new(&mut on, label))
                        .changed()
                    {
                        if on {
                            s.y.push(i);
                        } else {
                            s.y.retain(|v| *v != i);
                        }
                        changed = true;
                    }
                }
                if !s.numeric.iter().any(|b| *b) {
                    ui.weak("No numeric columns");
                }
            });
    });
    changed
}

fn matched_columns(sheet: &Sheet, other: &Sheet) -> Vec<Option<usize>> {
    if !sheet.header || !other.header {
        return (0..sheet.table.width)
            .map(|col| (col < other.table.width).then_some(col))
            .collect();
    }
    use std::collections::{HashMap, VecDeque};
    let mut by_name: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for col in 0..other.table.width {
        let name = other.table.rows[0].get(col).unwrap_or("");
        by_name.entry(name).or_default().push_back(col);
    }
    (0..sheet.table.width)
        .map(|col| {
            let name = sheet.table.rows[0].get(col).unwrap_or("");
            by_name.get_mut(name).and_then(VecDeque::pop_front)
        })
        .collect()
}

fn cell_changed(other: &Sheet, row: usize, mapped_col: Option<usize>, entry: Option<&str>) -> bool {
    let Some(record) = other.data().get(row) else {
        // A source record may exist beyond the preview cap.
        return row
            >= other
                .table
                .total_rows
                .saturating_sub(usize::from(other.header));
    };
    match mapped_col {
        Some(i) => record.get(i) != entry,
        None => other.table.width == other.table.total_cols,
    }
}

fn grid(
    ui: &mut egui::Ui,
    s: &mut Sheet,
    other: Option<&Sheet>,
    absent: bool,
    tint: Color32,
    bottom: f32,
) {
    const ROW: f32 = 25.;
    const GUTTER: f32 = 40.;
    if egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| ui.checkbox(&mut s.header, "First row is header"))
        .inner
        .changed()
    {
        if s.table.rows.is_empty() {
            s.header = false;
        }
        s.selected = None;
        s.configure();
    }
    let col_width = ((ui.available_width() - GUTTER) / s.table.width.max(1) as f32).max(104.);
    let width = GUTTER + s.table.width as f32 * col_width;
    let columns = other.map(|o| matched_columns(s, o));
    let mut selection = s.selected;
    egui::ScrollArea::horizontal()
        .id_salt("sheet-horizontal")
        .show(ui, |ui| {
            ui.set_width(width);
            let (header, _) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::hover());
            ui.spacing_mut().item_spacing.y = 0.;
            let paint = ui.painter_at(header);
            paint.rect_filled(header, 0, Color32::from_rgb(224, 234, 228));
            for col in 0..s.table.width {
                let cell = cell_rect(header, GUTTER + col as f32 * col_width, col_width);
                if !ui.is_rect_visible(cell) {
                    continue;
                }
                let name = if s.header {
                    format!("{}  {}", column_name(col), s.label(col))
                } else {
                    column_name(col)
                };
                cell_text(ui, cell, &name, true);
            }
            egui::ScrollArea::vertical()
                .id_salt("sheet-vertical")
                .max_height(
                    (bottom
                        - ui.next_widget_position().y
                        - if selection.is_some() { 72. } else { 39. })
                    .max(50.),
                )
                .auto_shrink([false, true])
                .show_rows(ui, ROW, s.data().len(), |ui, range| {
                    for row in range {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::click());
                        let p = ui.painter_at(rect);
                        let shade = if row % 2 == 0 {
                            Color32::from_rgb(253, 254, 251)
                        } else {
                            Color32::from_rgb(245, 249, 244)
                        };
                        p.rect_filled(rect, 0, shade);
                        let gutter = cell_rect(rect, 0., GUTTER);
                        p.rect_filled(gutter, 0, Color32::from_rgb(234, 241, 234));
                        cell_text(
                            ui,
                            gutter,
                            &(row + 1 + usize::from(s.header)).to_string(),
                            true,
                        );
                        for col in 0..s.table.width {
                            let cell = cell_rect(rect, GUTTER + col as f32 * col_width, col_width);
                            if !ui.is_rect_visible(cell) {
                                continue;
                            }
                            if response.clicked()
                                && response
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| cell.contains(pos))
                            {
                                selection = Some((row, col));
                            }
                            let entry = s.data()[row].get(col);
                            let changed = absent
                                || other.zip(columns.as_ref()).is_some_and(|(other, columns)| {
                                    cell_changed(other, row, columns[col], entry)
                                });
                            if changed {
                                p.rect_filled(cell, 0, tint);
                            }
                            if selection == Some((row, col)) {
                                p.rect_filled(cell, 0, Color32::from_rgb(208, 233, 220));
                            }
                            let value = entry.unwrap_or("");
                            cell_text(ui, cell, value, false);
                        }
                    }
                });
        });
    s.selected = selection;
    if let Some((row, col)) = selection {
        if let Some(value) = s.data().get(row).and_then(|r| r.get(col)) {
            ui.horizontal(|ui| {
                ui.strong(format!(
                    "{}{}",
                    column_name(col),
                    row + 1 + usize::from(s.header)
                ));
                ui.add(egui::Label::new(value.chars().take(240).collect::<String>()).truncate())
                    .on_hover_text(value.chars().take(2048).collect::<String>());
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(value.to_owned());
                }
            });
        }
    }
}

fn cell_rect(row: egui::Rect, start: f32, width: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        row.min + egui::vec2(start, 0.),
        egui::vec2(width, row.height()),
    )
}

fn cell_text(ui: &egui::Ui, rect: egui::Rect, value: &str, header: bool) {
    let p = ui.painter_at(rect);
    p.line_segment(
        [rect.right_top(), rect.right_bottom()],
        egui::Stroke::new(1.0_f32, RULE),
    );
    p.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0_f32, RULE),
    );
    let label: String = value
        .chars()
        .take(100)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    p.with_clip_rect(rect.shrink(3.).intersect(ui.clip_rect()))
        .text(
            rect.left_center() + egui::vec2(5., 0.),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.),
            if header { QUIET } else { INK },
        );
}

#[cfg(test)]
#[path = "../../../validation/sheet_checks.rs"]
mod checks;
