//! Synchronized cameras and visual differences for immutable model revisions.
use super::scene::{dot, Bounds, Delta, Kind, Pair, Point, Scene, Shape};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Vec2};

const BEFORE: Color32 = Color32::from_rgb(115, 73, 170);
const AFTER: Color32 = Color32::from_rgb(4, 116, 81);
const INK: Color32 = Color32::from_rgb(44, 68, 58);
const FIELD: Color32 = Color32::from_rgb(244, 248, 242);

#[derive(Clone)]
struct Camera {
    center: Point,
    zoom: f32,
    pan: Vec2,
    yaw: f32,
    pitch: f32,
}
impl Camera {
    fn fit(bounds: Bounds) -> Self {
        Self {
            center: bounds.center(),
            zoom: 1.,
            pan: Vec2::ZERO,
            yaw: 0.60,
            pitch: 0.56,
        }
    }
    fn basis(&self, kind: Kind) -> [Point; 3] {
        if kind == Kind::Circuit {
            return [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        }
        let (s, c) = self.yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        [[c, s, 0.], [-s * a, c * a, -b], [-s * b, c * b, a]]
    }
    fn zoom_at(&mut self, pivot: Vec2, step: f32) {
        let old = self.zoom;
        self.zoom = (old * step).clamp(0.1, 128.);
        self.pan = pivot + (self.pan - pivot) * (self.zoom / old);
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Transform {
    pub(super) axes: [Point; 3],
    center: Point,
    screen: Pos2,
    pixels: f32,
}
impl Transform {
    fn new(cam: &Camera, extents: [f32; 2], kind: Kind, r: Rect) -> Self {
        let axes = cam.basis(kind);
        let pad = if kind == Kind::Circuit { 44. } else { 16. };
        let pixels = ((r.width() - pad).max(1.) / extents[0])
            .min((r.height() - pad).max(1.) / extents[1])
            * cam.zoom;
        Self {
            axes,
            center: cam.center,
            screen: r.center() + cam.pan,
            pixels,
        }
    }
    pub(super) fn pos(&self, p: Point) -> Pos2 {
        let v = std::array::from_fn(|i| p[i] - self.center[i]);
        self.screen + egui::vec2(dot(v, self.axes[0]), dot(v, self.axes[1])) * self.pixels
    }
}
pub struct Canvas {
    pub pair: Pair,
    frames: [super::solid::FrameBuffer; 2],
    camera: Camera,
    fitted_extent: [f32; 2],
    home: Camera,
    pub overlay: bool,
    pub selected: Option<usize>,
}
impl Canvas {
    pub fn new(pair: Pair) -> Self {
        let kind = pair.scenes[0].kind;
        let mut home = Camera::fit(pair.bounds);
        let axes = home.basis(kind);
        let mut projection = Bounds::default();
        for scene in &pair.scenes {
            for obj in scene.objects.values() {
                if let Shape::Surface(faces) = &obj.shape {
                    for v in faces.iter().flatten() {
                        projection.include([dot(*v, axes[0]), dot(*v, axes[1]), 0.]);
                    }
                } else {
                    let b = obj.shape.bounds();
                    projection.include(b.min);
                    projection.include(b.max);
                }
            }
        }
        if !projection.min[0].is_finite() {
            projection = pair.bounds;
        }
        for (i, axis) in axes.iter().take(2).enumerate() {
            let delta = projection.center()[i] - dot(home.center, *axis);
            for (v, dir) in home.center.iter_mut().zip(axis) {
                *v += delta * dir;
            }
        }
        let fitted_extent = [0, 1].map(|i| (projection.max[i] - projection.min[i]).max(0.001));
        Self {
            camera: home.clone(),
            home,
            fitted_extent,
            frames: Default::default(),
            pair,
            overlay: false,
            selected: None,
        }
    }
    pub fn focus(&mut self, i: usize) {
        let area = self.pair.deltas[i].bounds;
        self.selected = Some(i);
        self.camera.center = area.center();
        self.camera.pan = Vec2::ZERO;
        let max = if self.pair.scenes[0].kind == Kind::Solid {
            8.
        } else {
            3.
        };
        self.camera.zoom = (self.pair.bounds.span() / area.span() * 0.95).clamp(1.1, max);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, branches: [(&str, &str); 2], height: f32) {
        let kind = self.pair.scenes[0].kind;
        ui.horizontal(|ui| {
            ui.add_space(9.);
            ui.selectable_value(&mut self.overlay, false, "Side by side");
            ui.selectable_value(&mut self.overlay, true, "Overlay")
                .on_hover_text(
                    "Show the original surface with changed outlines from both branches",
                );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.);
                if ui.button("Fit").clicked() {
                    self.camera = self.home.clone();
                    self.selected = None;
                }
                if ui.button("+").on_hover_text("Zoom in").clicked() {
                    self.camera.zoom_at(Vec2::ZERO, 1.25)
                }
                if ui.button("−").on_hover_text("Zoom out").clicked() {
                    self.camera.zoom_at(Vec2::ZERO, 0.8)
                }
            });
        });
        let (area, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
        let panes = if self.overlay {
            vec![area]
        } else {
            vec![
                Rect::from_min_max(area.min, egui::pos2(area.center().x - 0.5, area.bottom())),
                Rect::from_min_max(egui::pos2(area.center().x + 0.5, area.top()), area.max),
            ]
        };
        let fields: Vec<_> = panes
            .iter()
            .map(|r| Rect::from_min_max(r.left_top() + egui::vec2(0., 29.), r.max))
            .collect();
        for (i, r) in fields.iter().enumerate() {
            let response = ui.interact(
                *r,
                ui.id().with(("model-camera", i)),
                Sense::click_and_drag(),
            );
            let delta = ui.input(|i| i.pointer.delta());
            if response.dragged_by(egui::PointerButton::Secondary)
                || response.dragged_by(egui::PointerButton::Middle)
                || (response.dragged()
                    && (kind == Kind::Circuit || ui.input(|i| i.modifiers.shift)))
            {
                self.camera.pan += delta;
            } else if response.dragged() && kind == Kind::Solid {
                self.camera.yaw += delta.x * 0.01;
                self.camera.pitch = (self.camera.pitch + delta.y * 0.01).clamp(-1.55, 1.55);
            }
            if response.hovered() {
                let wheel = ui.input(|i| i.raw_scroll_delta.y);
                if wheel != 0. {
                    let pivot = response.hover_pos().unwrap_or(r.center()) - r.center();
                    self.camera
                        .zoom_at(pivot, (wheel * 0.006).clamp(-1., 1.).exp());
                }
            }
            if response.double_clicked() {
                self.camera = self.home.clone();
                self.selected = None;
            }
            response.on_hover_text(if kind == Kind::Solid {
                "Drag to orbit · Shift-drag to pan · Scroll to zoom"
            } else {
                "Drag to pan · Scroll to zoom"
            });
        }
        for (i, (pane, r)) in panes.iter().zip(fields).enumerate() {
            let bar = ui.painter_at(*pane);
            bar.rect_filled(*pane, 0, Color32::from_rgb(228, 237, 225));
            let branch = |x: usize| {
                format!(
                    "{}   {}",
                    branches[x].0,
                    &branches[x].1[..8.min(branches[x].1.len())]
                )
            };
            let old = if self.overlay {
                format!("Original   {}", branches[0].0)
            } else {
                branch(i)
            };
            bar.text(
                pane.min + egui::vec2(12., 14.),
                Align2::LEFT_CENTER,
                old,
                FontId::proportional(13.),
                if i == 0 { BEFORE } else { AFTER },
            );
            if self.overlay {
                bar.text(
                    pane.right_top() + egui::vec2(-12., 14.),
                    Align2::RIGHT_CENTER,
                    format!("Changed   {}", branches[1].0),
                    FontId::proportional(13.),
                    AFTER,
                );
            }
            let p = ui.painter_at(r);
            p.rect_filled(r, 0, FIELD);
            let mut x = r.left() + 8.;
            while x < r.right() {
                let mut y = r.top() + 8.;
                while y < r.bottom() {
                    p.circle_filled(egui::pos2(x, y), 0.7, Color32::from_rgb(211, 224, 208));
                    y += 20.;
                }
                x += 20.;
            }
            let tr = Transform::new(&self.camera, self.fitted_extent, kind, r);
            if kind == Kind::Solid {
                self.frames[i].paint(&p, &tr, &self.pair.scenes[i], r);
            } else {
                render_schematic(&p, &tr, &self.pair.scenes[i]);
            }
            if self.overlay {
                for (j, d) in self.pair.deltas.iter().enumerate() {
                    if self.selected.is_none() || self.selected == Some(j) {
                        for side in 0..2 {
                            highlight(
                                &p,
                                &tr,
                                &self.pair.scenes[side],
                                d,
                                side,
                                self.selected == Some(j),
                            );
                        }
                    }
                }
            } else if let Some(j) = self.selected {
                highlight(&p, &tr, &self.pair.scenes[i], &self.pair.deltas[j], i, true);
            }
            if self.pair.scenes[i].objects.is_empty() && !self.overlay {
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "No objects at this revision",
                    FontId::proportional(14.),
                    INK,
                );
            }
        }
        ui.add_space(5.);
        ui.horizontal(|ui| {
            ui.add_space(12.);
            ui.strong(format!("Differences   {}", self.pair.deltas.len()));
        });
        let mut focus = None;
        egui::ScrollArea::vertical()
            .id_salt("object-differences")
            .max_height(82.)
            .show(ui, |ui| {
                for (i, d) in self.pair.deltas.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space(12.);
                        let label = format!("{}     {}", d.label, d.detail);
                        if ui
                            .selectable_label(self.selected == Some(i), label)
                            .on_hover_text("Center and highlight this difference")
                            .clicked()
                        {
                            focus = Some(i);
                        }
                    });
                    if self.selected == Some(i) && d.properties.len() > 1 {
                        for detail in &d.properties {
                            ui.horizontal(|ui| {
                                ui.add_space(24.);
                                ui.small(detail);
                            });
                        }
                    }
                }
            });
        if let Some(i) = focus {
            self.focus(i);
        }
        ui.add_space(5.);
    }
}

