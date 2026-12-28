//! Tables of values: the curves of both versions on one pair of axes, what differs in numbers, and the rows themselves.
use super::{
    preview::Preview,
    table::{Row, Table as Differences},
    text::Comparison,
    theme::{self, Icon, Names, Version},
};
use csv::StringRecord;
use egui::{self, pos2, vec2, Color32, Rect, Sense, Ui};

#[path = "sheet_plot.rs"]
mod sheet_plot;
pub(super) use sheet_plot::{numeral, ticks};
use sheet_plot::{Curve, Plot};

const MAX_ROWS: usize = 100_000;
const MAX_COLS: usize = 128;
const MAX_CELLS: usize = 1_000_000;
/// More curves than this on one pair of axes cannot be told apart.
const MAX_SERIES: usize = 4;

pub struct Table {
    rows: Vec<StringRecord>,
    width: usize,
    total_rows: usize,
}

impl Table {
    pub fn row_count(&self) -> usize {
        self.total_rows
    }
}

fn number(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Table, String> {
    // Spreadsheets in many countries write semicolons, because the comma is their decimal point.
    let first = bytes.split(|&b| b == b'\n').next().unwrap_or(bytes);
    let count = |sign: u8| first.iter().filter(|&&b| b == sign).count();
    parse_delimited(
        bytes,
        if count(b';') > count(b',') {
            b';'
        } else {
            b','
        },
    )
}

pub(super) fn parse_delimited(bytes: &[u8], delimiter: u8) -> Result<Table, String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes);
    let mut table = Table {
        rows: Vec::new(),
        width: 0,
        total_rows: 0,
    };
    let mut cells = 0;
    for item in reader.records() {
        let record = item
            .map_err(|_| "This table is not text in UTF-8. Export it again as CSV with UTF-8.")?;
        let len = record.len().min(MAX_COLS);
        if table.rows.len() < MAX_ROWS && cells + len <= MAX_CELLS {
            cells += len;
            table.width = table.width.max(len);
            table.rows.push(if len == record.len() {
                record
            } else {
                record.iter().take(len).collect()
            });
        }
        table.total_rows += 1;
    }
    Ok(table)
}

struct Sheet {
    table: Table,
    header: bool,
    /// Columns in which most values are numbers.
    numeric: Vec<bool>,
}

impl Sheet {
    fn new(table: Table) -> Self {
        let header = table
            .rows
            .first()
            .is_some_and(|r| r.iter().all(|v| number(v).is_none()));
        let mut counts = vec![(0_usize, 0_usize); table.width];
        for row in table.rows.iter().skip(usize::from(header)) {
            for (count, value) in counts
                .iter_mut()
                .zip(row.iter())
                .filter(|(_, v)| !v.trim().is_empty())
            {
                count.0 += usize::from(number(value).is_some());
                count.1 += 1;
            }
        }
        Self {
            numeric: counts
                .into_iter()
                .map(|(numbers, all)| numbers > 0 && numbers * 2 > all)
                .collect(),
            table,
            header,
        }
    }
    fn data(&self) -> &[StringRecord] {
        &self.table.rows[usize::from(self.header).min(self.table.rows.len())..]
    }
    fn label(&self, column: usize) -> String {
        let named = self
            .table
            .rows
            .first()
            .filter(|_| self.header)
            .and_then(|r| r.get(column))
            .map(str::trim);
        match named.filter(|name| !name.is_empty()) {
            Some(name) => name.chars().take(70).collect(),
            None => format!("Column {}", column + 1),
        }
    }
    fn labels(&self) -> Vec<String> {
        (0..self.table.width).map(|n| self.label(n)).collect()
    }
    fn column(&self, label: &str) -> Option<usize> {
        (0..self.table.width).find(|&n| self.label(n) == label)
    }
    fn values(&self, column: usize) -> Vec<Option<f64>> {
        self.data()
            .iter()
            .map(|r| r.get(column).and_then(number))
            .collect()
    }
    /// The rows as lines with their columns below each other.
    fn lines(&self) -> String {
        const WIDEST: usize = 34;
        let mut widths = vec![0; self.table.width];
        let cell = |text: &str| -> String {
            let text: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            if text.chars().count() > WIDEST {
                text.chars().take(WIDEST - 1).chain(['…']).collect()
            } else {
                text
            }
        };
        for row in &self.table.rows {
            for (width, value) in widths.iter_mut().zip(row.iter()) {
                *width = (*width).max(cell(value).chars().count());
            }
        }
        let mut lines = String::new();
        for (n, row) in self.table.rows.iter().enumerate() {
            let mut line = String::new();
            for (column, value) in row.iter().enumerate() {
                let value = cell(value);
                let space = " ".repeat(widths[column] - value.chars().count());
                let right = self.numeric[column] && !(self.header && n == 0)
                    || self.header && n == 0 && self.numeric[column];
                line += &if right {
                    format!("{space}{value}   ")
                } else {
                    format!("{value}{space}   ")
                };
            }
            lines += line.trim_end();
            lines.push('\n');
        }
        lines
    }
}

