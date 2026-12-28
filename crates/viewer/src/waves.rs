//! Digital traces: each signal of both versions under each other on one time axis, with the times where they differ.
use super::{
    formats::Wave,
    theme::{self, Names, Version},
};
use egui::{self, pos2, vec2, Color32, Rect, Sense, Stroke, Ui};

pub(super) struct Traces {
    signals: Vec<Signal>,
    present: [bool; 2],
    end: u64,
    unit: String,
    /// The part of the time that is shown, as fractions of the whole.
    from: f64,
    to: f64,
}

struct Signal {
    name: String,
    sides: [Option<Vec<(u64, char)>>; 2],
    /// Times between which the two versions are not the same.
    apart: Vec<[u64; 2]>,
}

const NAME: f32 = 150.;
const AXIS: f32 = 26.;

impl Traces {
    pub fn new(sides: [Vec<Wave>; 2], present: [bool; 2]) -> Option<Self> {
        if sides.iter().all(Vec::is_empty) {
            return None;
        }
        let unit = sides
            .iter()
            .flatten()
            .map(|w| w.scale.clone())
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let end = sides
            .iter()
            .flatten()
            .filter_map(|w| w.samples.last())
            .map(|s| s.0)
            .max()
            .unwrap_or(1)
            .max(1);
        let mut signals: Vec<Signal> = Vec::new();
        for (side, waves) in sides.into_iter().enumerate() {
            for wave in waves {
                let known = signals
                    .iter()
                    .position(|s| s.name == wave.name && s.sides[side].is_none());
                let place = known.unwrap_or_else(|| {
                    signals.push(Signal {
                        name: wave.name.clone(),
                        sides: [None, None],
                        apart: Vec::new(),
                    });
                    signals.len() - 1
                });
                signals[place].sides[side] = Some(wave.samples);
            }
        }
        for signal in &mut signals {
            if let [Some(a), Some(b)] = &signal.sides {
                signal.apart = apart(a, b, end);
            }
        }
        Some(Self {
            signals,
            present,
            end,
            unit,
            from: 0.,
            to: 1.,
        })
    }

    /// Which signals are not the same in both versions.
    pub fn says(&self) -> Vec<String> {
        let said = self.signals.iter().filter_map(|s| match &s.sides {
            [Some(_), Some(_)] if s.apart.is_empty() => None,
            [Some(_), Some(_)] => Some(format!("{} differs", s.name)),
            [None, _] => Some(format!("{} added", s.name)),
            [_, None] => Some(format!("{} removed", s.name)),
        });
        super::table::counted(said)
    }

