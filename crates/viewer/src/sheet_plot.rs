//! Curves on one pair of axes. The pointer moves and zooms them and reads their values.
use super::{color, legend};
use crate::theme::{self, Names};
use egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, Ui};

/// More points than this are drawn as the highest and lowest of each small stretch, which looks the same.
const DRAWN: usize = 6_000;

pub(super) struct Curve {
    pub side: usize,
    pub series: usize,
    pub points: Vec<Option<[f64; 2]>>,
}

#[derive(Default)]
pub(super) struct Plot {
    curves: Vec<Curve>,
    x_name: String,
    series: Vec<String>,
    whole: [[f64; 2]; 2],
    /// The part that is shown now.
    view: [[f64; 2]; 2],
}

impl Plot {
    pub fn new(mut curves: Vec<Curve>, x_name: String, series: Vec<String>) -> Self {
        let mut whole = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for [x, y] in curves.iter().flat_map(|c| c.points.iter().flatten()) {
            for (range, value) in whole.iter_mut().zip([*x, *y]) {
                *range = [range[0].min(value), range[1].max(value)];
            }
        }
        for range in &mut whole {
            if !range[0].is_finite() {
                *range = [0., 1.];
            } else if range[0] == range[1] {
                let room = range[0].abs().max(1.) * 0.05;
                *range = [range[0] - room, range[1] + room];
            }
        }
        // A little air above and below, so that no curve lies on the frame.
        let air = (whole[1][1] - whole[1][0]) * 0.06;
        whole[1] = [whole[1][0] - air, whole[1][1] + air];
        for curve in &mut curves {
            thin(&mut curve.points);
        }
        Self {
            curves,
            x_name,
            series,
            view: whole,
            whole,
        }
    }

    pub fn fit(&mut self) {
        self.view = self.whole;
    }

    #[cfg(test)]
    pub fn points(&self, curve: usize) -> &[Option<[f64; 2]>] {
        &self.curves[curve].points
    }

    pub fn show(&mut self, ui: &Ui, area: Rect, names: &Names, compared: bool) {
        legend(
            ui,
            Rect::from_min_max(area.min + vec2(66., 4.), area.max),
            names,
            &self.series,
            compared,
        );
        let field = Rect::from_min_max(area.min + vec2(66., 30.), area.max - vec2(18., 40.));
        if !field.is_positive() {
            return;
        }
        let response = ui.interact(field, ui.id().with("curves"), Sense::click_and_drag());
        self.react(ui, field, &response);
        let paint = ui.painter();
        paint.rect_filled(field, 0, Color32::from_rgb(252, 253, 250));
        let at = |[x, y]: [f64; 2]| {
            pos2(
                field.left() + part(x, self.view[0]) * field.width(),
                field.bottom() - part(y, self.view[1]) * field.height(),
            )
        };
        let grid = Stroke::new(1.0_f32, Color32::from_rgb(230, 238, 227));
        for x in ticks(self.view[0], (field.width() / 90.).max(2.) as usize) {
            let place = at([x, 0.]).x;
            paint.vline(place, field.y_range(), grid);
            paint.text(
                pos2(place, field.bottom() + 5.),
                egui::Align2::CENTER_TOP,
                numeral(x),
                theme::plain(11.5),
                theme::SECONDARY,
            );
        }
        for y in ticks(self.view[1], (field.height() / 42.).max(2.) as usize) {
            let place = at([0., y]).y;
            paint.hline(
                field.x_range(),
                place,
                if y == 0. {
                    Stroke::new(1.0_f32, Color32::from_rgb(186, 204, 187))
                } else {
                    grid
                },
            );
            paint.text(
                pos2(field.left() - 7., place),
                egui::Align2::RIGHT_CENTER,
                numeral(y),
                theme::plain(11.5),
                theme::SECONDARY,
            );
        }
        paint.rect_stroke(
            field,
            0,
            Stroke::new(1.0_f32, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        theme::line(
            ui,
            pos2(field.left(), area.bottom() - 11.),
            field.width(),
            &self.x_name,
            theme::bold(12.),
            theme::SECONDARY,
        );
        let inside = ui.painter_at(field.intersect(ui.clip_rect()));
        let single = self.series.len() == 1;
        for curve in &self.curves {
            let stroke = Stroke::new(1.8_f32, color(curve.series, curve.side, single, compared));
            for stretch in curve.points.split(Option::is_none) {
                let line: Vec<Pos2> = stretch.iter().flatten().map(|p| at(*p)).collect();
                match line.as_slice() {
                    [] => {}
                    [alone] => {
                        inside.circle_filled(*alone, 2.6, stroke.color);
                    }
                    _ if compared && !single && curve.side == 0 => {
                        inside.extend(egui::Shape::dashed_line(&line, stroke, 5., 4.))
                    }
                    _ => {
                        inside.add(egui::Shape::line(line, stroke));
                    }
                }
            }
        }
        if let Some(pos) = response.hover_pos().filter(|_| !response.dragged()) {
            self.read_values(ui, field, pos, names, compared, &at);
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Image,
                true,
                format!(
                    "Curves of {} across {}",
                    self.series.join(", "),
                    self.x_name
                ),
            )
        });
    }

