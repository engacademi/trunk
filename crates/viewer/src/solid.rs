//! Orthographic depth buffer for scene triangles. One cached viewport per revision.
use super::{
    canvas::Transform,
    scene::{dot, normal, outlines, Edge, Scene, Shape},
};
use egui::{self, Color32, Rect, TextureHandle};
#[derive(Default)]
pub struct FrameBuffer {
    cache: Option<(Transform, Rect, TextureHandle)>,
    edges: Vec<Edge>,
}
const PIXEL_VISITS: f64 = 9_000_000.0;
/// More samples than this in one picture take longer than the eye forgives while a model is turned.
const SAMPLES: f32 = 2_400_000.;

fn bounded_scale(view_scale: f32, area: f64, perimeter: f64, faces: usize) -> f32 {
    // A rounded, clipped triangle box has at most (w*s+2)*(h*s+2)
    // candidate pixels. This also bounds long, nearly zero-area triangles.
    let mut scale = f64::from(view_scale).min((PIXEL_VISITS / area.max(1.)).sqrt());
    while area * scale * scale + perimeter * scale + 4. * faces as f64 > PIXEL_VISITS {
        scale *= 0.8;
    }
    scale as f32
}
/// The website's green for a body without a material, and the lines around its faces.
const BODY: [f32; 3] = [140., 188., 158.];
const EDGE: Color32 = Color32::from_rgb(38, 82, 58);

impl FrameBuffer {
    /// Find the edges of a scene once. Large meshes need some time for it, so this belongs to where they are read.
    pub fn prepare(scene: &Scene) -> Self {
        let surfaces = scene.objects.values().filter_map(|o| match &o.shape {
            Shape::Surface(faces) => Some(outlines(faces)),
            _ => None,
        });
        Self {
            cache: None,
            edges: surfaces.flatten().collect(),
        }
    }

    pub fn paint(&mut self, p: &egui::Painter, t: &Transform, s: &Scene, r: Rect) {
        let density = p.ctx().pixels_per_point();
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|(old, rect, _)| old == t && *rect == r);
        if !fresh {
            let image = self.draw(t, s, r, density);
            let texture = p
                .ctx()
                .load_texture("Trunk model", image, egui::TextureOptions::LINEAR);
            self.cache = Some((*t, r, texture));
        }
        if let Some((_, _, texture)) = &self.cache {
            let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
            p.image(texture.id(), r, whole, Color32::WHITE);
        }
    }

    fn draw(&self, t: &Transform, s: &Scene, r: Rect, density: f32) -> egui::ColorImage {
        // Keep transient buffers and texture uploads bounded on high-DPI monitors.
        let mut projected_work = 0.0_f64;
        let mut perimeter = 0.0_f64;
        let mut count = 0;
        for face in faces(s) {
            let [a, b, c] = face.map(|q| t.pos(q));
            let extent = Rect::from_two_pos(a, b)
                .union(Rect::from_two_pos(b, c))
                .intersect(r);
            projected_work += f64::from(extent.width().max(0.) * extent.height().max(0.));
            perimeter += 2. * f64::from(extent.width().max(0.) + extent.height().max(0.));
            count += 1;
        }
        // Two samples for each pixel of the screen in both directions, as long as that is not too much work.
        let view_scale = (density * 2.).min((SAMPLES / (r.width() * r.height()).max(1.)).sqrt());
        let scale = bounded_scale(view_scale, projected_work, perimeter, count);
        let w = (r.width() * scale).round().max(1.) as usize;
        let h = (r.height() * scale).round().max(1.) as usize;
        let mut z = vec![f32::NEG_INFINITY; w * h];
        let mut pixels = vec![Color32::TRANSPARENT; w * h];
        const LIGHT: [f32; 3] = [-0.40, -0.45, 0.8];
        for face in faces(s) {
            let points = face.map(|q| {
                let screen = (t.pos(q) - r.min) * scale;
                [screen.x, screen.y, dot(q, t.axes[2])]
            });
            let mut n = normal(*face);
            // Meshes come with faces that look the wrong way.
            if dot(n, t.axes[2]) < 0. {
                n = n.map(|v| -v);
            }
            let light = 0.70 + 0.24 * dot(n, LIGHT).max(0.) + 0.13 * dot(n, t.axes[2]).max(0.);
            let [red, green, blue] = BODY.map(|c| (c * light).clamp(0., 255.) as u8);
            triangle(
                &mut pixels,
                &mut z,
                w,
                h,
                points,
                Color32::from_rgb(red, green, blue),
            );
        }
        let depth = s
            .objects
            .values()
            .map(|o| o.shape.bounds())
            .fold(0_f32, |most, b| most.max(b.span()));
        let half = (scale * 0.55).max(0.5);
        for edge in &self.edges {
            // Creases always, and the rim of a round face where it turns away.
            let visible = edge.adjacent.is_none_or(|n| {
                dot(n, edge.normal) < 0.88 || dot(edge.normal, t.axes[2]) * dot(n, t.axes[2]) <= 0.
            });
            if visible {
                let ends = edge.ends.map(|q| {
                    let screen = (t.pos(q) - r.min) * scale;
                    [screen.x, screen.y, dot(q, t.axes[2]) + depth * 0.004]
                });
                segment(&mut pixels, &z, w, h, ends, half);
            }
        }
        egui::ColorImage {
            size: [w, h],
            pixels,
        }
    }
}

