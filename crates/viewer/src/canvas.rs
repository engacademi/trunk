//! One drawing or model, or two versions of it with one camera, what changed marked in both, and the list of it.
use super::{
    art::{Form, Mark, Sides, Words},
    scene::{dot, Bounds, Delta, Kind, Pair, Point, Scene, Shape},
    table::{Row, Table},
    theme::{self, Icon, Names, Version},
};
use egui::{
    self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
use std::collections::BTreeMap;

const INK: Color32 = Color32::from_rgb(44, 68, 58);
const FIELD: Color32 = Color32::from_rgb(248, 251, 246);
const TITLE: f32 = 29.;
const TOOLS: f32 = 44.;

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
        self.zoom = (old * step).clamp(0.1, 400.);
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
        let pad = if kind == Kind::Circuit { 44. } else { 30. };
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
    fn rect(&self, bounds: Bounds) -> Rect {
        Rect::from_two_pos(self.pos(bounds.min), self.pos(bounds.max))
    }
}

pub struct Canvas {
    pub pair: Pair,
    table: Table,
    /// Which of the two versions exist. One alone gets the whole place.
    present: [bool; 2],
    frames: [super::solid::FrameBuffer; 2],
    camera: Camera,
    fitted_extent: [f32; 2],
    home: Camera,
    before_focus: Option<Camera>,
    pub overlay: bool,
    pub selected: Option<usize>,
    /// Boards have two sides.
    board: bool,
    sides: Sides,
}

impl Canvas {
    pub fn new(pair: Pair) -> Self {
        Self::of(pair, [true, true])
    }

