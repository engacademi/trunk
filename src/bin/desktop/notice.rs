//! Telling people something: beside the content while it lasts, and in a corner when it only has to be seen once.
use super::theme::{self, Hue, Icon};
use eframe::egui::{self, pos2, vec2, Rect, Stroke};
use std::time::{Duration, Instant};

/// A colored box with one message, as wide as what it is about.
pub fn inline(ui: &mut egui::Ui, hue: Hue, text: &str) {
    let (fill, edge, ink) = hue.colors();
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, edge))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(11, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).color(ink).size(13.5));
        });
}

#[derive(Default)]
pub struct Toasts(Vec<Toast>);

struct Toast {
    text: String,
    bad: bool,
    until: Instant,
}

impl Toasts {
    pub fn say(&mut self, text: impl Into<String>) {
        self.push(text.into(), false);
    }
    pub fn problem(&mut self, text: impl Into<String>) {
        self.push(text.into(), true);
    }
    fn push(&mut self, text: String, bad: bool) {
        if text.trim().is_empty() {
            return;
        }
        // Long words need a longer look.
        let time = Duration::from_millis(3_000 + 55 * text.chars().count().min(160) as u64);
        self.0.retain(|t| t.text != text);
        self.0.push(Toast {
            text,
            bad,
            until: Instant::now() + time,
        });
        if self.0.len() > 3 {
            self.0.remove(0);
        }
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.0.retain(|t| t.until > now);
        let Some(next) = self.0.iter().map(|t| t.until).min() else {
            return;
        };
        ctx.request_repaint_after(next - now);
        let mut closed = None;
        // Each one has an area of its own size, the newest at the bottom. One area for all of them would also take the clicks
        // beside them, which are meant for the page.
        let mut below = 16.;
        for (number, toast) in self.0.iter().enumerate().rev() {
            let shown = egui::Area::new(egui::Id::new(("notice", &toast.text)))
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16., -below])
                .order(egui::Order::Foreground)
                .show(ctx, |ui| draw(ui, toast));
            if shown.inner {
                closed = Some(number);
            }
            below += shown.response.rect.height() + 7.;
        }
        if let Some(number) = closed {
            self.0.remove(number);
        }
    }
}

fn draw(ui: &mut egui::Ui, toast: &Toast) -> bool {
    let limit = (ui.ctx().screen_rect().width() - 110.).clamp(180., 380.);
    let job =
        egui::text::LayoutJob::simple(toast.text.clone(), theme::plain(13.5), theme::INK, limit);
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(
        vec2(galley.size().x + 82., galley.size().y + 24.),
        egui::Sense::hover(),
    );
    let frame = theme::panel().shadow(theme::shadow());
    ui.painter().add(frame.paint(rect));
    let hue = if toast.bad {
        theme::REMOVED
    } else {
        theme::EVERGREEN
    };
    let icon = if toast.bad {
        Icon::Warning
    } else {
        Icon::Check
    };
    theme::icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 22., rect.center().y), vec2(17., 17.)),
        icon,
        hue,
        1.7,
    );
    ui.painter().galley(
        pos2(rect.left() + 40., rect.top() + 12.),
        galley,
        theme::INK,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &toast.text));
    let corner = Rect::from_center_size(pos2(rect.right() - 20., rect.center().y), vec2(28., 28.));
    let mut close = ui.new_child(egui::UiBuilder::new().max_rect(corner));
    theme::quiet_icon(&mut close, Icon::Close, "Close this message").clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pressed {
    Nothing,
    Button,
    Close,
}

/// One sentence across the page, with at most one button.
pub fn strip(
    ui: &mut egui::Ui,
    hue: Hue,
    icon: Icon,
    text: &str,
    button: Option<&str>,
    closes: bool,
) -> Pressed {
    let (fill, edge, ink) = hue.colors();
    let ink = if hue == Hue::Grey { theme::INK } else { ink };
    let mut pressed = Pressed::Nothing;
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, edge))
        .corner_radius(11)
        .inner_margin(egui::Margin {
            left: 14,
            right: 10,
            top: 7,
            bottom: 7,
        })
        .show(ui, |ui| {
            let tools = button.map_or(0., |b| theme::button_width(ui, None, b) + 12.)
                + if closes { 36. } else { 0. };
            let width = ui.available_width();
            let job = egui::text::LayoutJob::simple(
                text.to_owned(),
                theme::plain(14.),
                ink,
                (width - tools - 34.).max(120.),
            );
            let galley = ui.painter().layout_job(job);
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, galley.size().y.max(34.)), egui::Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
            theme::icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 9., rect.center().y), vec2(18., 18.)),
                icon,
                ink,
                1.5,
            );
            ui.painter().galley(
                pos2(rect.left() + 30., rect.center().y - galley.size().y / 2.),
                galley,
                ink,
            );
            let mut side = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if closes && theme::quiet_icon(&mut side, Icon::Close, "Close this message").clicked() {
                pressed = Pressed::Close;
            }
            if button
                .is_some_and(|b| theme::button(&mut side, theme::Tone::Plain, None, b).clicked())
            {
                pressed = Pressed::Button;
            }
        });
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Sense};

    #[test]
    fn a_notice_takes_only_the_clicks_that_are_meant_for_it() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut toasts = Toasts::default();
        toasts.say("Committed 1 file.");
        toasts.problem("The cloud cannot be reached. Your work waits here until you are online.");
        let mut reaches_the_page = |x, y| {
            let mut reached = false;
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for events in [
                vec![Event::PointerMoved(pos)],
                vec![button(true), button(false)],
            ] {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 760.))),
                    events,
                    ..RawInput::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        reached |= ui
                            .interact(ui.max_rect(), "page".into(), Sense::click())
                            .clicked()
                    });
                    toasts.show(ctx);
                });
            }
            reached
        };
        assert!(reaches_the_page(40., 40.), "far away");
        assert!(reaches_the_page(800., 400.), "above both");
        assert!(reaches_the_page(700., 720.), "beside the long one");
        assert!(
            reaches_the_page(900., 660.),
            "above the long one and beside the short one"
        );
        assert!(!reaches_the_page(1120., 660.), "on the short one");
        assert!(!reaches_the_page(900., 716.), "on the long one");
    }
}