    pub fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        let both = self.present == [true, true];
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        if both {
            theme::pane_titles(ui, bar, names.title);
        } else {
            ui.painter().rect_filled(bar, 0, theme::BAR);
            theme::line(
                ui,
                pos2(bar.left() + 14., bar.center().y),
                bar.width() - 28.,
                &format!("{} signals", self.signals.len()),
                theme::bold(12.5),
                theme::SECONDARY,
            );
        }
        let (area, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), (height - 30.).max(60.)),
            Sense::hover(),
        );
        let lanes = area.with_max_y(area.bottom() - AXIS);
        let plot = Rect::from_min_max(
            pos2(area.left() + NAME, area.top()),
            pos2(area.right() - 14., area.bottom()),
        );
        self.move_time(ui, plot);
        self.axis(ui, plot);
        let lane = if both { 54. } else { 34. };
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(lanes).id_salt("lanes"));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(&mut ui, lane, self.signals.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.;
                for number in range {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), lane), Sense::hover());
                    self.lane(
                        ui,
                        rect.with_max_x(area.right() - 14.),
                        &self.signals[number],
                        &response,
                        names,
                    );
                }
            });
    }

    fn x(&self, plot: Rect, time: u64) -> f32 {
        let part = (time as f64 / self.end as f64 - self.from) / (self.to - self.from);
        plot.left() + plot.width() * part.clamp(-0.01, 1.01) as f32
    }

    fn move_time(&mut self, ui: &Ui, plot: Rect) {
        let response = ui.interact(plot, ui.id().with("time"), Sense::click_and_drag());
        let span = self.to - self.from;
        if response.dragged() {
            let by = -f64::from(response.drag_delta().x / plot.width()) * span;
            let by = by.clamp(-self.from, 1. - self.to);
            (self.from, self.to) = (self.from + by, self.to + by);
        }
        if response.double_clicked() {
            (self.from, self.to) = (0., 1.);
        }
        if let Some(pos) = response.hover_pos() {
            let (wheel, held) = ui.input(|i| {
                (
                    i.raw_scroll_delta.y,
                    i.modifiers.command || i.modifiers.shift,
                )
            });
            let step = ui.input(|i| f64::from(i.zoom_delta()))
                * if held {
                    f64::from(wheel * 0.004).exp()
                } else {
                    1.
                };
            if step != 1. {
                let at = self.from + f64::from((pos.x - plot.left()) / plot.width()) * span;
                let span = (span / step).clamp(1e-6, 1.);
                let part = (at - self.from) / (self.to - self.from);
                self.from = (at - part * span).clamp(0., 1. - span);
                self.to = self.from + span;
            }
        }
        response.on_hover_cursor(egui::CursorIcon::Grab);
    }

    fn axis(&self, ui: &Ui, plot: Rect) {
        let (from, to) = (self.from * self.end as f64, self.to * self.end as f64);
        for value in super::sheets::ticks([from, to], (plot.width() / 110.).max(2.) as usize) {
            let x = plot.left() + plot.width() * ((value - from) / (to - from)) as f32;
            ui.painter().vline(
                x,
                plot.top()..=plot.bottom() - AXIS,
                Stroke::new(1.0_f32, Color32::from_rgb(233, 240, 230)),
            );
            ui.painter().text(
                pos2(x, plot.bottom() - AXIS + 6.),
                egui::Align2::CENTER_TOP,
                super::sheets::numeral(value),
                theme::plain(11.5),
                theme::SECONDARY,
            );
        }
        ui.painter().hline(
            plot.left() - NAME..=plot.right() + 14.,
            plot.bottom() - AXIS,
            Stroke::new(1.0_f32, theme::LINE),
        );
        let unit = if self.unit.is_empty() {
            "ticks".to_owned()
        } else {
            format!("steps of {}", self.unit)
        };
        theme::line(
            ui,
            pos2(plot.left() - NAME + 14., plot.bottom() - AXIS / 2.),
            NAME - 20.,
            &unit,
            theme::plain(11.5),
            theme::SECONDARY,
        );
    }

    fn lane(&self, ui: &Ui, rect: Rect, signal: &Signal, response: &egui::Response, names: &Names) {
        let plot = rect.with_min_x(rect.left() + NAME);
        let paint = ui.painter_at(plot.intersect(ui.clip_rect()));
        for [from, to] in &signal.apart {
            let part = Rect::from_min_max(
                pos2(self.x(plot, *from), plot.top() + 2.),
                pos2(
                    self.x(plot, *to).max(self.x(plot, *from) + 1.5),
                    plot.bottom() - 2.,
                ),
            );
            paint.rect_filled(part, 2, Color32::from_rgb(255, 241, 201));
        }
        let shown: Vec<usize> = (0..2).filter(|&n| self.present[n]).collect();
        let high = (plot.height() - 8.) / shown.len().max(1) as f32;
        for (place, &n) in shown.iter().enumerate() {
            let band = Rect::from_min_size(
                pos2(plot.left(), plot.top() + 4. + high * place as f32),
                vec2(plot.width(), high),
            )
            .shrink2(vec2(0., 4.));
            let version = [Version::Left, Version::Right][n];
            match &signal.sides[n] {
                Some(samples) => self.trace(
                    &paint,
                    plot,
                    band,
                    samples,
                    if shown.len() == 2 {
                        version.line()
                    } else {
                        theme::GREEN
                    },
                ),
                None => {
                    paint.text(
                        band.left_center() + vec2(8., 0.),
                        egui::Align2::LEFT_CENTER,
                        names.only[1 - n],
                        theme::plain(11.5),
                        theme::SECONDARY,
                    );
                }
            }
        }
        let differs = !signal.apart.is_empty();
        theme::line(
            ui,
            pos2(
                rect.left() + 14.,
                rect.center().y - if differs { 7. } else { 0. },
            ),
            NAME - 22.,
            &signal.name,
            theme::bold(13.),
            theme::INK,
        );
        if differs {
            theme::line(
                ui,
                pos2(rect.left() + 14., rect.center().y + 9.),
                NAME - 22.,
                "differs",
                theme::plain(11.5),
                theme::CAUTION,
            );
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(1.0_f32, Color32::from_rgb(236, 242, 233)),
        );
        let words = format!("{}{}", signal.name, if differs { ", differs" } else { "" });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &words));
        if let Some(pos) = response.hover_pos().filter(|p| p.x > plot.left()) {
            let time = ((f64::from((pos.x - plot.left()) / plot.width()) * (self.to - self.from)
                + self.from)
                * self.end as f64)
                .max(0.) as u64;
            let mut lines = vec![format!("{} at {time}", signal.name)];
            for n in shown {
                if let Some(value) = signal.sides[n].as_ref().and_then(|s| value_at(s, time)) {
                    lines.push(format!("{}: {value}", names.title[n]));
                }
            }
            ui.painter().vline(
                pos.x,
                plot.y_range(),
                Stroke::new(1.0_f32, theme::SECONDARY),
            );
            response.clone().on_hover_text_at_pointer(lines.join("\n"));
        }
    }

    fn trace(
        &self,
        paint: &egui::Painter,
        plot: Rect,
        band: Rect,
        samples: &[(u64, char)],
        color: Color32,
    ) {
        let y = |value: char| match value {
            '0' => band.bottom(),
            '1' => band.top(),
            _ => band.center().y,
        };
        let mut line = Vec::with_capacity(samples.len() * 2 + 1);
        let last = samples.last().map(|s| (self.end.max(s.0), s.1));
        for (time, value) in samples.iter().copied().chain(last) {
            let x = self.x(plot, time);
            if let Some(&egui::Pos2 { y: before, .. }) = line.last() {
                line.push(pos2(x, before));
            }
            line.push(pos2(x, y(value)));
            if matches!(value, 'x' | 'X' | 'z' | 'Z') {
                paint.text(
                    pos2(x + 5., band.center().y - 7.),
                    egui::Align2::LEFT_CENTER,
                    value.to_ascii_uppercase(),
                    theme::plain(10.),
                    theme::CAUTION,
                );
            }
        }
        if line.len() > 1 {
            paint.add(egui::Shape::line(line, Stroke::new(1.6_f32, color)));
        }
    }
}