    pub fn of(pair: Pair, present: [bool; 2]) -> Self {
        let kind = pair.scenes[0].kind;
        let mut home = Camera::fit(pair.bounds);
        let axes = home.basis(kind);
        let mut projection = Bounds::default();
        for scene in &pair.scenes {
            // A note far away from the circuit would make everything else small.
            let parts = scene.objects.values().any(|o| !o.layout);
            for obj in scene.objects.values().filter(|o| !o.layout || !parts) {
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
        let rows = if present == [true, true] {
            pair.deltas.iter().map(row).collect()
        } else {
            Vec::new()
        };
        let board = pair.scenes.iter().any(Scene::is_board);
        Self {
            camera: home.clone(),
            table: Table::new(rows),
            home,
            before_focus: None,
            fitted_extent,
            frames: pair
                .scenes
                .each_ref()
                .map(super::solid::FrameBuffer::prepare),
            pair,
            present,
            overlay: false,
            selected: None,
            board,
            sides: Sides::Both,
        }
    }

    pub fn focus(&mut self, i: usize) {
        let area = self.pair.deltas[i].bounds;
        self.before_focus.get_or_insert_with(|| self.camera.clone());
        self.selected = Some(i);
        self.camera.center = area.center();
        self.camera.pan = Vec2::ZERO;
        let most = if self.pair.scenes[0].kind == Kind::Solid {
            8.
        } else {
            6.
        };
        self.camera.zoom = (self.pair.bounds.span() / area.span() * 0.4).clamp(1.1, most);
    }
    pub fn leave_focus(&mut self) {
        self.selected = None;
        if let Some(view) = self.before_focus.take() {
            self.camera = view;
        }
    }
    fn fit(&mut self) {
        self.leave_focus();
        self.camera = self.home.clone();
    }

    pub fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        ui.spacing_mut().item_spacing.y = 0.;
        self.tools(ui);
        let compared = self.present == [true, true];
        let list = if compared {
            self.table.height((height - TOOLS) * 0.42)
        } else {
            0.
        };
        let (area, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), (height - TOOLS - list).max(90.)),
            Sense::hover(),
        );
        let panes: Vec<(usize, Rect)> = match self.present {
            [true, false] => vec![(0, area)],
            [false, true] => vec![(1, area)],
            _ if self.overlay => vec![(0, area)],
            _ => {
                let (left, right) = area.split_left_right_at_x(area.center().x.round());
                vec![(0, left), (1, right.with_min_x(right.left() + 1.))]
            }
        };
        for (n, pane) in &panes {
            let field = if compared {
                pane.with_min_y(pane.top() + TITLE)
            } else {
                *pane
            };
            self.react(ui, *n, field);
        }
        for (n, pane) in panes {
            let title = Rect::from_min_size(pane.min, vec2(pane.width(), TITLE));
            let field = if compared {
                pane.with_min_y(title.bottom())
            } else {
                pane
            };
            if compared && self.overlay {
                theme::pane_titles(ui, title, names.title);
            } else if compared {
                theme::pane_title(
                    ui,
                    title,
                    [Version::Left, Version::Right][n],
                    names.title[n],
                );
            }
            self.paint(ui, n, field);
        }
        ui.painter().hline(
            area.x_range(),
            area.bottom(),
            Stroke::new(1.0_f32, theme::LINE),
        );
        if compared {
            let place = Rect::from_min_size(area.left_bottom(), vec2(area.width(), list));
            let mut below = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("list"));
            match self.table.show(&mut below, names, self.selected, list) {
                Some(row) if self.selected == Some(row) => self.leave_focus(),
                Some(row) => self.focus(row),
                None => {}
            }
            ui.allocate_rect(place, Sense::hover());
        }
    }

    fn tools(&mut self, ui: &mut Ui) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOOLS), Sense::hover());
        let inner = bar.shrink2(vec2(12., 6.));
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        left.spacing_mut().item_spacing.x = 8.;
        if self.present == [true, true] {
            theme::switch(
                &mut left,
                &mut self.overlay,
                &[(false, "Side by side"), (true, "On top of each other")],
            );
        }
        if self.board {
            theme::switch(
                &mut left,
                &mut self.sides,
                &[
                    (Sides::Both, "Both sides"),
                    (Sides::Front, "Front"),
                    (Sides::Back, "Back"),
                ],
            );
        }
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right.spacing_mut().item_spacing.x = 5.;
        if theme::icon_button(&mut right, Icon::Fit, "Show all of it").clicked() {
            self.fit();
        }
        if theme::icon_button(&mut right, Icon::ZoomIn, "Closer").clicked() {
            self.camera.zoom_at(Vec2::ZERO, 1.3);
        }
        if theme::icon_button(&mut right, Icon::ZoomOut, "Further away").clicked() {
            self.camera.zoom_at(Vec2::ZERO, 1. / 1.3);
        }
    }

    /// The pointer turns, moves and zooms both versions at once.
    fn react(&mut self, ui: &mut Ui, n: usize, field: Rect) {
        let kind = self.pair.scenes[0].kind;
        let response = ui.interact(
            field,
            ui.id().with(("model-camera", n)),
            Sense::click_and_drag(),
        );
        let delta = ui.input(|i| i.pointer.delta());
        let sideways = response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle);
        if sideways
            || response.dragged() && (kind == Kind::Circuit || ui.input(|i| i.modifiers.shift))
        {
            self.camera.pan += delta;
        } else if response.dragged() && kind == Kind::Solid {
            self.camera.yaw += delta.x * 0.01;
            self.camera.pitch = (self.camera.pitch + delta.y * 0.01).clamp(-1.55, 1.55);
        }
        if response.hovered() {
            let (wheel, pinch) = ui.input(|i| (i.raw_scroll_delta.y, i.zoom_delta()));
            if wheel != 0. || pinch != 1. {
                let pivot = response.hover_pos().unwrap_or(field.center()) - field.center();
                self.camera
                    .zoom_at(pivot, (wheel * 0.006).clamp(-1., 1.).exp() * pinch);
            }
        }
        if response.double_clicked() {
            self.fit();
        } else if response.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let view = Transform::new(&self.camera, self.fitted_extent, kind, field);
                match self.hit(ui, &view, n, pos) {
                    Some(Some(difference)) if self.selected != Some(difference) => {
                        self.focus(difference)
                    }
                    Some(_) => {}
                    None => self.leave_focus(),
                }
            }
        }
        response.on_hover_cursor(egui::CursorIcon::Grab);
    }

    /// What is at a place: nothing, something, or something that changed.
    fn hit(&self, ui: &Ui, view: &Transform, n: usize, pos: Pos2) -> Option<Option<usize>> {
        let scenes: &[usize] = if self.overlay {
            &[1, 0]
        } else if n == 0 {
            &[0]
        } else {
            &[1]
        };
        for &scene in scenes {
            let changed = self.pair.deltas.iter().enumerate().find(|(_, d)| {
                let thing = self.pair.scenes[scene].objects.get(&d.id);
                thing.is_some_and(|thing| {
                    hit_object(
                        ui.painter(),
                        view,
                        &self.pair.scenes[scene],
                        &thing.shape,
                        pos,
                    )
                })
            });
            if let Some((number, _)) = changed {
                return Some(Some(number));
            }
            if self.pair.scenes[scene]
                .objects
                .values()
                .any(|o| hit_object(ui.painter(), view, &self.pair.scenes[scene], &o.shape, pos))
            {
                return Some(None);
            }
        }
        None
    }

    fn paint(&mut self, ui: &Ui, n: usize, field: Rect) {
        let kind = self.pair.scenes[0].kind;
        let p = ui.painter_at(field.intersect(ui.clip_rect()));
        p.rect_filled(field, 0, FIELD);
        dots(&p, field);
        let view = Transform::new(&self.camera, self.fitted_extent, kind, field);
        let scenes = &self.pair.scenes;
        let both = if self.overlay {
            [true, true]
        } else {
            [n == 0, n == 1]
        };
        let letters = [0, 1].map(|side| {
            if kind == Kind::Circuit && both[side] {
                lettering(&p, &view, &scenes[side], self.sides, field)
            } else {
                vec![]
            }
        });
        match kind {
            Kind::Solid => self.frames[n].paint(&p, &view, &scenes[n], field),
            Kind::Circuit if self.overlay => {
                // What is the same is drawn once and pale, so that the two colors stand out.
                draw_ground(&p, &view, &scenes[1], field);
                draw_flat(&p, &view, &scenes[1], &letters[1], self.sides, field, 0.45);
            }
            Kind::Circuit => {
                draw_ground(&p, &view, &scenes[n], field);
                for (number, delta) in self.pair.deltas.iter().enumerate() {
                    self.halo(
                        &p,
                        &view,
                        n,
                        delta,
                        &letters[n],
                        self.selected == Some(number),
                    );
                }
                draw_flat(&p, &view, &scenes[n], &letters[n], self.sides, field, 1.);
            }
        }
        let compared = self.present == [true, true];
        for (number, delta) in self.pair.deltas.iter().enumerate().filter(|_| compared) {
            let chosen = self.selected == Some(number);
            for side in (0..2).filter(|&s| both[s]) {
                if kind == Kind::Solid || self.overlay {
                    if self.selected.is_none() || chosen {
                        outline(
                            &p,
                            &view,
                            &scenes[side],
                            delta,
                            &letters[side],
                            side,
                            chosen,
                        );
                    }
                } else if chosen {
                    if let Some(thing) = scenes[side].objects.get(&delta.id) {
                        let around = view.rect(thing.shape.bounds()).expand(7.);
                        p.rect_stroke(
                            around,
                            6,
                            Stroke::new(2.2_f32, [Version::Left, Version::Right][side].line()),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
        }
        if scenes[n].objects.is_empty() && !self.overlay {
            p.text(
                field.center(),
                Align2::CENTER_CENTER,
                "Nothing here in this version",
                theme::plain(14.),
                INK,
            );
        }
    }

    /// A glow under whatever changed, in the color of its version.
    fn halo(
        &self,
        p: &Painter,
        view: &Transform,
        side: usize,
        delta: &Delta,
        letters: &[Line],
        chosen: bool,
    ) {
        let scene = &self.pair.scenes[side];
        let version = [Version::Left, Version::Right][side];
        let Some(thing) = scene
            .objects
            .get(&delta.id)
            .filter(|_| self.present == [true, true])
        else {
            return;
        };
        let color = if chosen {
            version.strong()
        } else {
            version.strong().gamma_multiply(0.75)
        };
        if let Shape::Flat {
            marks,
            words,
            bounds,
        } = &thing.shape
        {
            let few = words.is_empty() && marks.len() <= 2;
            if few {
                for mark in &scene.art.marks[marks.start as usize..marks.end as usize] {
                    let line: Vec<Pos2> = mark
                        .points
                        .iter()
                        .map(|p| view.pos([p[0], p[1], 0.]))
                        .collect();
                    let width = (mark.width * view.pixels).max(1.) + 10.;
                    round_line(p, line, Stroke::new(width, color));
                }
                return;
            }
            let around = letters[words.start as usize..words.end as usize]
                .iter()
                .flatten()
                .fold(view.rect(*bounds), |all, (place, _)| all.union(*place));
            p.rect_filled(around.expand(6.), 6, color);
        } else {
            let mut around = view.rect(thing.shape.bounds()).expand(7.);
            if let Shape::Symbol { .. } = &thing.shape {
                around.min.y -= 16.;
            }
            p.rect_filled(around, 6, color);
        }
    }
}

fn row(delta: &Delta) -> Row {
    let about = |words: &Delta| {
        let known: Vec<&str> = words
            .properties
            .iter()
            .filter_map(|p| p.split_once("  "))
            .map(|(_, value)| value)
            .filter(|v| !v.is_empty())
            .take(2)
            .collect();
        if known.is_empty() {
            "there".to_owned()
        } else {
            known.join(", ")
        }
    };
    let values = match (&delta.values, delta.what.as_str()) {
        (Some([before, after]), _) => [Some(before.clone()), Some(after.clone())],
        (None, "Removed") => [Some(about(delta)), None],
        (None, "Added") => [None, Some(about(delta))],
        (None, _) => [Some(String::from("so")), Some(String::from("another way"))],
    };
    Row {
        item: delta.label.clone(),
        what: delta.what.clone(),
        values,
        layout: delta.layout,
    }
}

fn dots(p: &Painter, field: Rect) {
    let mut x = field.left() + 10.;
    while x < field.right() {
        let mut y = field.top() + 10.;
        while y < field.bottom() {
            p.circle_filled(pos2(x, y), 0.7, Color32::from_rgb(214, 226, 211));
            y += 20.;
        }
        x += 20.;
    }
}

fn near_line(points: &[Pos2], pos: Pos2, within: f32) -> bool {
    points.windows(2).any(|edge| {
        let direction = edge[1] - edge[0];
        let fraction = ((pos - edge[0]).dot(direction) / direction.length_sq().max(f32::EPSILON))
            .clamp(0., 1.);
        pos.distance(edge[0] + fraction * direction) <= within
    })
}

fn inside(triangle: [Pos2; 3], pos: Pos2) -> bool {
    let [a, b, c] = triangle;
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let area = cross(b - a, c - a);
    if area.abs() < 0.0001 {
        return false;
    }
    let (u, v) = (cross(b - a, pos - a) / area, cross(pos - a, c - a) / area);
    u >= 0. && v >= 0. && u + v <= 1.
}

/// Picking happens on a completed click only. Turning and moving do no such work.
fn hit_object(p: &Painter, view: &Transform, scene: &Scene, shape: &Shape, pos: Pos2) -> bool {
    match shape {
        Shape::Surface(triangles) => triangles
            .iter()
            .any(|t| inside(t.map(|q| view.pos(q)), pos)),
        Shape::Wire(line) => near_line(
            &line.iter().map(|q| view.pos(*q)).collect::<Vec<_>>(),
            pos,
            5.,
        ),
        Shape::Symbol {
            center, caption, ..
        } => {
            let b = shape.bounds();
            let label = p.layout_no_wrap(caption.to_string(), caption_font(view), INK);
            let above = view.pos([center[0], b.min[1], 0.]) - vec2(0., 3.);
            view.rect(b).expand(5.).contains(pos)
                || Align2::CENTER_BOTTOM
                    .anchor_size(above, label.size())
                    .contains(pos)
        }
        Shape::Flat {
            bounds,
            marks,
            words,
        } => {
            if !view.rect(*bounds).expand(6.).contains(pos) {
                return false;
            }
            !words.is_empty()
                || scene.art.marks[marks.start as usize..marks.end as usize]
                    .iter()
                    .any(|mark| {
                        let line: Vec<Pos2> = mark
                            .points
                            .iter()
                            .map(|q| view.pos([q[0], q[1], 0.]))
                            .collect();
                        match &mark.form {
                            Form::Area(corners) => corners
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .any(|t| inside([0, 1, 2].map(|i| line[t[i] as usize]), pos)),
                            _ => near_line(&line, pos, mark.width * view.pixels / 2. + 4.),
                        }
                    })
        }
    }
}

fn caption_font(view: &Transform) -> FontId {
    FontId::proportional((13. * view.pixels.sqrt()).clamp(10., 19.))
}

fn round_line(p: &Painter, line: Vec<Pos2>, stroke: Stroke) {
    if stroke.width > 3. {
        for end in [line.first(), line.last()].into_iter().flatten() {
            p.circle_filled(*end, stroke.width / 2., stroke.color);
        }
    }
    if line.len() > 1 {
        p.add(egui::Shape::line(line, stroke));
    }
}

/// The board itself or the sheet, under the glow of what changed.
fn draw_ground(p: &Painter, view: &Transform, scene: &Scene, field: Rect) {
    for mark in scene
        .art
        .order
        .iter()
        .map(|&n| &scene.art.marks[n as usize])
        .filter(|m| m.ink.is_ground())
    {
        draw_mark(p, view, mark, field.expand(4.), mark.ink.color());
    }
}

/// Everything else of a flat scene, the lowest first. `strength` below 1 makes it pale.
fn draw_flat(
    p: &Painter,
    view: &Transform,
    scene: &Scene,
    letters: &[Line],
    sides: Sides,
    field: Rect,
    strength: f32,
) {
    let seen = field.expand(4.);
    for &number in &scene.art.order {
        let mark = &scene.art.marks[number as usize];
        if mark.ink.is_on(sides) && !mark.ink.is_ground() {
            draw_mark(
                p,
                view,
                mark,
                seen,
                mark.ink.color().gamma_multiply(strength),
            );
        }
    }
    for (words, line) in scene.art.words.iter().zip(letters) {
        draw_words(
            p,
            words,
            *line,
            seen,
            words.ink.color().gamma_multiply(strength),
        );
    }
    for object in scene.objects.values() {
        if let Shape::Wire(line) = &object.shape {
            let line: Vec<Pos2> = line.iter().map(|v| view.pos(*v)).collect();
            round_line(
                p,
                line,
                Stroke::new(
                    1.6_f32,
                    Color32::from_rgb(70, 128, 92).gamma_multiply(strength),
                ),
            );
        }
    }
    for object in scene.objects.values() {
        if let Shape::Symbol {
            center,
            lines,
            caption,
        } = &object.shape
        {
            for line in lines {
                round_line(
                    p,
                    line.iter().map(|v| view.pos(*v)).collect(),
                    Stroke::new(1.9_f32, INK.gamma_multiply(strength)),
                );
            }
            let top = object.shape.bounds().min[1];
            p.text(
                view.pos([center[0], top, 0.]) - vec2(0., 3.),
                Align2::CENTER_BOTTOM,
                caption,
                caption_font(view),
                INK.gamma_multiply(strength),
            );
        }
    }
}

fn draw_mark(p: &Painter, view: &Transform, mark: &Mark, seen: Rect, color: Color32) {
    let line: Vec<Pos2> = mark
        .points
        .iter()
        .map(|q| view.pos([q[0], q[1], 0.]))
        .collect();
    let around = Rect::from_points(&line).expand(mark.width * view.pixels);
    if !around.intersects(seen) {
        return;
    }
    let width = (mark.width * view.pixels).max(1.1);
    match &mark.form {
        Form::Line => round_line(p, line, Stroke::new(width, color)),
        Form::Loop => {
            p.add(egui::Shape::closed_line(line, Stroke::new(width, color)));
        }
        Form::Area(corners) => {
            // Smaller than a pixel or two, a filled shape is a spot.
            if around.width().max(around.height()) < 2.5 {
                p.rect_filled(around, 0, color);
                return;
            }
            let mut mesh = egui::Mesh::default();
            mesh.vertices
                .extend(line.iter().map(|&pos| egui::epaint::Vertex {
                    pos,
                    uv: egui::epaint::WHITE_UV,
                    color,
                }));
            mesh.indices.extend_from_slice(corners);
            p.add(mesh);
            // Triangles have hard edges. A thin line around them makes the edge smooth.
            p.add(egui::Shape::closed_line(line, Stroke::new(1.0_f32, color)));
        }
    }
}

const FEW_WORDS: usize = 60;
const READABLE: f32 = 10.5;

/// Where one of the words of a scene stands in the window, and how large its letters are. None when it is not drawn.
type Line = Option<(Rect, f32)>;

/// The few words of a small circuit stay readable when all of it is shown. They are then larger than in the drawing and
/// need more room than it gave them: a line that would cover another one moves below or above it, and the border cuts
/// none off whose place is in the window or close to it.
fn lettering(p: &Painter, view: &Transform, scene: &Scene, sides: Sides, field: Rect) -> Vec<Line> {
    let few = scene.art.words.len() <= FEW_WORDS;
    let (inner, mut taken) = (field.shrink(4.), Vec::<Rect>::new());
    let line = |words: &Words| {
        if !words.ink.is_on(sides) {
            return None;
        }
        // Steps of half a point keep the number of different letters small while somebody zooms.
        let drawn = ((words.size * view.pixels * 1.45 * 2.).round() / 2.).min(90.);
        let size = if few { drawn.max(READABLE) } else { drawn };
        if size < 5. {
            return None;
        }
        let at = view.pos([words.at[0], words.at[1], 0.]);
        let long = letters(p, words, size).size();
        let room = if words.upright {
            vec2(long.y, long.x)
        } else {
            long
        };
        let mut place =
            Rect::from_min_size(at - room * vec2(words.anchor[0], words.anchor[1]), room);
        if size > drawn {
            if inner.expand(40.).contains(at) {
                place = place.translate(
                    (inner.min - place.min).max(Vec2::ZERO)
                        + (inner.max - place.max).min(Vec2::ZERO),
                );
            }
            let covers = |place: Rect| {
                taken
                    .iter()
                    .find(|other| other.intersects(place.shrink(1.)))
            };
            if let Some(other) = covers(place) {
                let ways = if words.upright {
                    [
                        vec2(other.right() - place.left(), 0.),
                        vec2(other.left() - place.right(), 0.),
                    ]
                } else {
                    [
                        vec2(0., other.bottom() - place.top()),
                        vec2(0., other.top() - place.bottom()),
                    ]
                };
                let free = ways
                    .into_iter()
                    .filter(|way| covers(place.translate(*way)).is_none());
                place = place.translate(
                    free.min_by(|a, b| a.length().total_cmp(&b.length()))
                        .unwrap_or_default(),
                );
            }
            taken.push(place);
        }
        Some((place, size))
    };
    scene.art.words.iter().map(line).collect()
}

fn letters(p: &Painter, words: &Words, size: f32) -> std::sync::Arc<egui::Galley> {
    p.layout_no_wrap(
        words.text.clone(),
        FontId::proportional(size),
        Color32::PLACEHOLDER,
    )
}

fn draw_words(p: &Painter, words: &Words, line: Line, seen: Rect, color: Color32) {
    let Some((place, size)) = line.filter(|(place, _)| place.intersects(seen)) else {
        return;
    };
    // Words that run up are turned a quarter against the clock around their own top left corner.
    let (corner, turn) = if words.upright {
        (place.left_bottom(), -std::f32::consts::FRAC_PI_2)
    } else {
        (place.min, 0.)
    };
    p.add(egui::epaint::TextShape::new(corner, letters(p, words, size), color).with_angle(turn));
}

/// What changed on one side, drawn over the picture in the color of its version.
fn outline(
    p: &Painter,
    view: &Transform,
    scene: &Scene,
    delta: &Delta,
    letters: &[Line],
    side: usize,
    chosen: bool,
) {
    let Some(object) = scene.objects.get(&delta.id) else {
        return;
    };
    let color = [Version::Left, Version::Right][side].line();
    let stroke = Stroke::new(if chosen { 3.0_f32 } else { 2.0_f32 }, color);
    match &object.shape {
        Shape::Surface(_) => {
            for edge in &delta.outlines[side] {
                if edge.adjacent.is_none_or(|n| {
                    dot(n, edge.normal) < 0.85
                        || dot(edge.normal, view.axes[2]) * dot(n, view.axes[2]) <= 0.
                }) {
                    p.line_segment(edge.ends.map(|v| view.pos(v)), stroke);
                }
            }
        }
        Shape::Wire(line) => round_line(p, line.iter().map(|v| view.pos(*v)).collect(), stroke),
        Shape::Symbol { lines, .. } => {
            for line in lines {
                round_line(p, line.iter().map(|v| view.pos(*v)).collect(), stroke);
            }
        }
        Shape::Flat { marks, words, .. } => {
            for mark in &scene.art.marks[marks.start as usize..marks.end as usize] {
                draw_mark(
                    p,
                    view,
                    mark,
                    Rect::EVERYTHING,
                    if matches!(mark.form, Form::Area(_)) {
                        color.gamma_multiply(0.45)
                    } else {
                        color
                    },
                );
            }
            let range = words.start as usize..words.end as usize;
            for (words, line) in scene.art.words[range.clone()].iter().zip(&letters[range]) {
                draw_words(p, words, *line, Rect::EVERYTHING, color);
            }
        }
    }
}

/// Differences whose names come from one source can point at things that another one drew: circuits are compared by
/// what the website keeps, and drawn as KiCad shows them.
pub fn point_at(pair: &mut Pair, deltas: Vec<Delta>) {
    let by_label: BTreeMap<&str, &str> = pair
        .scenes
        .iter()
        .flat_map(|s| s.objects.iter())
        .map(|(id, o)| (o.label.as_str(), id.as_str()))
        .collect();
    let drawn: Vec<Delta> = deltas
        .into_iter()
        .map(|mut delta| {
            if let Some(id) = by_label.get(delta.label.as_str()) {
                delta.id = (*id).to_owned();
                let mut bounds = Bounds::default();
                for thing in pair.scenes.iter().filter_map(|s| s.objects.get(&delta.id)) {
                    let b = thing.shape.bounds();
                    bounds.include(b.min);
                    bounds.include(b.max);
                }
                delta.bounds = bounds;
            } else {
                delta.bounds = pair.bounds;
            }
            delta
        })
        .collect();
    // Moved wires are only in the drawing. They still belong at the end of the list.
    let moved = std::mem::take(&mut pair.deltas)
        .into_iter()
        .filter(|d| d.layout);
    pair.deltas = drawn.into_iter().chain(moved).collect();
}

#[cfg(test)]
#[path = "canvas_checks.rs"]
mod checks;