pub struct Workbook {
    sides: [Option<Sheet>; 2],
    lines: Comparison,
    differences: Differences,
    selected: Option<usize>,
    pub graph: bool,
    /// The column along the bottom. None counts the rows.
    x: Option<String>,
    y: Vec<String>,
    plot: Plot,
}

impl Workbook {
    pub fn new(previews: [Preview; 2]) -> Self {
        let sides = previews.map(|p| match p {
            Preview::Sheet(table) => Some(Sheet::new(table)),
            _ => None,
        });
        let lines = match &sides {
            [Some(a), Some(b)] => Comparison::new(&a.lines(), &b.lines()),
            [Some(only), None] | [None, Some(only)] => Comparison::alone(&only.lines()),
            _ => Comparison::alone(""),
        };
        let first = sides[1].as_ref().or(sides[0].as_ref());
        let (mut x, mut y) = (None, Vec::new());
        if let Some(sheet) = first {
            let numeric: Vec<usize> = (0..sheet.table.width)
                .filter(|&n| sheet.numeric[n])
                .collect();
            // Something that only grows, such as time or frequency, belongs along the bottom.
            let grows = |n: usize| {
                let values: Vec<f64> = sheet.values(n).into_iter().flatten().collect();
                values.len() > 2 && values.windows(2).all(|w| w[1] >= w[0])
            };
            if numeric.first() == Some(&0) && numeric.len() > 1 && grows(0) {
                x = Some(sheet.label(0));
            }
            y = numeric
                .iter()
                .map(|&n| sheet.label(n))
                .filter(|l| Some(l) != x.as_ref())
                .take(1)
                .collect();
        }
        let differences = match &sides {
            [Some(a), Some(b)] => Differences::new(differ(a, b, x.as_deref())),
            _ => Differences::new(Vec::new()),
        };
        let rows = sides
            .iter()
            .flatten()
            .map(|s| s.data().len())
            .max()
            .unwrap_or(0);
        let mut book = Self {
            graph: x.is_some() && !y.is_empty() && rows > 2,
            sides,
            lines,
            differences,
            selected: None,
            x,
            y,
            plot: Plot::default(),
        };
        book.replot();
        book
    }

    /// What changed about the rows. Of a long table with curves, what changed about them comes first.
    pub fn says(&self) -> Vec<String> {
        let mut said = if self.graph {
            self.differences.says()
        } else {
            Vec::new()
        };
        said.extend(self.lines.says("row"));
        said
    }

    fn replot(&mut self) {
        let mut curves = Vec::new();
        for (series, label) in self.y.iter().enumerate() {
            for (side, sheet) in self.sides.iter().enumerate() {
                let Some(sheet) = sheet else { continue };
                let Some(column) = sheet.column(label) else {
                    continue;
                };
                let ys = sheet.values(column);
                let xs = match self.x.as_ref().and_then(|x| sheet.column(x)) {
                    Some(column) => sheet.values(column),
                    None => (0..ys.len()).map(|n| Some((n + 1) as f64)).collect(),
                };
                let points = xs
                    .into_iter()
                    .zip(ys)
                    .map(|(x, y)| Some([x?, y?]))
                    .collect();
                curves.push(Curve {
                    side,
                    series,
                    points,
                });
            }
        }
        self.plot = Plot::new(
            curves,
            self.x.clone().unwrap_or_else(|| "Row".into()),
            self.y.clone(),
        );
    }