fn draw_lines(p: &Painter, t: &Transform, points: &[Point], stroke: Stroke) {
    if points.len() > 1 {
        p.add(egui::Shape::line(
            points.iter().map(|v| t.pos(*v)).collect(),
            stroke,
        ));
    }
}
fn render_schematic(p: &Painter, t: &Transform, s: &Scene) {
    for o in s.objects.values() {
        if let Shape::Wire(w) = &o.shape {
            draw_lines(
                p,
                t,
                w,
                Stroke::new(1.5_f32, Color32::from_rgb(110, 135, 117)),
            );
        }
    }
    for o in s.objects.values() {
        if let Shape::Symbol {
            center,
            lines,
            caption,
        } = &o.shape
        {
            for l in lines {
                draw_lines(p, t, l, Stroke::new(1.9_f32, INK));
            }
            let top = o.shape.bounds().min[1];
            p.text(
                t.pos([center[0], top, 0.]) - egui::vec2(0., 3.),
                Align2::CENTER_BOTTOM,
                caption,
                FontId::proportional((13. * t.pixels.sqrt()).clamp(10., 19.)),
                INK,
            );
        }
    }
}
fn highlight(p: &Painter, t: &Transform, s: &Scene, d: &Delta, side: usize, selected: bool) {
    let Some(object) = s.objects.get(&d.id) else {
        return;
    };
    let color = [BEFORE, AFTER][side];
    let stroke = Stroke::new(if selected { 3.0_f32 } else { 2.0_f32 }, color);
    match &object.shape {
        Shape::Surface(_) => {
            for edge in &d.outlines[side] {
                if edge.adjacent.is_none_or(|n| {
                    dot(n, edge.normal) < 0.85
                        || dot(edge.normal, t.axes[2]) * dot(n, t.axes[2]) <= 0.
                }) {
                    p.line_segment(edge.ends.map(|v| t.pos(v)), stroke);
                }
            }
        }
        Shape::Wire(w) => draw_lines(p, t, w, stroke),
        Shape::Symbol { lines, .. } => {
            for line in lines {
                draw_lines(p, t, line, stroke);
            }
            let b = object.shape.bounds();
            let rect = Rect::from_two_pos(t.pos(b.min), t.pos(b.max)).expand(if side == 0 {
                7.
            } else {
                3.
            });
            p.rect_stroke(rect, 4, stroke, egui::StrokeKind::Outside);
        }
    }
}
#[cfg(test)]
mod gesture_tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton};
    fn frame(ctx: &egui::Context, canvas: &mut Canvas, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(840., 480.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                canvas.show(ui, [("main", "00000000"), ("test", "11111111")], 270.)
            });
        });
    }
    fn drag(ctx: &egui::Context, c: &mut Canvas, button: PointerButton) {
        let from = egui::pos2(160., 145.);
        let to = egui::pos2(205., 175.);
        frame(ctx, c, vec![Event::PointerMoved(from)]);
        let pressed = |p, b| Event::PointerButton {
            pos: p,
            button,
            pressed: b,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, c, vec![pressed(from, true)]);
        frame(ctx, c, vec![Event::PointerMoved(to)]);
        frame(ctx, c, vec![pressed(to, false)]);
    }
    #[test]
    fn both_model_types_respond_to_pointer_gestures_in_native_ui() {
        for kind in [Kind::Solid, Kind::Circuit] {
            let scene = || Scene {
                kind,
                objects: Default::default(),
            };
            let mut c = Canvas::new(Pair::new([scene(), scene()]));
            let ctx = egui::Context::default();
            frame(&ctx, &mut c, vec![]);
            let yaw = c.camera.yaw;
            drag(&ctx, &mut c, PointerButton::Primary);
            if kind == Kind::Solid {
                assert_ne!(c.camera.yaw, yaw);
                assert_eq!(c.camera.pan, Vec2::ZERO);
                drag(&ctx, &mut c, PointerButton::Secondary);
            } else {
                assert_eq!(c.camera.yaw, yaw);
            }
            assert!(c.camera.pan.length() > 10.);
            frame(
                &ctx,
                &mut c,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., 60.),
                    modifiers: Modifiers::NONE,
                }],
            );
            assert!(c.camera.zoom > 1.0);
        }
    }
}