fn faces(s: &Scene) -> impl Iterator<Item = &super::scene::Triangle> {
    s.objects.values().flat_map(|o| match &o.shape {
        Shape::Surface(faces) => faces.as_slice(),
        _ => &[],
    })
}

/// A line that hides behind the faces in front of it.
fn segment(
    pixels: &mut [Color32],
    depth: &[f32],
    w: usize,
    h: usize,
    [a, b]: [[f32; 3]; 2],
    half: f32,
) {
    let long = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
    if !long.is_finite() || long > 20_000. {
        return;
    }
    let steps = long.ceil().max(1.) as usize;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let at = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let (left, right) = ((at[0] - half).round(), (at[0] + half).round());
        let (top, bottom) = ((at[1] - half).round(), (at[1] + half).round());
        if right < 0. || bottom < 0. || left >= w as f32 || top >= h as f32 {
            continue;
        }
        for y in top.max(0.) as usize..=(bottom as usize).min(h - 1) {
            for x in left.max(0.) as usize..=(right as usize).min(w - 1) {
                if at[2] >= depth[y * w + x] {
                    pixels[y * w + x] = EDGE;
                }
            }
        }
    }
}

fn triangle(
    pixels: &mut [Color32],
    depth: &mut [f32],
    w: usize,
    h: usize,
    pts: [[f32; 3]; 3],
    col: Color32,
) {
    let [a, b, c] = pts;
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 0.00001 {
        return;
    }
    let x0 = (a[0].min(b[0]).min(c[0]).floor() as i64).clamp(0, w as i64) as usize;
    let x1 = (a[0].max(b[0]).max(c[0]).ceil() as i64).clamp(0, w as i64) as usize;
    let y0 = (a[1].min(b[1]).min(c[1]).floor() as i64).clamp(0, h as i64) as usize;
    let y1 = (a[1].max(b[1]).max(c[1]).ceil() as i64).clamp(0, h as i64) as usize;
    let (ux, uy, vx, vy) = (
        (c[1] - a[1]) / area,
        (a[0] - c[0]) / area,
        (a[1] - b[1]) / area,
        (b[0] - a[0]) / area,
    );
    for y in y0..y1 {
        let offset = y as f32 + 0.5 - a[1];
        let start = x0 as f32 + 0.5 - a[0];
        let mut u = start * ux + offset * uy;
        let mut v = start * vx + offset * vy;
        for x in x0..x1 {
            if u >= -0.00001 && v >= -0.00001 && u + v <= 1.00001 {
                let d = a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]);
                let i = y * w + x;
                if d > depth[i] {
                    depth[i] = d;
                    pixels[i] = col;
                }
            }
            u += ux;
            v += vx;
        }
    }
}

#[cfg(test)]
#[path = "../../../validation/overlap.rs"]
mod qualification;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_limit_bounds_overlapping_and_needle_thin_faces() {
        for (w, h) in [(800., 600.), (800., 0.0001)] {
            let n = 32_000;
            let s = f64::from(bounded_scale(
                1.25,
                w * h * n as f64,
                2. * (w + h) * n as f64,
                n,
            ));
            assert!((w * s + 2.) * (h * s + 2.) * n as f64 <= PIXEL_VISITS);
        }
    }
    #[test]
    fn overlapping_faces_use_depth_per_pixel() {
        let mut pixels = vec![Color32::TRANSPARENT; 100];
        let mut z = vec![f32::NEG_INFINITY; 100];
        let red = Color32::RED;
        let blue = Color32::BLUE;
        triangle(
            &mut pixels,
            &mut z,
            10,
            10,
            [[0., 0., 0.], [10., 0., 8.], [0., 10., 0.]],
            red,
        );
        triangle(
            &mut pixels,
            &mut z,
            10,
            10,
            [[0., 0., 3.], [10., 0., 3.], [0., 10., 3.]],
            blue,
        );
        assert_eq!(pixels[11], blue);
        assert_eq!(pixels[17], red);
    }
}
