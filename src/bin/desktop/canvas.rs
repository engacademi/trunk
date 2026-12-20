//! Synchronized cameras and visual differences for immutable model revisions.
use super::scene::{dot, Bounds, Delta, Kind, Pair, Point, Scene, Shape};
use super::theme::{self, Icon};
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
    #[cfg(test)]
    all_rows_for_benchmark: bool,
    pub pair: Pair,
    frames: [super::solid::FrameBuffer; 2],
    camera: Camera,
    fitted_extent: [f32; 2],
    home: Camera,
    before_focus: Option<Camera>,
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
            #[cfg(test)]
            all_rows_for_benchmark: false,
            home,
            before_focus: None,
            fitted_extent,
            frames: Default::default(),
            pair,
            overlay: false,
            selected: None,
        }
    }
    pub fn focus(&mut self, i: usize) {
        let area = self.pair.deltas[i].bounds;
        self.before_focus.get_or_insert_with(|| self.camera.clone());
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
    pub(super) fn leave_focus(&mut self) {
        self.selected = None;
        if let Some(view) = self.before_focus.take() {
            self.camera = view;
        }
    }
    fn fit(&mut self) {
        self.leave_focus();
        self.camera = self.home.clone();
    }
    pub fn show(&mut self, ui: &mut egui::Ui, branches: [(&str, &str); 2], height: f32) {
        let kind = self.pair.scenes[0].kind;
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.selectable_value(&mut self.overlay, false, "Side by side");
                    ui.selectable_value(&mut self.overlay, true, "Overlay")
                        .on_hover_text(
                            "Show the original surface with changed outlines from both branches",
                        );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, Icon::Fit, "Fit to view").clicked() {
                            self.fit();
                        }
                        if theme::icon_button(ui, Icon::ZoomIn, "Zoom in").clicked() {
                            self.camera.zoom_at(Vec2::ZERO, 1.25)
                        }
                        if theme::icon_button(ui, Icon::ZoomOut, "Zoom out").clicked() {
                            self.camera.zoom_at(Vec2::ZERO, 0.8)
                        }
                    });
                })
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
            if self.selected.is_some() && response.clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    let tr = Transform::new(&self.camera, self.fitted_extent, kind, *r);
                    let hit = hit_scene(ui.painter(), &tr, &self.pair.scenes[i], pos)
                        || (self.overlay
                            && self.pair.deltas.iter().enumerate().any(|(n, delta)| {
                                self.selected == Some(n)
                                    && hit_outline(&tr, &self.pair.scenes[1], delta, pos)
                            }));
                    if !hit {
                        self.leave_focus();
                    } else if response.double_clicked() {
                        self.fit();
                    }
                }
            } else if response.double_clicked() {
                self.fit();
            }
            response.on_hover_cursor(egui::CursorIcon::Grab);
        }
        for (i, (pane, r)) in panes.iter().zip(fields).enumerate() {
            let bar = ui.painter_at(*pane);
            bar.rect_filled(*pane, 0, Color32::from_rgb(232, 239, 231));
            if self.overlay {
                let (left, right) = pane.split_left_right_at_fraction(0.5);
                branch_tag(&bar, left, branches[0], "Original · ", BEFORE);
                branch_tag(&bar, right, branches[1], "Changed · ", AFTER);
            } else {
                branch_tag(&bar, *pane, branches[i], "", [BEFORE, AFTER][i]);
            }
            bar.hline(pane.x_range(), r.top(), Stroke::new(1.0_f32, theme::BORDER));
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
                    if self.selected.is_none()
                        && j > 0
                        && std::sync::Arc::ptr_eq(&d.outlines, &self.pair.deltas[j - 1].outlines)
                    {
                        continue;
                    }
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
        ui.painter().hline(
            area.x_range(),
            area.bottom(),
            Stroke::new(1.0_f32, theme::BORDER),
        );
        let mut focus = None;
        let panel = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
            ui.set_min_width(ui.available_width());
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.add_space(14.);
                ui.strong(format!("Differences   {}", self.pair.deltas.len()));
            });
            ui.add_space(3.);
            let expanded = self
                .selected
                .map_or(0, |i| self.pair.deltas[i].properties.len());
            let expanded = if expanded > 1 { expanded } else { 0 };
            let rows = self.pair.deltas.len() + expanded;
            let height = ui.spacing().interact_size.y.max(32.);
            self.show_difference_rows(ui, height, rows, |ui, visible| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                for row in visible {
                    let (i, property) = difference_row(row, self.selected, expanded);
                    let d = &self.pair.deltas[i];
                    ui.horizontal(|ui| {
                        ui.set_min_height(height);
                        if let Some(property) = property {
                            ui.add_space(24.);
                            let detail = &d.properties[property];
                            ui.add(
                                egui::Label::new(egui::RichText::new(detail).small()).truncate(),
                            )
                            .on_hover_text(detail);
                            return;
                        }
                        ui.add_space(14.);
                        let mut label = egui::text::LayoutJob::default();
                        label.append(
                            &d.label,
                            0.,
                            egui::TextFormat::simple(FontId::proportional(14.), INK),
                        );
                        label.append(
                            &format!(" · {}", d.detail),
                            3.,
                            egui::TextFormat::simple(FontId::proportional(13.), theme::SECONDARY),
                        );
                        if ui
                            .selectable_label(self.selected == Some(i), label)
                            .on_hover_text(format!("{} · {}", d.label, d.detail))
                            .clicked()
                        {
                            focus = Some(i);
                        }
                    });
                }
            });
            ui.add_space(8.);
        });
        if let Some(i) = focus {
            self.focus(i);
        } else if panel.response.clicked() {
            self.leave_focus();
        }
    }
    fn show_difference_rows(
        &self,
        ui: &mut egui::Ui,
        height: f32,
        count: usize,
        draw: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>),
    ) {
        let list = egui::ScrollArea::vertical()
            .id_salt("object-differences")
            .max_height(82.);
        if count <= 2 {
            list.show(ui, |ui| draw(ui, 0..count));
            return;
        }
        #[cfg(test)]
        if self.all_rows_for_benchmark {
            list.show(ui, |ui| draw(ui, 0..count));
            return;
        }
        list.show_rows(ui, height, count, draw);
    }
}