    pub fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        let numeric: Vec<String> = {
            let mut found: Vec<String> = Vec::new();
            for sheet in self.sides.iter().flatten() {
                found.extend(
                    (0..sheet.table.width)
                        .filter(|&n| sheet.numeric[n])
                        .map(|n| sheet.label(n)),
                );
            }
            let mut seen = std::collections::BTreeSet::new();
            found.retain(|l| seen.insert(l.clone()));
            found
        };
        let mut left = height;
        if !numeric.is_empty() {
            left -= 44.;
            self.tools(ui, &numeric);
        }
        if !self.graph || numeric.is_empty() {
            self.lines.show(ui, names.title, left);
            return;
        }
        let compared = self.sides.iter().all(Option::is_some);
        let list = if compared {
            self.differences.height(left * 0.4)
        } else {
            0.
        };
        let (area, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), (left - list).max(90.)),
            Sense::hover(),
        );
        self.plot.show(ui, area, names, compared);
        if compared {
            let (place, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), list), Sense::hover());
            let mut below = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("list"));
            if let Some(row) = self
                .differences
                .show(&mut below, names, self.selected, list)
            {
                self.selected = (self.selected != Some(row)).then_some(row);
            }
        }
    }

    fn tools(&mut self, ui: &mut Ui, numeric: &[String]) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(12., 6.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui.spacing_mut().item_spacing.x = 8.;
        theme::switch(
            &mut ui,
            &mut self.graph,
            &[(true, "Curves"), (false, "Rows")],
        );
        if !self.graph {
            return;
        }
        let mut changed = false;
        let across = self.x.clone().unwrap_or_else(|| "Row".into());
        let shown = match self.y.as_slice() {
            [] => "Nothing".to_owned(),
            [one] => one.clone(),
            many => format!("{} columns", many.len()),
        };
        let room = ((bar.width() - 330.) / 2.).clamp(70., 200.);
        ui.label(theme::soft("Up"));
        egui::ComboBox::from_id_salt("up")
            .selected_text(shown)
            .width(room)
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(&mut ui, |ui| {
                for label in numeric.iter().filter(|l| Some(*l) != self.x.as_ref()) {
                    let mut on = self.y.contains(label);
                    if ui
                        .add_enabled(
                            on || self.y.len() < MAX_SERIES,
                            egui::Checkbox::new(&mut on, label),
                        )
                        .changed()
                    {
                        self.y.retain(|l| l != label);
                        if on {
                            self.y.push(label.clone());
                        }
                        changed = true;
                    }
                }
            });
        ui.label(theme::soft("across"));
        egui::ComboBox::from_id_salt("across")
            .selected_text(across)
            .width(room)
            .truncate()
            .show_ui(&mut ui, |ui| {
                changed |= ui.selectable_value(&mut self.x, None, "Row").changed();
                for label in numeric {
                    changed |= ui
                        .selectable_value(&mut self.x, Some(label.clone()), label)
                        .changed();
                }
            });
        if changed {
            self.y.retain(|l| Some(l) != self.x.as_ref());
            self.replot();
        }
        if theme::quiet_icon(&mut ui, Icon::Fit, "Show the whole curve").clicked() {
            self.plot.fit();
        }
    }
}