fn value_at(samples: &[(u64, char)], time: u64) -> Option<char> {
    let after = samples.partition_point(|s| s.0 <= time);
    after
        .checked_sub(1)
        .map(|n| samples[n].1.to_ascii_uppercase())
}

/// The spans of time in which two traces do not have the same value.
fn apart(a: &[(u64, char)], b: &[(u64, char)], end: u64) -> Vec<[u64; 2]> {
    let mut times: Vec<u64> = a.iter().chain(b).map(|s| s.0).collect();
    times.sort_unstable();
    times.dedup();
    let mut spans: Vec<[u64; 2]> = Vec::new();
    for (n, &time) in times.iter().enumerate() {
        if value_at(a, time) == value_at(b, time) {
            continue;
        }
        let until = times.get(n + 1).copied().unwrap_or(end.max(time));
        match spans.last_mut() {
            Some(last) if last[1] == time => last[1] = until,
            _ => spans.push([time, until]),
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_that_differ_are_found_and_joined() {
        let a = [(0, '0'), (10, '1'), (20, '0'), (30, '1')];
        let b = [(0, '0'), (12, '1'), (20, '0'), (30, '1'), (35, '0')];
        assert_eq!(apart(&a, &b, 40), [[10, 12], [35, 40]]);
        assert_eq!(apart(&a, &a, 40), [] as [[u64; 2]; 0]);
        assert_eq!(value_at(&a, 9), Some('0'));
        assert_eq!(
            value_at(&a[1..], 9),
            None,
            "before the first sample nothing is known"
        );
        assert_eq!(apart(&[(0, '0')], &[(0, '1')], 5), [[0, 5]]);
    }

    #[test]
    fn signals_are_matched_by_name() {
        let wave = |name: &str, last| Wave {
            name: name.into(),
            scale: "1ns".into(),
            samples: vec![(0, '0'), (last, '1')],
        };
        let traces = Traces::new(
            [
                vec![wave("a", 5), wave("b", 5)],
                vec![wave("b", 9), wave("c", 3)],
            ],
            [true, true],
        )
        .unwrap();
        let names: Vec<_> = traces
            .signals
            .iter()
            .map(|s| (s.name.as_str(), s.sides[0].is_some(), s.sides[1].is_some()))
            .collect();
        assert_eq!(
            names,
            [("a", true, false), ("b", true, true), ("c", false, true)]
        );
        assert_eq!(
            (traces.end, traces.signals[1].apart.as_slice()),
            (9, &[[5, 9]][..])
        );
        assert!(Traces::new([vec![], vec![]], [true, true]).is_none());
    }
}