// Selected fields occupy their own display rows while keeping object indices stable.
fn difference_row(row: usize, selected: Option<usize>, expanded: usize) -> (usize, Option<usize>) {
    if let Some(i) = selected.filter(|&s| row > s) {
        let offset = row - i - 1;
        if offset < expanded {
            return (i, Some(offset));
        }
        (row - expanded, None)
    } else {
        (row, None)
    }
}

fn branch_tag(p: &Painter, slot: Rect, branch: (&str, &str), prefix: &str, color: Color32) {
    let y = slot.top() + 14.;
    p.rect_filled(
        Rect::from_center_size(egui::pos2(slot.left() + 14., y), egui::vec2(7., 7.)),
        2,
        color,
    );
    let hash = p.text(
        egui::pos2(slot.right() - 12., y),
        Align2::RIGHT_CENTER,
        &branch.1[..8.min(branch.1.len())],
        FontId::monospace(12.),
        theme::SECONDARY,
    );
    let mut name = egui::text::LayoutJob::simple_singleline(
        format!("{prefix}{}", branch.0),
        FontId::proportional(13.),
        color,
    );
    name.wrap.max_width = (hash.left() - slot.left() - 30.).max(0.);
    name.wrap.max_rows = 1;
    let text = p.layout_job(name);
    p.galley(
        egui::pos2(slot.left() + 24., y - text.size().y / 2.),
        text,
        color,
    );
}

fn near_line(t: &Transform, points: &[Point], pos: Pos2) -> bool {
    points.windows(2).any(|edge| {
        let start = t.pos(edge[0]);
        let direction = t.pos(edge[1]) - start;
        let fraction =
            ((pos - start).dot(direction) / direction.length_sq().max(f32::EPSILON)).clamp(0., 1.);
        pos.distance(start + fraction * direction) <= 4.
    })
}

// Pick only on a completed click. Orbiting, panning and moving the pointer do no picking work.
fn hit_scene(p: &Painter, t: &Transform, scene: &Scene, pos: Pos2) -> bool {
    scene.objects.values().any(|o| match &o.shape {
        Shape::Surface(triangles) => triangles.iter().any(|tri| {
            let [a, b, c] = tri.map(|q| t.pos(q));
            let mut bounds = Rect::from_two_pos(a, b);
            bounds.extend_with(c);
            if !bounds.contains(pos) {
                return false;
            }
            let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
            let area = cross(b - a, c - a);
            if area.abs() < 0.0001 {
                return false;
            }
            let u = cross(b - a, pos - a) / area;
            let v = cross(pos - a, c - a) / area;
            u >= 0. && v >= 0. && u + v <= 1.
        }),
        Shape::Wire(w) => near_line(t, w, pos),
        Shape::Symbol {
            center, caption, ..
        } => {
            let b = o.shape.bounds();
            let label = p.layout_no_wrap(
                caption.to_string(),
                FontId::proportional((13. * t.pixels.sqrt()).clamp(10., 19.)),
                INK,
            );
            Rect::from_two_pos(t.pos(b.min), t.pos(b.max))
                .expand(5.)
                .contains(pos)
                || Align2::CENTER_BOTTOM
                    .anchor_size(
                        t.pos([center[0], b.min[1], 0.]) - egui::vec2(0., 3.),
                        label.size(),
                    )
                    .contains(pos)
        }
    })
}

