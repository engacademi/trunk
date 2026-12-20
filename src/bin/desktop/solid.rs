//! Orthographic depth buffer for scene triangles. One cached viewport per revision.
use super::{
    canvas::Transform,
    scene::{dot, normal, Scene, Shape},
};
use eframe::egui::{self, Color32, Rect, TextureHandle};
#[derive(Default)]
pub struct FrameBuffer {
    cache: Option<(Transform, Rect, TextureHandle)>,
}
const PIXEL_VISITS: f64 = 6_000_000.0;

fn bounded_scale(view_scale: f32, area: f64, perimeter: f64, faces: usize) -> f32 {
    // A rounded, clipped triangle box has at most (w*s+2)*(h*s+2)
    // candidate pixels. This also bounds long, nearly zero-area triangles.
    let mut scale = f64::from(view_scale).min((PIXEL_VISITS / area.max(1.)).sqrt());
    while area * scale * scale + perimeter * scale + 4. * faces as f64 > PIXEL_VISITS {
        scale *= 0.8;
    }
    scale as f32
}
impl FrameBuffer {
    pub fn paint(&mut self, p: &egui::Painter, t: &Transform, s: &Scene, r: Rect) {
        if !self
            .cache
            .as_ref()
            .is_some_and(|(old, rect, _)| old == t && *rect == r)
        {
            // Keep transient buffers and texture uploads bounded on high-DPI monitors.
            let mut projected_work = 0.0_f64;
            let mut perimeter = 0.0_f64;
            let mut count = 0;
            for object in s.objects.values() {
                if let Shape::Surface(faces) = &object.shape {
                    for face in faces {
                        let [a, b, c] = face.map(|q| t.pos(q));
                        let extent = Rect::from_two_pos(a, b)
                            .union(Rect::from_two_pos(b, c))
                            .intersect(r);
                        projected_work +=
                            f64::from(extent.width().max(0.) * extent.height().max(0.));
                        perimeter +=
                            2. * f64::from(extent.width().max(0.) + extent.height().max(0.));
                        count += 1;
                    }
                }
            }
            let view_scale = (780. / r.width()).min(530. / r.height()).min(1.25);
            let scale = bounded_scale(view_scale, projected_work, perimeter, count);
            let w = (r.width() * scale).round().max(1.) as usize;
            let h = (r.height() * scale).round().max(1.) as usize;
            let mut z = vec![f32::NEG_INFINITY; w * h];
            let mut pixels = vec![Color32::TRANSPARENT; w * h];
            for o in s.objects.values() {
                let Shape::Surface(tris) = &o.shape else {
                    continue;
                };
                for tri in tris {
                    let pts = tri.map(|pt| {
                        let screen = (t.pos(pt) - r.min) * scale;
                        [screen.x, screen.y, dot(pt, t.axes[2])]
                    });
                    let n = normal(*tri);
                    let diffuse = dot(n, [-0.40, -0.45, 0.8]).max(0.);
                    let reflect = (2. * dot(n, [-0.40, -0.45, 0.8]) * dot(n, t.axes[2])
                        - dot([-0.40, -0.45, 0.8], t.axes[2]))
                    .max(0.);
                    let value = (80.
                        + 107. * diffuse
                        + 24. * reflect.powi(12)
                        + 23. * dot(n, t.axes[2]).max(0.))
                    .clamp(60., 229.);
                    let col =
                        Color32::from_rgb(value as u8, (value + 12.) as u8, (value + 11.) as u8);
                    triangle(&mut pixels, &mut z, w, h, pts, col);
                }
            }
            // Light ambient boundary at the object contour.
            for y in 1..h.saturating_sub(1) {
                for x in 1..w.saturating_sub(1) {
                    let i = y * w + x;
                    if z[i].is_finite() && (!z[i - 1].is_finite() || !z[i - w].is_finite()) {
                        let c = pixels[i];
                        pixels[i] = Color32::from_rgb(
                            c.r().saturating_sub(17),
                            c.g().saturating_sub(17),
                            c.b().saturating_sub(16),
                        );
                    }
                }
            }
            let image = egui::ColorImage {
                size: [w, h],
                pixels,
            };
            let texture =
                p.ctx()
                    .load_texture("Trunk model viewport", image, egui::TextureOptions::LINEAR);
            self.cache = Some((*t, r, texture));
        }
        if let Some((_, _, tex)) = &self.cache {
            p.image(
                tex.id(),
                r,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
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