    fn react(&mut self, ui: &Ui, field: Rect, response: &egui::Response) {
        if response.double_clicked() {
            self.fit();
        }
        if response.dragged() {
            let by = response.drag_delta();
            for (range, part) in self
                .view
                .iter_mut()
                .zip([-by.x / field.width(), by.y / field.height()])
            {
                let far = f64::from(part) * (range[1] - range[0]);
                *range = [range[0] + far, range[1] + far];
            }
        }
        let Some(pos) = response.hover_pos() else {
            return;
        };
        let (wheel, pinch, upwards) =
            ui.input(|i| (i.raw_scroll_delta.y, i.zoom_delta(), i.modifiers.shift));
        let step = f64::from((wheel * 0.004).exp() * pinch);
        if step != 1. {
            let near = [
                (pos.x - field.left()) / field.width(),
                (field.bottom() - pos.y) / field.height(),
            ];
            for (axis, (range, near)) in self.view.iter_mut().zip(near).enumerate() {
                // The wheel alone stretches time, and with Shift the values.
                if axis == usize::from(upwards) || pinch != 1. {
                    let (span, near) = (range[1] - range[0], f64::from(near));
                    let fixed = range[0] + span * near;
                    let span = span / step;
                    if span > 0. && span.is_finite() && span > fixed.abs() * 1e-9 {
                        *range = [fixed - span * near, fixed + span * (1. - near)];
                    }
                }
            }
        }
    }

    /// The values under the pointer, of the points that are nearest to it from left to right.
    fn read_values(
        &self,
        ui: &Ui,
        field: Rect,
        pos: Pos2,
        names: &Names,
        compared: bool,
        at: &dyn Fn([f64; 2]) -> Pos2,
    ) {
        let x = self.view[0][0]
            + f64::from((pos.x - field.left()) / field.width())
                * (self.view[0][1] - self.view[0][0]);
        let mut lines = Vec::new();
        let mut where_ = None;
        for curve in &self.curves {
            let near = curve
                .points
                .iter()
                .flatten()
                .min_by(|p, q| (p[0] - x).abs().total_cmp(&(q[0] - x).abs()));
            let Some(point) = near else { continue };
            where_.get_or_insert(point[0]);
            let spot = at(*point);
            if field.contains(spot) {
                let single = self.series.len() == 1;
                ui.painter().circle(
                    spot,
                    3.5,
                    Color32::WHITE,
                    Stroke::new(1.8_f32, color(curve.series, curve.side, single, compared)),
                );
            }
            let version = if compared {
                format!(", {}", names.title[curve.side])
            } else {
                String::new()
            };
            lines.push(format!(
                "{}{version}: {}",
                self.series[curve.series],
                numeral(point[1])
            ));
        }
        let Some(x) = where_ else { return };
        lines.insert(0, format!("{} {}", self.x_name, numeral(x)));
        ui.painter().vline(
            at([x, 0.]).x,
            field.y_range(),
            Stroke::new(1.0_f32, Color32::from_rgb(160, 180, 164)),
        );
        egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), ui.id().with("values"), |ui| {
            ui.set_max_width(320.);
            ui.label(lines.join("\n"));
        });
    }
}