fn hit_outline(t: &Transform, scene: &Scene, delta: &Delta, pos: Pos2) -> bool {
    let Some(obj) = scene.objects.get(&delta.id) else {
        return false;
    };
    match &obj.shape {
        Shape::Surface(_) => delta.outlines[1].iter().any(|e| near_line(t, &e.ends, pos)),
        Shape::Wire(w) => near_line(t, w, pos),
        Shape::Symbol { .. } => {
            let b = obj.shape.bounds();
            Rect::from_two_pos(t.pos(b.min), t.pos(b.max))
                .expand(6.)
                .contains(pos)
        }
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
    #[test]
    fn expanded_property_rows_preserve_navigation_at_both_ends() {
        for selected in [Some(0), Some(3), Some(9_999), None] {
            let expected = (0..10_000)
                .flat_map(|i| {
                    std::iter::once((i, None)).chain(
                        (0..if selected == Some(i) { 2 } else { 0 }).map(move |n| (i, Some(n))),
                    )
                })
                .collect::<Vec<_>>();
            for (row, &wanted) in expected.iter().enumerate() {
                assert_eq!(difference_row(row, selected, 2), wanted);
            }
        }
    }
    #[test]
    #[ignore = "Release comparison for large difference catalogs; see validation/window-workspace.md"]
    fn measure_large_diff_list() {
        for count in [1, 32, 10_000] {
            let scene = || Scene {
                kind: Kind::Circuit,
                objects: Default::default(),
            };
            let mut pair = Pair::new([scene(), scene()]);
            for i in 0..count {
                pair.deltas.push(Delta {
                    id: i.to_string(),
                    label: format!("Part {i}"),
                    detail: "Changed dimension".into(),
                    properties: vec!["Target 1".into(), "Source 2".into()],
                    bounds: pair.bounds,
                    outlines: Default::default(),
                });
            }
            let mut c = Canvas::new(pair);
            for (mode, full) in [("all", true), ("visible", false)] {
                c.all_rows_for_benchmark = full;
                let ctx = egui::Context::default();
                frame(&ctx, &mut c, vec![]);
                for _ in 0..3 {
                    let start = std::time::Instant::now();
                    frame(&ctx, &mut c, vec![]);
                    println!("{mode}: {count} rows {} us", start.elapsed().as_micros());
                }
            }
        }
    }
    fn frame(ctx: &egui::Context, canvas: &mut Canvas, events: Vec<Event>) -> Rect {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(840., 480.))),
            events,
            ..Default::default()
        };
        let mut field = Rect::NOTHING;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                canvas.show(ui, [("main", "00000000"), ("test", "11111111")], 270.);
                field = ctx
                    .read_response(ui.id().with(("model-camera", 0usize)))
                    .unwrap()
                    .rect;
            });
        });
        field
    }

    fn click(ctx: &egui::Context, c: &mut Canvas, pos: Pos2) {
        frame(ctx, c, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                c,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn blank_click_leaves_focus_without_losing_camera_or_overlay() {
        for kind in [Kind::Solid, Kind::Circuit] {
            let model = |value: &str| Scene {
                kind,
                objects: [(
                    "part".into(),
                    super::super::scene::Object {
                        label: "Part".into(),
                        shape: if kind == Kind::Solid {
                            Shape::Surface(vec![[
                                [-10., -10., 0.],
                                [if value == "1" { 10. } else { 11. }, 0., 0.],
                                [-10., 10., 0.],
                            ]])
                        } else {
                            Shape::Wire(vec![[-10., 0., 0.], [10., 0., 0.]])
                        },
                        properties: [("load".into(), value.into())].into(),
                    },
                )]
                .into(),
            };
            for overlay in [true, false] {
                let ctx = egui::Context::default();
                let mut c = Canvas::new(Pair::new([model("1"), model("2")]));
                c.overlay = overlay;
                c.camera.zoom = 1.17;
                c.camera.pan = egui::vec2(2., 10.);
                c.focus(0);
                let field = frame(&ctx, &mut c, vec![]);
                click(&ctx, &mut c, field.center());
                assert_eq!(c.selected, Some(0), "Clicking the model must keep focus");
                drag(&ctx, &mut c, PointerButton::Primary);
                assert_eq!(c.selected, Some(0), "Dragging blank space must keep focus");
                click(&ctx, &mut c, field.right_top() + egui::vec2(-4., 4.));
                assert!(
                    c.selected.is_none(),
                    "Clicking the canvas background must clear focus"
                );
                assert_eq!(c.camera.zoom, 1.17);
                assert_eq!(c.camera.pan, egui::vec2(2., 10.));
                c.focus(0);
                click(&ctx, &mut c, egui::pos2(810., field.bottom() + 14.));
                assert!(
                    c.selected.is_none(),
                    "Clicking a blank area of the differences panel must clear focus"
                );
                assert_eq!(c.overlay, overlay);
            }
        }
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
