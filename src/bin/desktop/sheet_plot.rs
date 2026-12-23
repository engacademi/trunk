use super::{number, Sheet, INK, PLOT_ROWS, QUIET, RULE};
use eframe::egui::{self, Color32, Pos2, Stroke};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Style {
    Line,
    Scatter,
    Bar,
}
impl Style {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Scatter => "Scatter",
            Self::Bar => "Column",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    x: [f64; 2],
    y: [f64; 2],
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            x: [f64::INFINITY, f64::NEG_INFINITY],
            y: [f64::INFINITY, f64::NEG_INFINITY],
        }
    }
}
impl Bounds {
    pub(super) fn join(self, other: Self) -> Self {
        Self {
            x: [self.x[0].min(other.x[0]), self.x[1].max(other.x[1])],
            y: [self.y[0].min(other.y[0]), self.y[1].max(other.y[1])],
        }
    }
    fn include(&mut self, [x, y]: [f64; 2]) {
        self.x = [self.x[0].min(x), self.x[1].max(x)];
        self.y = [self.y[0].min(y), self.y[1].max(y)];
    }
}

struct Series {
    name: String,
    points: Vec<Option<[f64; 2]>>,
}
#[derive(Default)]
pub(super) struct Plot {
    x_name: String,
    categories: Option<Vec<String>>,
    series: Vec<Series>,
    rows: usize,
    pub(super) bounds: Bounds,
}
impl Plot {
    pub(super) fn build(sheet: &Sheet) -> Self {
        let rows = sheet.data();
        let mut plot = Self {
            x_name: sheet
                .x
                .map(|i| sheet.label(i))
                .unwrap_or_else(|| "Row number".into()),
            rows: rows.len(),
            series: sheet
                .y
                .iter()
                .map(|i| Series {
                    name: sheet.label(*i),
                    points: Vec::with_capacity(rows.len().min(PLOT_ROWS)),
                })
                .collect(),
            ..Self::default()
        };
        if let Some(i) = sheet.x.filter(|i| !sheet.numeric[*i]) {
            plot.categories = Some(
                rows.iter()
                    .take(PLOT_ROWS)
                    .map(|r| r.get(i).unwrap_or("").to_owned())
                    .collect(),
            );
        }
        for (ri, row) in rows.iter().take(PLOT_ROWS).enumerate() {
            let ordinal = (ri + 1) as f64;
            let x = match sheet.x {
                None => Some(ordinal),
                Some(i) if plot.categories.is_some() => row
                    .get(i)
                    .filter(|entry| !entry.trim().is_empty())
                    .map(|_| ordinal),
                Some(i) => row.get(i).and_then(number),
            };
            for (series, col) in plot.series.iter_mut().zip(&sheet.y) {
                let point = x.zip(row.get(*col).and_then(number)).map(|(x, y)| [x, y]);
                if let Some(p) = point {
                    plot.bounds.include(p);
                }
                series.points.push(point);
            }
        }
        plot
    }
    #[cfg(test)]
    pub(super) fn points(&self, index: usize) -> &[Option<[f64; 2]>] {
        &self.series[index].points
    }
    pub(super) fn compatible(&self, other: &Self) -> bool {
        self.x_name == other.x_name
            && self.categories == other.categories
            && self
                .series
                .iter()
                .map(|s| &s.name)
                .eq(other.series.iter().map(|s| &s.name))
    }
    pub(super) fn draw(
        &self,
        ui: &mut egui::Ui,
        style: Style,
        shared: Option<Bounds>,
        accent: Color32,
        bottom: f32,
    ) {
        let colors = [
            accent,
            Color32::from_rgb(46, 103, 143),
            Color32::from_rgb(154, 87, 38),
            Color32::from_rgb(108, 72, 131),
        ];
        ui.horizontal_wrapped(|ui| {
            for (s, c) in self.series.iter().zip(colors) {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, c);
                ui.add(egui::Label::new(egui::RichText::new(&s.name).color(c)).truncate());
            }
        });
        let h =
            (bottom - ui.next_widget_position().y - if self.rows > PLOT_ROWS { 65. } else { 37. })
                .max(94.);
        let (outer, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
        let painter = ui.painter_at(outer);
        painter.rect_filled(outer, 5., Color32::from_rgb(248, 251, 246));
        let font = egui::FontId::proportional(12.);
        if !self.bounds.y[0].is_finite() {
            painter.text(
                outer.center(),
                egui::Align2::CENTER_CENTER,
                "No numeric pairs for these axes",
                font,
                QUIET,
            );
            return;
        }
        let r = egui::Rect::from_min_max(
            outer.min + egui::vec2(58., 13.),
            outer.max - egui::vec2(18., 43.),
        );
        if !r.is_positive() {
            return;
        }
        let mut limits = shared.unwrap_or(self.bounds);
        if style == Style::Bar {
            limits.y[0] = limits.y[0].min(0.);
            limits.y[1] = limits.y[1].max(0.);
        }
        let grouped = (r.width() / self.rows.clamp(1, PLOT_ROWS) as f32 * 0.74).clamp(0.4, 42.);
        let xpad = if style == Style::Bar {
            grouped * 0.5 + 1.
        } else {
            0.
        };
        let pos = |[x, y]: [f64; 2]| {
            Pos2::new(
                r.left() + xpad + fraction(x, limits.x) * (r.width() - 2. * xpad),
                r.bottom() - fraction(y, limits.y) * r.height(),
            )
        };
        for i in 0..=2 {
            let t = i as f64 / 2.;
            let val = limits.y[0] * (1. - t) + limits.y[1] * t;
            let yp = r.bottom() - t as f32 * r.height();
            painter.line_segment(
                [egui::pos2(r.left(), yp), egui::pos2(r.right(), yp)],
                Stroke::new(1.0_f32, RULE),
            );
            if limits.y[0] != limits.y[1] || i == 1 {
                painter.text(
                    egui::pos2(r.left() - 5., yp),
                    egui::Align2::RIGHT_CENTER,
                    numeral(val),
                    font.clone(),
                    QUIET,
                );
            }
            let val = limits.x[0] * (1. - t) + limits.x[1] * t;
            if limits.x[0] == limits.x[1] && i != 1 {
                continue;
            }
            let text = if let Some(labels) = &self.categories {
                labels
                    .get((val.round() as usize).saturating_sub(1))
                    .map(|s| s.chars().take(12).collect())
                    .unwrap_or_default()
            } else {
                numeral(val)
            };
            let align = match i {
                0 => egui::Align2::LEFT_TOP,
                2 => egui::Align2::RIGHT_TOP,
                _ => egui::Align2::CENTER_TOP,
            };
            painter.text(
                egui::pos2(r.left() + r.width() * t as f32, r.bottom() + 4.),
                align,
                text,
                font.clone(),
                QUIET,
            );
        }
        painter.text(
            egui::pos2(r.center().x, outer.bottom() - 5.),
            egui::Align2::CENTER_BOTTOM,
            &self.x_name,
            font,
            INK,
        );
        let p = painter.with_clip_rect(r.expand(1.).intersect(ui.clip_rect()));
        let bar_width = grouped / self.series.len().max(1) as f32;
        for (i, s) in self.series.iter().enumerate() {
            let c = colors[i];
            let mut segment = Vec::new();
            let flush = |segment: &mut Vec<Pos2>| {
                match segment.as_slice() {
                    [pt] => {
                        p.circle_filled(*pt, 2.6, c);
                    }
                    pts if pts.len() > 1 => {
                        p.add(egui::Shape::line(
                            std::mem::take(segment),
                            Stroke::new(2.0_f32, c),
                        ));
                    }
                    _ => {}
                }
                segment.clear();
            };
            for pt in &s.points {
                let Some(values) = pt else {
                    flush(&mut segment);
                    continue;
                };
                let v = pos(*values);
                match style {
                    Style::Line => segment.push(v),
                    Style::Scatter => {
                        p.circle_filled(v, 2.7, c);
                    }
                    Style::Bar => {
                        let x = v.x - grouped * 0.5 + bar_width * i as f32;
                        p.rect_filled(
                            egui::Rect::from_two_pos(
                                egui::pos2(x, v.y),
                                egui::pos2(x + bar_width, pos([values[0], 0.]).y),
                            ),
                            0,
                            c,
                        );
                    }
                }
            }
            flush(&mut segment);
        }
        if self.rows > PLOT_ROWS {
            ui.small(format!("Chart uses first {PLOT_ROWS} retained rows"));
        }
    }
}

fn fraction(v: f64, [a, b]: [f64; 2]) -> f32 {
    if a == b {
        return 0.5;
    }
    let span = b - a;
    let result = if span.is_finite() {
        (v - a) / span
    } else {
        (v * 0.5 - a * 0.5) / (b * 0.5 - a * 0.5)
    };
    result.clamp(0., 1.) as f32
}
fn numeral(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    if n.abs() >= 1e5 || n.abs() < 1e-3 {
        return format!("{n:.2e}");
    }
    format!("{n:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