fn thin(points: &mut Vec<Option<[f64; 2]>>) {
    if points.len() <= DRAWN {
        return;
    }
    let step = points.len().div_ceil(DRAWN / 2);
    *points = points
        .chunks(step)
        .flat_map(|part| {
            let of = |pick: fn(&f64, &f64) -> std::cmp::Ordering| {
                part.iter()
                    .flatten()
                    .copied()
                    .min_by(|a, b| pick(&a[1], &b[1]))
            };
            match (of(f64::total_cmp), of(|a, b| b.total_cmp(a))) {
                (Some(low), Some(high)) if low[0] <= high[0] => [Some(low), Some(high)],
                (Some(low), Some(high)) => [Some(high), Some(low)],
                _ => [None, None],
            }
        })
        .collect();
}

fn part(value: f64, [from, to]: [f64; 2]) -> f32 {
    (((value - from) / (to - from)) as f32).clamp(-20., 20.)
}

/// Round numbers within a range, about `count` of them.
pub(crate) fn ticks([from, to]: [f64; 2], count: usize) -> Vec<f64> {
    let span = to - from;
    if !(span.is_finite() && span > 0.) {
        return Vec::new();
    }
    let raw = span / count.max(1) as f64;
    let power = 10_f64.powf(raw.log10().floor());
    let step = [1., 2., 5., 10.]
        .into_iter()
        .map(|n| n * power)
        .find(|s| *s >= raw * 0.999)
        .unwrap_or(power * 10.);
    let first = (from / step).ceil();
    (0..=count * 3)
        .map(|n| (first + n as f64) * step)
        .take_while(|v| *v <= to + step * 1e-9)
        .map(|v| if v.abs() < step * 1e-9 { 0. } else { v })
        .collect()
}

pub(crate) fn numeral(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    if n.abs() >= 1e6 || n.abs() < 1e-3 {
        let text = format!("{n:.3e}");
        let (digits, power) = text.split_once('e').expect("written with an exponent");
        let digits = if digits.contains('.') {
            digits.trim_end_matches('0').trim_end_matches('.')
        } else {
            digits
        };
        return format!("{digits}e{power}");
    }
    let places = (4 - n.abs().log10().floor() as i32).clamp(0, 6) as usize;
    let text = format!("{n:.places$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_have_round_numbers_and_values_read_well() {
        assert_eq!(ticks([0., 100.], 5), [0., 20., 40., 60., 80., 100.]);
        assert_eq!(ticks([-0.3, 0.31], 4), [-0.2, 0., 0.2]);
        assert_eq!(ticks([3., 3.], 4), [] as [f64; 0]);
        for (value, words) in [
            (0., "0"),
            (12.5, "12.5"),
            (-0.04, "-0.04"),
            (1234.567, "1234.6"),
            (2.5e7, "2.5e7"),
            (3e-9, "3e-9"),
            (1e6, "1e6"),
            (100000., "100000"),
        ] {
            assert_eq!(numeral(value), words);
        }
    }

    #[test]
    fn a_long_curve_keeps_its_peaks() {
        let mut points: Vec<Option<[f64; 2]>> =
            (0..100_000).map(|n| Some([f64::from(n), 0.])).collect();
        points[70_001] = Some([70_001., 9.]);
        thin(&mut points);
        assert!(points.len() <= DRAWN && points.iter().flatten().any(|p| p[1] == 9.));
    }
}