/// What differs between the columns of two tables, in numbers.
fn differ(a: &Sheet, b: &Sheet, x: Option<&str>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut add = |item: &str, what: String, values: [String; 2]| {
        rows.push(Row {
            item: item.into(),
            what,
            values: values.map(Some),
            layout: false,
        });
    };
    if a.data().len() != b.data().len() {
        add(
            "Table",
            "Rows".into(),
            [a, b].map(|s| s.data().len().to_string()),
        );
    }
    let across = x.and_then(|x| Some((x, a.values(a.column(x)?), b.values(b.column(x)?))));
    for label in a.labels() {
        let (Some(one), Some(two)) = (a.column(&label), b.column(&label)) else {
            continue;
        };
        if !a.numeric[one] || !b.numeric[two] || Some(label.as_str()) == x {
            continue;
        }
        let (left, right) = (a.values(one), b.values(two));
        if left == right {
            continue;
        }
        let place = |n: usize| match &across {
            Some((x, xs, _)) => format!(
                "at {x} {}",
                xs.get(n).copied().flatten().map_or("?".into(), numeral)
            ),
            None => format!("in row {}", n + 1),
        };
        // Row by row when both have the same rows, and at the same place on the curve when not.
        let beside = |n: usize| match &across {
            Some((_, xs, others)) if xs != others => {
                between(others, &right, xs.get(n).copied().flatten()?)
            }
            _ => right.get(n).copied().flatten(),
        };
        let most = left
            .iter()
            .enumerate()
            .filter_map(|(n, l)| Some((n, (*l)?, beside(n)?)))
            .max_by(|p, q| (p.1 - p.2).abs().total_cmp(&(q.1 - q.2).abs()));
        if let Some((n, l, r)) = most.filter(|(_, l, r)| l != r) {
            add(
                &label,
                format!("Furthest apart {}", place(n)),
                [numeral(l), numeral(r)],
            );
        }
        let of = |values: &[Option<f64>], pick: fn(f64, f64) -> f64| {
            values.iter().flatten().copied().reduce(pick)
        };
        for (what, pick) in [
            ("Highest", f64::max as fn(f64, f64) -> f64),
            ("Lowest", f64::min),
            ("Last", |_, last| last),
        ] {
            if let (Some(l), Some(r)) = (of(&left, pick), of(&right, pick)) {
                if l != r {
                    add(&label, what.into(), [numeral(l), numeral(r)]);
                }
            }
        }
    }
    for (have, lack, left) in [(a, b, true), (b, a, false)] {
        for label in have
            .labels()
            .into_iter()
            .filter(|l| lack.column(l).is_none())
        {
            let there = Some(format!("{} values", have.data().len()));
            rows.push(Row {
                item: label,
                what: "Column".into(),
                values: if left { [there, None] } else { [None, there] },
                layout: false,
            });
        }
    }
    rows
}

/// The value of a curve at a place between its points. None outside of it, and when it does not run one way.
fn between(xs: &[Option<f64>], ys: &[Option<f64>], x: f64) -> Option<f64> {
    let after = xs.iter().position(|v| v.is_some_and(|v| v >= x))?;
    let (x1, y1) = (xs[after]?, (*ys.get(after)?)?);
    if x1 == x || after == 0 {
        return (x1 == x).then_some(y1);
    }
    let (x0, y0) = (xs[after - 1]?, (*ys.get(after - 1)?)?);
    (x1 > x0).then(|| y0 + (y1 - y0) * (x - x0) / (x1 - x0))
}

/// The color of a curve. One quantity has the colors of the two versions, several have colors of their own.
fn color(series: usize, side: usize, single: bool, compared: bool) -> Color32 {
    if single {
        return if compared {
            [Version::Left, Version::Right][side].line()
        } else {
            theme::GREEN
        };
    }
    [
        Color32::from_rgb(4, 116, 81),
        Color32::from_rgb(46, 103, 163),
        Color32::from_rgb(168, 92, 32),
        Color32::from_rgb(128, 72, 151),
    ][series % 4]
}

/// Names above the curves, with the kind of line each version has.
fn legend(ui: &Ui, area: Rect, names: &Names, series: &[String], compared: bool) {
    let mut left = area.left();
    let y = area.top() + 12.;
    let mut item = |text: &str, color: Color32, dashed: bool| {
        let line = [pos2(left, y), pos2(left + 20., y)];
        if dashed {
            ui.painter().extend(egui::Shape::dashed_line(
                &line,
                egui::Stroke::new(2.0_f32, color),
                4.,
                3.,
            ));
        } else {
            ui.painter()
                .line_segment(line, egui::Stroke::new(2.0_f32, color));
        }
        let shown = theme::line(
            ui,
            pos2(left + 26., y),
            170.,
            text,
            theme::plain(12.5),
            theme::INK,
        );
        left = shown.right() + 18.;
    };
    if series.len() == 1 && compared {
        for (side, name) in names.title.iter().enumerate() {
            item(name, color(0, side, true, true), false);
        }
        return;
    }
    for (n, name) in series.iter().enumerate() {
        item(name, color(n, 1, series.len() == 1, compared), false);
    }
    if compared {
        item(
            &format!("dashed: {}", names.title[0]),
            theme::SECONDARY,
            true,
        );
    }
}

#[cfg(test)]
#[path = "../../../validation/sheet_checks.rs"]
mod checks;
